//! One durable Telegram upload per cross-provider request. The publication worker owns completion.
use super::super::services::s3 as s3_svc;
use super::cross_provider::{PART_SIZE, enforce_telegram_session_limits, load_s3_config, sanitize_filename};
use crate::{
    config::SpoolStorage,
    domains::{
        catalog, telegram,
        transfers::{
            ByteCount, FileSize,
            durable::{
                self,
                spool::{MAX_FORWARD_BACKLOG, Spool, SpoolError, TusReservationOptions, VerifiedSource},
            },
            qos,
        },
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use laravel::db;
use std::num::NonZeroU32;

pub(super) async fn cancel_upload(owner: i64, child: i64) -> laravel::Result<()> {
    durable::request_cancellation(owner, durable::UploadId::from_db(child)?)
        .await
        .map_err(|err| {
            if err.downcast_ref::<durable::DurableError>().is_some() {
                laravel::abort_with(
                    409,
                    "Publication may already have begun. Reconcile the Telegram upload first.",
                )
            } else {
                err
            }
        })
}

pub(super) async fn source(
    owner: i64,
    id: i64,
    spool: &Spool,
    window: std::ops::Range<u64>,
) -> laravel::Result<Option<VerifiedSource>> {
    let row = db::query!(
        "SELECT f.object_id,f.directory_id
        FROM storage_provider_transfers c
        JOIN files f ON f.id=c.source_file_id AND f.user_id=c.user_id AND f.object_id=c.source_object_id
        JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id
        WHERE c.id={id} AND c.user_id={owner} AND f.deleted_at IS NULL
          AND c.status IN ('pending','in_progress') AND c.source_kind='telegram'
          AND o.size_bytes=c.bytes_total AND encode(o.sha256,'hex')=c.source_sha256"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(409, "Source file changed or unavailable."))?;
    catalog::require_visible(owner, row.try_get("directory_id")?).await?;
    let object: i64 = row.try_get("object_id")?;
    match spool
        .verified_source_window(owner, object, qos::ReadClass::Bulk, Some(window))
        .await
    {
        Ok(source) => Ok(Some(source)),
        Err(e) if matches!(e.downcast_ref::<SpoolError>(), Some(SpoolError::Busy)) => {
            Err(laravel::abort_with(429, "Waiting for a Telegram read slot."))
        }
        Err(e) if matches!(e.downcast_ref::<SpoolError>(), Some(SpoolError::MissingBytes)) => {
            let progress = spool.request_cache(owner, object).await?;
            if matches!(progress.state.as_str(), "queued" | "retry_waiting" | "downloading") {
                return Ok(None);
            }
            Err(laravel::abort_with(
                409,
                "Verified Telegram source is unavailable. Check download recovery.",
            ))
        }
        Err(e) => Err(e),
    }
}

// Called under a FOR UPDATE lock on the parent. A failed bind rolls back the reservation and linkage.
async fn reserve(
    owner: i64,
    id: i64,
    row: &db::Row,
    spool: &Spool,
    size: i64,
    hash: &str,
) -> laravel::Result<durable::UploadId> {
    let target: String = row.try_get("destination_ref")?;
    let session = target
        .strip_prefix("telegram:")
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| laravel::abort_with(409, "Invalid target connection."))?;
    let (account, _) = enforce_telegram_session_limits(owner, session, size).await?;
    if Some(account) != row.try_get::<Option<i64>>("telegram_account_id")? {
        return Err(laravel::abort_with(
            409,
            "Telegram account changed. Create a new transfer.",
        ));
    }
    let path: String = row.try_get("destination_object_key")?;
    let metadata = format!("filename {}", STANDARD.encode(sanitize_filename(&path, "transfer.bin")));
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(size.try_into()?)?,
            NonZeroU32::new(PART_SIZE as u32).unwrap(),
            NonZeroU32::new(4000).unwrap(),
            NonZeroU32::new(4).unwrap(),
            TusReservationOptions {
                metadata,
                ttl_seconds: 86_400,
            },
        )
        .await?;
    let child = durable::tus_info(owner, &public).await?.id;
    telegram::provider::bind(owner, child, session).await?;
    let upload_id = child.get();
    if let Some(dir_id) = row.try_get::<Option<i64>>("destination_directory_id")? {
        catalog::require_visible(owner, Some(dir_id)).await?;
        db::query!(
            "UPDATE upload_transfers SET target_directory_id = {dir_id}
             WHERE id = {upload_id} AND user_id = {owner}"
        )
        .update()
        .await?;
    }
    let reference = format!("telegram:{session}:transfer:{upload_id}");
    db::query!(
        "UPDATE storage_provider_transfers SET telegram_upload_id={upload_id},
        destination_ref={reference},bytes_total={size},source_sha256={hash},status='in_progress'
        WHERE id={id} AND user_id={owner}"
    )
    .update()
    .await?;
    Ok(child)
}

pub(super) async fn append(
    owner: i64,
    id: i64,
    spool: &Spool,
    size: i64,
    hash: &str,
    offset: i64,
    data: Vec<u8>,
) -> laravel::Result<i64> {
    if !(1..=PART_SIZE * 4000).contains(&size)
        || !(0..size).contains(&offset)
        || data.is_empty()
        || data.len() as i64 > PART_SIZE.min(size - offset)
    {
        return Err(laravel::abort_with(422, "Invalid transfer size or chunk."));
    }
    db::transaction(async |_| append_locked(owner, id, spool, size, hash, offset, data).await).await
}

async fn append_locked(
    owner: i64,
    id: i64,
    spool: &Spool,
    size: i64,
    hash: &str,
    offset: i64,
    data: Vec<u8>,
) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT telegram_upload_id,telegram_account_id,destination_ref,destination_object_key,
            destination_directory_id,source_kind,bytes_total,source_sha256,bytes_transferred
            FROM storage_provider_transfers
            WHERE id={id} AND user_id={owner} AND status IN ('pending','in_progress')
              AND destination_kind='telegram' AND source_kind IN ('telegram','mesh','s3') FOR UPDATE"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let total: i64 = row.try_get("bytes_total")?;
    let committed: i64 = row.try_get("bytes_transferred")?;
    let source_kind: String = row.try_get("source_kind")?;
    // Another scheduler may have committed this range of the same pinned object.
    // A device must still refresh its cursor after a lost write response.
    if committed >= offset + data.len() as i64
        && total == size
        && matches!(source_kind.as_str(), "telegram" | "s3")
        && row.try_get::<Option<String>>("source_sha256")?.as_deref() == Some(hash)
    {
        return Ok(committed);
    }
    if (total != 0 && total != size)
        || row
            .try_get::<Option<String>>("source_sha256")?
            .is_some_and(|h| h != hash)
        || committed != offset
    {
        return Err(laravel::abort_with(
            409,
            "Source or upload offset changed. Refresh transfer progress.",
        ));
    }
    let child = match row.try_get::<Option<i64>>("telegram_upload_id")? {
        Some(raw) => durable::UploadId::from_db(raw)?,
        None => Box::pin(reserve(owner, id, &row, spool, size, hash)).await?,
    };
    let lease = durable::acquire_ingress(owner, child, 60).await.map_err(|e| {
        if matches!(
            e.downcast_ref::<durable::DurableError>(),
            Some(durable::DurableError::NotOwned)
        ) {
            laravel::abort_with(409, "Telegram upload is no longer writable. Refresh transfer progress.")
        } else {
            e
        }
    })?;
    let progress = spool
        .append_ingress(&lease, ByteCount::new(offset.try_into()?)?, data)
        .await
        .map_err(|e| {
            if matches!(
                e.downcast_ref::<SpoolError>(),
                Some(SpoolError::Backpressure | SpoolError::Busy)
            ) {
                laravel::abort_with(429, "Waiting for the Telegram upload to catch up.")
            } else {
                e
            }
        })?;
    durable::release_ingress(&lease).await?;
    let next = i64::try_from(progress.ingress.get())?;
    db::query!(
        "UPDATE storage_provider_transfers SET bytes_transferred={next},error_message=NULL,updated_at=clock_timestamp()
            WHERE id={id} AND user_id={owner}"
    )
    .update()
    .await?;
    Ok(next)
}

pub(super) async fn copy_account(owner: i64, id: i64, config: &SpoolStorage) -> laravel::Result<()> {
    let row = db::query!(
        "UPDATE storage_provider_transfers SET status='in_progress',updated_at=clock_timestamp()
        WHERE user_id={owner} AND id={id} AND source_kind='telegram' AND destination_kind='telegram'
          AND status IN ('pending','in_progress')
        RETURNING bytes_total,bytes_transferred,source_sha256,telegram_upload_id"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(409))?;
    let size: i64 = row.try_get("bytes_total")?;
    let mut offset: i64 = row.try_get("bytes_transferred")?;
    if offset == size {
        return Ok(());
    }
    let sha: String = row.try_get("source_sha256")?;
    let spool = config.open()?;
    let confirmed = if let Some(raw) = row.try_get::<Option<i64>>("telegram_upload_id")? {
        durable::read_progress(owner, durable::UploadId::from_db(raw)?)
            .await?
            .confirmed
            .get()
    } else {
        0
    };
    let stop = (size as u64).min(confirmed + MAX_FORWARD_BACKLOG);
    if offset as u64 >= stop {
        return Ok(());
    }
    let Some(source) = source(owner, id, &spool, offset as u64..stop).await? else {
        return Ok(());
    };
    while (offset as u64) < stop {
        let chunk = source
            .read_next(offset as u64, stop.min(offset as u64 + PART_SIZE as u64))
            .await?;
        offset = Box::pin(append(owner, id, &spool, size, &sha, offset, chunk)).await?;
    }
    Ok(())
}

pub(super) async fn pump_s3_to_telegram(owner: i64, id: i64, config: &SpoolStorage) -> laravel::Result<()> {
    let row = db::query!(
        "UPDATE storage_provider_transfers SET status='in_progress',updated_at=clock_timestamp()
        WHERE user_id={owner} AND id={id} AND source_kind='s3' AND destination_kind='telegram'
          AND status IN ('pending','in_progress')
        RETURNING bytes_total,bytes_transferred,source_sha256,telegram_upload_id,
                  source_s3_connection_id,source_object_key"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(409))?;
    let size: i64 = row.try_get("bytes_total")?;
    let mut offset: i64 = row.try_get("bytes_transferred")?;
    if offset >= size {
        return Ok(());
    }
    let sha: String = row.try_get("source_sha256")?;
    let s3_conn_id = row
        .try_get::<Option<i64>>("source_s3_connection_id")?
        .ok_or_else(|| laravel::abort_with(409, "Source S3 connection missing for transfer."))?;
    let object_key = row
        .try_get::<Option<String>>("source_object_key")?
        .filter(|k| !k.is_empty())
        .ok_or_else(|| laravel::abort_with(409, "Source S3 object key missing for transfer."))?;
    let s3_cfg = load_s3_config(owner, s3_conn_id).await?;
    let spool = config.open()?;
    let confirmed = if let Some(raw) = row.try_get::<Option<i64>>("telegram_upload_id")? {
        durable::read_progress(owner, durable::UploadId::from_db(raw)?)
            .await?
            .confirmed
            .get()
    } else {
        0
    };
    let stop = (size as u64).min(confirmed + MAX_FORWARD_BACKLOG);
    if offset as u64 >= stop {
        return Ok(());
    }
    while (offset as u64) < stop {
        let end_exclusive = stop.min(offset as u64 + PART_SIZE as u64);
        let end_inclusive = end_exclusive.saturating_sub(1);
        let expected_len = end_exclusive - offset as u64;
        let slice = s3_svc::get_object_range(&s3_cfg, &object_key, offset as u64, end_inclusive).await?;
        if slice.len() as u64 != expected_len {
            return Err(laravel::abort_with(409, "Source S3 object changed during transfer."));
        }
        offset = Box::pin(append(owner, id, &spool, size, &sha, offset, slice)).await?;
    }
    Ok(())
}

/// Deletes the source S3 object only after PostgreSQL proves Telegram independently verified the upload.
pub(super) async fn settle_verified_s3_move(owner: i64, id: i64) -> laravel::Result<bool> {
    let Some(row) = db::query!(
        "SELECT c.source_s3_connection_id, c.source_object_key
         FROM storage_provider_transfers c
         JOIN upload_transfers t ON t.id = c.telegram_upload_id AND t.user_id = c.user_id
         JOIN storage_objects o ON o.id = t.id AND o.user_id = t.user_id
         JOIN files f ON f.object_id = t.id AND f.user_id = t.user_id AND f.deleted_at IS NULL
         WHERE c.id = {id} AND c.user_id = {owner}
           AND c.source_kind = 's3' AND c.destination_kind = 'telegram'
           AND c.operation = 'move' AND c.status = 'verified' AND c.verified = true
           AND c.source_s3_connection_id IS NOT NULL AND c.source_object_key IS NOT NULL
           AND t.state = 'completed' AND t.telegram_message_id IS NOT NULL
           AND t.destination_verified_at IS NOT NULL
           AND t.verified_bytes = c.bytes_total
           AND encode(t.verified_digest, 'hex') = c.source_sha256
           AND t.source_digest = t.verified_digest
           AND o.sha256 = t.verified_digest"
    )
    .select_one()
    .await?
    else {
        return Ok(false);
    };

    let s3_conn_id: i64 = row.try_get("source_s3_connection_id")?;
    let object_key: String = row.try_get("source_object_key")?;
    let s3_cfg = match load_s3_config(owner, s3_conn_id).await {
        Ok(cfg) => cfg,
        Err(err) => {
            let _ = db::query!(
                "UPDATE storage_provider_transfers
                 SET error_message = 'Verified on Telegram, but deleting source S3 object failed; retry settlement.',
                     updated_at = clock_timestamp()
                 WHERE id = {id} AND user_id = {owner} AND status = 'verified'"
            )
            .update()
            .await;
            return Err(err);
        }
    };
    if let Err(err) = s3_svc::delete_object(&s3_cfg, &object_key).await {
        let _ = db::query!(
            "UPDATE storage_provider_transfers
             SET error_message = 'Verified on Telegram, but deleting source S3 object failed; retry settlement.',
                 updated_at = clock_timestamp()
             WHERE id = {id} AND user_id = {owner} AND status = 'verified'"
        )
        .update()
        .await;
        return Err(err);
    }

    db::transaction(async |_| {
        db::query!(
            "UPDATE storage_provider_transfers
             SET status = 'completed', completed_at = clock_timestamp(),
                 error_message = NULL, updated_at = clock_timestamp()
             WHERE id = {id} AND user_id = {owner} AND status = 'verified'"
        )
        .update()
        .await?;
        db::query!(
            "DELETE FROM s3_object_replicas
             WHERE user_id = {owner} AND s3_connection_id = {s3_conn_id} AND object_key = {object_key}"
        )
        .delete()
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(true)
}

pub(super) async fn reconcile(limit: i64) -> laravel::Result<(usize, usize)> {
    let settled = db::query!(
        "WITH settled AS (
        SELECT t.id,u.state FROM storage_provider_transfers t
        JOIN upload_transfers u ON u.id=t.telegram_upload_id AND u.user_id=t.user_id
        WHERE t.status='in_progress' AND u.state IN ('cancelled','cancellation_requested','failed')
        ORDER BY t.updated_at,t.id LIMIT {limit} FOR UPDATE OF t SKIP LOCKED)
        UPDATE storage_provider_transfers t SET updated_at=clock_timestamp(),completed_at=clock_timestamp(),
        status=CASE WHEN s.state='failed' THEN 'failed' ELSE 'cancelled' END,
        error_message=CASE WHEN s.state='failed' THEN 'Telegram upload failed. Inspect the upload before retrying.' END
        FROM settled s WHERE t.id=s.id RETURNING t.status"
    )
    .select()
    .await?;
    let mut failed = 0;
    for row in &settled {
        if row.try_get::<String>("status")? == "failed" {
            failed += 1;
        }
    }
    Ok((settled.len(), failed))
}

// Serialize with cancellation before taking the upload lock. A mismatching source must
// fail durably, even though the caller will return an error without publishing it.
pub(crate) async fn validate_publication(owner: i64, child: i64, fence: i64, digest: &[u8]) -> laravel::Result<bool> {
    let hex = super::cross_provider::hex_lower(digest);
    let mismatch = db::query!(
        "SELECT c.status<>'in_progress' OR c.bytes_transferred<>c.bytes_total
            OR c.source_sha256 IS DISTINCT FROM {hex} AS mismatch
        FROM storage_provider_transfers c WHERE c.telegram_upload_id={child} AND c.user_id={owner}
        FOR UPDATE"
    )
    .scalar::<bool>()
    .await?;
    if mismatch != Some(true) {
        return Ok(true);
    }
    db::query!(
        "SELECT id FROM upload_transfers WHERE id={child} AND user_id={owner}
        AND fence={fence} AND state='ready_to_publish' AND publication_key IS NULL
        AND lease_expires_at>clock_timestamp() FOR UPDATE"
    )
    .select_one()
    .await?
    .ok_or(durable::DurableError::NotOwned)?;
    cancel_upload(owner, child).await?;
    db::query!(
        "UPDATE storage_provider_transfers SET status='failed',updated_at=clock_timestamp(),
        error_message='Source verification failed. Nothing was published to Telegram.'
        WHERE telegram_upload_id={child} AND user_id={owner} AND status='in_progress'"
    )
    .update()
    .await?;
    Ok(false)
}

// Runs in the existing catalog transaction, after Telegram's independent readback.
pub(crate) async fn verified(owner: i64, child: i64) -> laravel::Result<()> {
    let changed = db::query!(
        "UPDATE storage_provider_transfers c
        SET status=CASE WHEN c.source_kind='s3' AND c.operation='move' THEN 'verified' ELSE 'completed' END,
            verified=true,destination_sha256=encode(t.verified_digest,'hex'),
            destination_file_id=f.id,error_message=NULL,updated_at=clock_timestamp(),
            completed_at=CASE WHEN c.source_kind='s3' AND c.operation='move' THEN NULL ELSE clock_timestamp() END
        FROM upload_transfers t JOIN files f ON f.object_id=t.id AND f.user_id=t.user_id
        JOIN telegram_upload_bindings b ON b.user_id=t.user_id AND b.transfer_id=t.id
        WHERE c.telegram_upload_id={child} AND c.user_id={owner} AND t.id={child} AND t.user_id={owner}
          AND c.status='in_progress' AND c.telegram_account_id=b.account_id AND t.state='completed'
          AND t.telegram_message_id IS NOT NULL AND t.destination_verified_at IS NOT NULL
          AND t.verified_bytes=c.bytes_total AND c.bytes_transferred=c.bytes_total
          AND encode(t.verified_digest,'hex')=c.source_sha256 AND t.source_digest=t.verified_digest"
    )
    .update()
    .await?;
    if changed == 0
        && db::query!("SELECT EXISTS(SELECT 1 FROM storage_provider_transfers WHERE telegram_upload_id={child})")
            .scalar::<bool>()
            .await?
            == Some(true)
    {
        return Err(durable::DurableError::CorruptCheckpoint.into());
    }
    if changed > 0 {
        db::query!(
            "INSERT INTO s3_object_replicas (user_id, s3_connection_id, file_id, object_key, size_bytes, sha256, verified_at)
             SELECT c.user_id, c.source_s3_connection_id, c.destination_file_id, c.source_object_key,
                    t.verified_bytes, t.verified_digest, clock_timestamp()
             FROM storage_provider_transfers c
             JOIN upload_transfers t ON t.id = c.telegram_upload_id AND t.user_id = c.user_id
             WHERE c.telegram_upload_id = {child} AND c.user_id = {owner}
               AND c.source_kind = 's3' AND c.operation <> 'move'
               AND c.source_s3_connection_id IS NOT NULL AND c.source_object_key IS NOT NULL
               AND c.destination_file_id IS NOT NULL AND c.status = 'completed'
             ON CONFLICT (user_id, s3_connection_id, object_key) DO UPDATE
               SET file_id = EXCLUDED.file_id,
                   size_bytes = EXCLUDED.size_bytes,
                   sha256 = EXCLUDED.sha256,
                   verified_at = clock_timestamp()"
        )
        .insert()
        .await?;
    }
    Ok(())
}

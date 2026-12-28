use super::super::services::s3::{self as s3_svc, S3_MULTIPART_PART_BYTES, S3ClientConfig};
use super::cross_provider::{load_s3_config, sanitize_filename};
use crate::config::SpoolStorage;
use crate::domains::{catalog, media::services::exif::extract_image_metadata};
use laravel::db;
use sha2::{Digest, Sha256};

const MAX_DIRECT_S3_BYTES: i64 = 2 * 1024 * 1024 * 1024;
const STREAM_CHUNK_BYTES: usize = 512 * 1024;

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

pub(crate) async fn bind_tus_upload(
    owner: i64,
    transfer_id: i64,
    s3_conn_id: i64,
    size_bytes: i64,
    metadata: &str,
) -> laravel::Result<()> {
    if s3_conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    if size_bytes <= 0 {
        return Err(laravel::abort_with(
            422,
            "Empty objects cannot be uploaded directly to S3.",
        ));
    }
    if size_bytes > MAX_DIRECT_S3_BYTES {
        return Err(laravel::abort_with(413, "Direct S3 TUS upload limit is 2 GiB."));
    }

    let row = db::query!(
        "SELECT quota_bytes, enabled
         FROM s3_storage_connections
         WHERE id = {s3_conn_id} AND user_id = {owner}
         FOR SHARE"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Selected S3 connection not found."))?;
    if !row.try_get::<bool>("enabled")? {
        return Err(laravel::abort_with(409, "Selected S3 connection is disabled."));
    }

    if let Some(quota) = row.try_get::<Option<i64>>("quota_bytes")? {
        let used = db::query!(
            "SELECT (
                COALESCE((
                    SELECT SUM(r.size_bytes)
                    FROM s3_object_replicas r
                    WHERE r.user_id = {owner} AND r.s3_connection_id = {s3_conn_id}
                ), 0)
                + COALESCE((
                    SELECT SUM(t.total_bytes)
                    FROM s3_upload_bindings b
                    JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
                    WHERE b.user_id = {owner}
                      AND b.s3_connection_id = {s3_conn_id}
                      AND t.id <> {transfer_id}
                      AND t.tus_terminated_at IS NULL
                      AND t.state IN ('queued', 'transferring', 'retry_waiting', 'publishing', 'verifying')
                ), 0)
             )::bigint"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if used.saturating_add(size_bytes) > quota {
            return Err(laravel::abort_with(
                507,
                "Selected S3 connection quota would be exceeded.",
            ));
        }
    }

    let fallback = format!("upload-{transfer_id}.bin");
    let display = catalog::display_name(transfer_id, metadata);
    let sanitized = sanitize_filename(&display, &fallback);
    let bounded = truncate_utf8_bytes(&sanitized, 200);
    let clean = if bounded.is_empty() || bounded == "." || bounded == ".." {
        fallback.as_str()
    } else {
        bounded
    };
    let object_key = format!("uploads/{transfer_id}/{clean}");

    db::query!(
        "INSERT INTO s3_upload_bindings (transfer_id, user_id, s3_connection_id, object_key)
         VALUES ({transfer_id}, {owner}, {s3_conn_id}, {object_key})"
    )
    .insert()
    .await?;
    Ok(())
}

pub(crate) async fn is_s3_upload(owner: i64, transfer_id: i64) -> laravel::Result<bool> {
    Ok(db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM s3_upload_bindings
            WHERE transfer_id = {transfer_id} AND user_id = {owner}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

async fn release_to_retry_waiting(owner: i64, transfer_id: i64, fence: i64) {
    if let Err(err) = db::query!(
        "UPDATE upload_transfers
         SET state = 'retry_waiting',
             lease_owner = NULL,
             lease_expires_at = NULL,
             retry_at = clock_timestamp() + interval '5 seconds',
             retry_class = 'temporary_provider',
             retry_count = retry_count + 1,
             updated_at = clock_timestamp()
         WHERE id = {transfer_id} AND user_id = {owner}
           AND fence = {fence} AND state = 'transferring'"
    )
    .update()
    .await
    {
        tracing::warn!(transfer_id, owner, error = %err, "failed to move S3 upload into retry_waiting");
    }
}

async fn fail_integrity(
    s3_cfg: &S3ClientConfig,
    object_key: &str,
    owner: i64,
    transfer_id: i64,
    fence: i64,
) -> laravel::Result<bool> {
    let _ = s3_svc::delete_object(s3_cfg, object_key).await;
    let _ = db::query!(
        "UPDATE upload_transfers
         SET state = 'failed', lease_owner = NULL, lease_expires_at = NULL,
             updated_at = clock_timestamp()
         WHERE id = {transfer_id} AND user_id = {owner}
           AND fence = {fence} AND state = 'transferring'"
    )
    .update()
    .await;
    Err(laravel::abort_with(409, "S3 readback integrity verification failed."))
}

pub(crate) async fn finalize_s3_upload(
    owner: i64,
    transfer_id: i64,
    spool_cfg: &SpoolStorage,
) -> laravel::Result<bool> {
    let Some(claimed) = db::query!(
        "UPDATE upload_transfers
         SET state = 'transferring',
             lease_owner = 's3-uploader',
             lease_expires_at = clock_timestamp() + interval '300 seconds',
             fence = fence + 1,
             updated_at = clock_timestamp()
         WHERE id = {transfer_id}
           AND user_id = {owner}
           AND tus_terminated_at IS NULL
           AND ingress_bytes = total_bytes
           AND total_bytes > 0
           AND spool_state = 'retained'
           AND state IN ('queued', 'retry_waiting')
           AND (lease_owner IS NULL OR lease_expires_at <= clock_timestamp())
           AND EXISTS (
               SELECT 1 FROM s3_upload_bindings b
               WHERE b.transfer_id = upload_transfers.id AND b.user_id = upload_transfers.user_id
           )
         RETURNING total_bytes, fence"
    )
    .select_one()
    .await?
    else {
        return Ok(false);
    };

    let expected_size_i64: i64 = claimed.try_get("total_bytes")?;
    let fence: i64 = claimed.try_get("fence")?;
    let size = u64::try_from(expected_size_i64)?;

    let binding = match db::query!(
        "SELECT s3_connection_id, object_key
         FROM s3_upload_bindings
         WHERE transfer_id = {transfer_id} AND user_id = {owner}"
    )
    .select_one()
    .await
    {
        Ok(Some(row)) => row,
        _ => {
            release_to_retry_waiting(owner, transfer_id, fence).await;
            return Ok(false);
        }
    };
    let s3_conn_id: i64 = binding.try_get("s3_connection_id")?;
    let object_key: String = binding.try_get("object_key")?;

    let s3_cfg = match load_s3_config(owner, s3_conn_id).await {
        Ok(cfg) => cfg,
        Err(_) => {
            release_to_retry_waiting(owner, transfer_id, fence).await;
            return Ok(false);
        }
    };

    let reader = match spool_cfg.open() {
        Ok(spool) => match spool.open_committed_ingress_reader(owner, transfer_id).await {
            Ok(reader) => reader,
            Err(_) => {
                release_to_retry_waiting(owner, transfer_id, fence).await;
                return Ok(false);
            }
        },
        Err(_) => {
            release_to_retry_waiting(owner, transfer_id, fence).await;
            return Ok(false);
        }
    };
    if reader.size != size {
        release_to_retry_waiting(owner, transfer_id, fence).await;
        return Ok(false);
    }

    let mut src_hasher = Sha256::new();
    let mut detected = catalog::ContentType::detect(&[]);
    let mut exif = None;
    let mut offset: u64 = 0;

    let upload_ok = if size <= S3_MULTIPART_PART_BYTES as u64 {
        let mut payload = Vec::with_capacity(size as usize);
        let mut read_failed = false;
        while offset < size {
            let want = (size - offset).min(STREAM_CHUNK_BYTES as u64) as usize;
            let chunk = match reader.read_range(offset, want).await {
                Ok(c) => c,
                Err(_) => {
                    read_failed = true;
                    break;
                }
            };
            if offset == 0 {
                detected = catalog::ContentType::detect(&chunk);
                if detected.mime().starts_with("image/") {
                    let parsed = extract_image_metadata(&chunk, detected.mime());
                    if !parsed.is_empty() {
                        exif = Some(parsed);
                    }
                }
            }
            src_hasher.update(&chunk);
            payload.extend_from_slice(&chunk);
            offset += chunk.len() as u64;
        }
        if read_failed {
            Err(())
        } else {
            s3_svc::put_object(&s3_cfg, &object_key, payload).await.map_err(|_| ())
        }
    } else {
        let upload_id = match s3_svc::create_multipart_upload(&s3_cfg, &object_key).await {
            Ok(id) => id,
            Err(_) => {
                release_to_retry_waiting(owner, transfer_id, fence).await;
                return Ok(false);
            }
        };
        let mut parts: Vec<(u32, String)> = Vec::new();
        let mut part_buf: Vec<u8> = Vec::with_capacity(S3_MULTIPART_PART_BYTES);
        let mut part_num: u32 = 1;
        let mp_res: Result<(), ()> = async {
            while offset < size {
                let want = (size - offset).min(STREAM_CHUNK_BYTES as u64) as usize;
                let chunk = reader.read_range(offset, want).await.map_err(|_| ())?;
                if offset == 0 {
                    detected = catalog::ContentType::detect(&chunk);
                    if detected.mime().starts_with("image/") {
                        let parsed = extract_image_metadata(&chunk, detected.mime());
                        if !parsed.is_empty() {
                            exif = Some(parsed);
                        }
                    }
                }
                src_hasher.update(&chunk);
                part_buf.extend_from_slice(&chunk);
                offset += chunk.len() as u64;
                while part_buf.len() >= S3_MULTIPART_PART_BYTES {
                    let remainder = part_buf.split_off(S3_MULTIPART_PART_BYTES);
                    let to_send = std::mem::replace(&mut part_buf, remainder);
                    let etag = s3_svc::upload_part(&s3_cfg, &object_key, &upload_id, part_num, to_send)
                        .await
                        .map_err(|_| ())?;
                    parts.push((part_num, etag));
                    part_num += 1;
                }
            }
            if !part_buf.is_empty() {
                let etag = s3_svc::upload_part(&s3_cfg, &object_key, &upload_id, part_num, part_buf)
                    .await
                    .map_err(|_| ())?;
                parts.push((part_num, etag));
            }
            s3_svc::complete_multipart_upload(&s3_cfg, &object_key, &upload_id, &parts)
                .await
                .map_err(|_| ())
        }
        .await;
        if mp_res.is_err() {
            let _ = s3_svc::abort_multipart_upload(&s3_cfg, &object_key, &upload_id).await;
        }
        mp_res
    };

    if upload_ok.is_err() {
        release_to_retry_waiting(owner, transfer_id, fence).await;
        return Ok(false);
    }

    let src_digest: [u8; 32] = src_hasher.finalize().into();

    // Independently verify remote size and SHA-256 readback before completion.
    match s3_svc::head_object(&s3_cfg, &object_key).await {
        Ok(Some(remote_size)) if remote_size == size => {}
        Ok(_) => return fail_integrity(&s3_cfg, &object_key, owner, transfer_id, fence).await,
        Err(_) => {
            release_to_retry_waiting(owner, transfer_id, fence).await;
            return Ok(false);
        }
    }

    let mut dst_hasher = Sha256::new();
    let mut pos: u64 = 0;
    while pos < size {
        let end_inclusive = (pos + STREAM_CHUNK_BYTES as u64 - 1).min(size - 1);
        let chunk = match s3_svc::get_object_range(&s3_cfg, &object_key, pos, end_inclusive).await {
            Ok(bytes) => bytes,
            Err(err) if err.to_string().contains("length mismatch") => {
                return fail_integrity(&s3_cfg, &object_key, owner, transfer_id, fence).await;
            }
            Err(_) => {
                release_to_retry_waiting(owner, transfer_id, fence).await;
                return Ok(false);
            }
        };
        let expected_len = (end_inclusive - pos + 1) as usize;
        if chunk.len() != expected_len {
            return fail_integrity(&s3_cfg, &object_key, owner, transfer_id, fence).await;
        }
        dst_hasher.update(&chunk);
        pos = end_inclusive + 1;
    }

    let dst_digest: [u8; 32] = dst_hasher.finalize().into();
    if dst_digest != src_digest {
        return fail_integrity(&s3_cfg, &object_key, owner, transfer_id, fence).await;
    }

    let pub_key = format!("s3:object:{s3_conn_id}:{transfer_id}");
    let dst_key = format!("s3:{s3_conn_id}");
    let file_ident = format!("s3:{s3_conn_id}:{object_key}");
    let digest_vec = src_digest.to_vec();

    let file_id = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE upload_transfers
             SET state = 'completed',
                 confirmed_bytes = total_bytes,
                 source_digest = {digest_vec},
                 verified_digest = {digest_vec},
                 verified_bytes = total_bytes,
                 destination_verified_at = clock_timestamp(),
                 publication_key = {pub_key},
                 destination_key = {dst_key},
                 file_identifier = {file_ident},
                 lease_owner = NULL,
                 lease_expires_at = NULL,
                 retry_at = NULL,
                 retry_class = NULL,
                 updated_at = clock_timestamp()
             WHERE id = {transfer_id}
               AND user_id = {owner}
               AND fence = {fence}
               AND state = 'transferring'"
        )
        .update()
        .await?;
        if updated != 1 {
            return Err(laravel::abort_with(409, "Upload lease changed before S3 completion."));
        }
        let file_id = catalog::materialize_verified_s3_with_exif(owner, transfer_id, detected, exif.as_ref()).await?;
        db::query!(
            "INSERT INTO s3_object_replicas (user_id, s3_connection_id, file_id, object_key, size_bytes, sha256, verified_at)
             VALUES ({owner}, {s3_conn_id}, {file_id}, {object_key}, {expected_size_i64}, {digest_vec}, clock_timestamp())
             ON CONFLICT (user_id, s3_connection_id, object_key) DO UPDATE
               SET file_id = COALESCE(EXCLUDED.file_id, s3_object_replicas.file_id),
                   size_bytes = EXCLUDED.size_bytes,
                   sha256 = EXCLUDED.sha256,
                   verified_at = clock_timestamp()"
        )
        .insert()
        .await?;
        Ok::<_, laravel::Error>(file_id)
    })
    .await?;

    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::CatalogEpoch { owner })
        .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "s3".to_owned(),
        action: "uploaded".to_owned(),
        resource_id: file_id,
    }
    .dispatch()
    .await;
    Ok(true)
}

pub(crate) async fn process_pending_s3_uploads(
    spool_cfg: &SpoolStorage,
    limit: i64,
) -> laravel::Result<(usize, usize, usize)> {
    let limit = limit.clamp(1, 50);
    let rows = db::query!(
        "SELECT t.id, t.user_id
         FROM upload_transfers t
         JOIN s3_upload_bindings b ON b.transfer_id = t.id AND b.user_id = t.user_id
         JOIN users u ON u.id = t.user_id AND u.suspended_at IS NULL
         WHERE t.state IN ('queued', 'retry_waiting')
           AND t.tus_terminated_at IS NULL
           AND t.ingress_bytes = t.total_bytes
           AND t.total_bytes > 0
           AND t.spool_state = 'retained'
           AND (t.state = 'queued' OR t.retry_at IS NULL OR t.retry_at <= clock_timestamp())
           AND (t.lease_owner IS NULL OR t.lease_expires_at <= clock_timestamp())
         ORDER BY t.updated_at, t.id
         LIMIT {limit}"
    )
    .select()
    .await?;
    let mut processed = 0usize;
    let mut completed = 0usize;
    let mut failed = 0usize;
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let owner: i64 = row.try_get("user_id")?;
        processed += 1;
        match finalize_s3_upload(owner, id, spool_cfg).await {
            Ok(true) => completed += 1,
            Ok(false) => {}
            Err(_) => failed += 1,
        }
    }
    Ok((processed, completed, failed))
}

pub(crate) async fn open_s3_object_for_download(
    owner: i64,
    object_id: i64,
) -> laravel::Result<Option<(u64, S3ClientConfig, String)>> {
    let Some(row) = db::query!(
        "SELECT o.size_bytes, b.object_key, c.endpoint_url, c.region, c.bucket,
                c.key_prefix, c.access_key_id, c.secret_access_key, c.path_style
         FROM storage_objects o
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         JOIN s3_upload_bindings b ON b.transfer_id = t.id AND b.user_id = t.user_id
         JOIN s3_storage_connections c ON c.id = b.s3_connection_id AND c.user_id = b.user_id
         WHERE o.id = {object_id}
           AND o.user_id = {owner}
           AND c.enabled
           AND t.state = 'completed'
           AND t.total_bytes = o.size_bytes
           AND t.verified_bytes = o.size_bytes
           AND t.verified_digest = o.sha256
           AND t.source_digest = o.sha256
           AND t.destination_verified_at = o.verified_at
           AND t.file_identifier IS NOT NULL
           AND NOT EXISTS (
               SELECT 1 FROM storage_object_deletion_requests r
               WHERE r.object_id = o.id AND r.user_id = o.user_id
           )"
    )
    .select_one()
    .await?
    else {
        return Ok(None);
    };
    let size = u64::try_from(row.try_get::<i64>("size_bytes")?)?;
    let object_key: String = row.try_get("object_key")?;
    let cfg = S3ClientConfig {
        endpoint_url: row.try_get("endpoint_url")?,
        region: row.try_get("region")?,
        bucket: row.try_get("bucket")?,
        key_prefix: row.try_get("key_prefix")?,
        access_key_id: row.try_get("access_key_id")?,
        secret_access_key: row.try_get("secret_access_key")?,
        path_style: row.try_get("path_style")?,
    };
    Ok(Some((size, cfg, object_key)))
}

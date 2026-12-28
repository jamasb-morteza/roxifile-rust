//! Application ingress use cases. Only the authenticated HTTP adapter calls these
//! after protocol validation; durable admission and fencing remain engine-owned.
use crate::domains::transfers::dto::{Descriptor, OpaqueMetadata, ProtectedMetadata};
use crate::models::User;
use crate::{
    config::TusProtocol,
    domains::transfers::{
        ByteCount, FileSize,
        durable::{
            self, DurableError, DurableProgress, TusInfo,
            spool::{Spool, TusReservationOptions},
        },
    },
    domains::{
        catalog, identity,
        telegram::{
            provider::{self, ProviderError},
            registry::ProtectedUploadMode,
        },
    },
};
use laravel::db;
use std::num::NonZeroU32;

#[derive(Debug, thiserror::Error)]
#[error("Concurrent upload limit reached for your plan.")]
pub struct ConcurrentUploadLimitExceeded;

async fn ensure_concurrent_upload_slot(owner: i64) -> laravel::Result<()> {
    let limits = identity::effective_limits(owner).await?;
    let active = db::query!(
        "SELECT count(*)::bigint FROM upload_transfers
         WHERE user_id={owner}
           AND tus_terminated_at IS NULL
           AND (tus_expires_at IS NULL OR tus_expires_at > clock_timestamp())
           AND state IN ('queued','transferring','retry_waiting','ready_to_publish','publishing','verifying')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    if active >= i64::from(limits.max_concurrent_uploads) {
        return Err(ConcurrentUploadLimitExceeded.into());
    }
    Ok(())
}

pub(in crate::domains::transfers) struct TusCreation<'a> {
    pub(in crate::domains::transfers) size: ByteCount,
    pub(in crate::domains::transfers) part_size: NonZeroU32,
    pub(in crate::domains::transfers) provider_limit: NonZeroU32,
    pub(in crate::domains::transfers) width: NonZeroU32,
    pub(in crate::domains::transfers) metadata: &'a str,
    pub(in crate::domains::transfers) ttl_seconds: i32,
    pub(in crate::domains::transfers) session_id: Option<i64>,
    pub(in crate::domains::transfers) drive_id: Option<i64>,
    pub(in crate::domains::transfers) recipient_id: Option<i64>,
    pub(in crate::domains::transfers) managed_drive_id: Option<i64>,
    pub(in crate::domains::transfers) s3_connection_id: Option<i64>,
    pub(in crate::domains::transfers) directory: Option<i64>,
}

pub(in crate::domains::transfers) async fn create_tus_upload(
    actor: &User,
    spool: &Spool,
    input: TusCreation<'_>,
) -> laravel::Result<(String, i64)> {
    let TusCreation {
        size,
        part_size,
        provider_limit,
        width,
        metadata,
        ttl_seconds,
        session_id,
        drive_id,
        recipient_id,
        managed_drive_id,
        s3_connection_id,
        directory,
    } = input;
    let owner = crate::domains::catalog::owner(actor)?;
    if managed_drive_id.is_some() && (session_id.is_some() || drive_id.is_some()) {
        return Err(laravel::abort_with(
            400,
            "Managed Telegram placement cannot be combined with personal storage options.",
        ));
    }
    if s3_connection_id.is_some() && (session_id.is_some() || drive_id.is_some() || managed_drive_id.is_some()) {
        return Err(laravel::abort_with(
            400,
            "Direct S3 placement cannot be combined with Telegram or managed storage options.",
        ));
    }
    // Creation and owner-scoped binding are atomic: a failed selection leaves no orphan upload.
    laravel::db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        ensure_concurrent_upload_slot(owner).await?;
        if directory.is_some() {
            catalog::require_visible(owner, directory)
                .await
                .map_err(|_| ProviderError::Unavailable)?;
        }
        let reservation = spool
            .reserve_tus(
                owner,
                FileSize::new(size.get())?,
                part_size,
                provider_limit,
                width,
                TusReservationOptions {
                    metadata: metadata.to_owned(),
                    ttl_seconds,
                },
            )
            .await?;
        if let Some(session_id) = session_id {
            let info = durable::tus_info(owner, &reservation.0).await?;
            provider::bind_drive(owner, info.id, session_id, drive_id, recipient_id).await?;
            catalog::set_upload_directory(owner, info.id.get(), directory).await?;
        }
        if let Some(drive_id) = managed_drive_id {
            let info = durable::tus_info(owner, &reservation.0).await?;
            crate::domains::telegram::actions::managed_uploads::reserve(actor, info.id, drive_id).await?;
            catalog::set_upload_directory(owner, info.id.get(), directory).await?;
        }
        if let Some(s3_conn_id) = s3_connection_id {
            let info = durable::tus_info(owner, &reservation.0).await?;
            crate::domains::storage::actions::s3_uploads::bind_tus_upload(
                owner,
                info.id.get(),
                s3_conn_id,
                FileSize::new(size.get())?.to_db(),
                metadata,
            )
            .await?;
            catalog::set_upload_directory(owner, info.id.get(), directory).await?;
        }
        Ok::<_, laravel::Error>(reservation)
    })
    .await
}

pub(in crate::domains::transfers) async fn register_protected_upload(
    owner: i64,
    spool: &Spool,
    config: &TusProtocol,
    size: FileSize,
    descriptor: Descriptor,
) -> laravel::Result<(String, i64)> {
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        ensure_concurrent_upload_slot(owner).await?;
        if descriptor.directory_id.is_some() {
            catalog::require_visible(owner, descriptor.directory_id)
                .await
                .map_err(|_| ProviderError::Unavailable)?;
        }
        let reservation = spool
            .reserve_tus(
                owner,
                size,
                NonZeroU32::new(config.part_size_bytes).unwrap(),
                NonZeroU32::new(config.provider_part_limit).unwrap(),
                NonZeroU32::new(config.parallel_parts).unwrap(),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: config.upload_ttl_seconds as i32,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &reservation.0).await?.id;
        let mode = if descriptor.metadata.is_some() {
            ProtectedUploadMode::ContentsAndMetadata
        } else {
            ProtectedUploadMode::Contents
        };
        provider::bind_protected(owner, id, descriptor.connection_id, mode).await?;
        catalog::set_upload_directory(owner, id.get(), descriptor.directory_id).await?;
        let key = id.get();
        let header = descriptor.header.as_slice();
        let digest = descriptor.digest.as_slice();
        let filename = descriptor.filename.as_str();
        let metadata = descriptor.metadata.as_deref();
        let mime = descriptor.plaintext_mime.as_deref();
        let changed = db::query!(
            "UPDATE upload_transfers SET protected_header={header},expected_ciphertext_sha256={digest},
            protected_filename={filename},protected_metadata=CAST({metadata} AS jsonb),protected_plaintext_mime={mime}
            WHERE id={key} AND user_id={owner} AND protected_header IS NULL AND ingress_bytes=0 AND state='queued'"
        )
        .update()
        .await?;
        if changed != 1 {
            return Err(durable::DurableError::CorruptCheckpoint.into());
        }
        Ok::<_, laravel::Error>(reservation)
    })
    .await
}

pub(in crate::domains::transfers) async fn get_protected_upload_metadata(
    owner: i64,
    public: &str,
) -> laravel::Result<Option<ProtectedMetadata>> {
    let row = db::query!(
        "SELECT t.protected_filename,t.protected_metadata::text AS envelope,b.session_id
        FROM upload_transfers t
        JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id AND s.telegram_account_id=b.account_id
        WHERE t.user_id={owner} AND t.tus_id=CAST({public} AS uuid) AND t.tus_enabled
        AND t.protected_header IS NOT NULL AND t.protected_metadata IS NOT NULL
        AND t.tus_terminated_at IS NULL AND t.tus_expires_at>clock_timestamp() AND t.state='queued'
        AND s.kind='personal' AND s.state='authorized' AND s.verified_home_dc=b.dc_id
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
        AND s.protected_upload_mode='contents_and_metadata'"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let filename = row.try_get::<String>("protected_filename")?;
    let envelope = serde_json::from_str::<OpaqueMetadata>(&row.try_get::<String>("envelope")?)?;
    Ok(Some(ProtectedMetadata {
        filename,
        connection_id: row.try_get::<i64>("session_id")?.to_string(),
        protected_metadata: envelope,
    }))
}

pub(in crate::domains::transfers) enum AppendFailure {
    Gone,
    Offset(ByteCount),
    Storage(laravel::Error, Option<ByteCount>),
}

pub(in crate::domains::transfers) async fn append_tus_chunk(
    owner: i64,
    public_id: &str,
    spool: &Spool,
    info: &TusInfo,
    expected: ByteCount,
    data: Vec<u8>,
) -> Result<DurableProgress, AppendFailure> {
    let acquired = if info.protected_registration {
        durable::acquire_protected_ingress(owner, info.id, 60).await
    } else {
        durable::acquire_ingress(owner, info.id, 60).await
    };
    let lease = match acquired {
        Ok(lease) => lease,
        Err(error) => {
            if !error
                .downcast_ref::<DurableError>()
                .is_some_and(|cause| matches!(cause, DurableError::NotOwned))
            {
                return Err(AppendFailure::Storage(error, None));
            }
            let latest = durable::tus_info(owner, public_id).await.ok();
            if latest.as_ref().is_some_and(|item| item.expired || item.terminated) {
                return Err(AppendFailure::Gone);
            }
            return Err(AppendFailure::Offset(latest.map_or(info.offset, |item| item.offset)));
        }
    };
    let appended = spool.append_ingress(&lease, expected, data).await;
    let _ = durable::release_ingress(&lease).await;

    match appended {
        Ok(progress) => Ok(progress),
        Err(error) => {
            let latest = durable::tus_info(owner, public_id).await.ok().map(|item| item.offset);
            Err(AppendFailure::Storage(error, latest))
        }
    }
}

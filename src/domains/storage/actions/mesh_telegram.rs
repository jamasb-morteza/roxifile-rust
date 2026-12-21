//! Device-initiated, bounded Telegram copies. Direct Mesh-to-Mesh traffic never uses this endpoint.
use super::{
    cross_provider::{PART_SIZE, validate_uuid_str},
    telegram_handoff,
};
use crate::{
    config::SpoolStorage,
    domains::storage::dto::{
        cross_provider::{DeviceAck, DeviceChunk, DeviceTransfer},
        mesh::{AuthenticatedMeshDevice, validate_optional_sha256},
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use laravel::db;

pub(crate) async fn pending(device: AuthenticatedMeshDevice) -> laravel::Result<Vec<DeviceTransfer>> {
    let owner = device.user_id;
    let dev = device.device_id;
    let backlog = crate::domains::transfers::durable::spool::MAX_FORWARD_BACKLOG as i64;
    let rows=db::query!("SELECT t.id,t.request_id::text AS request_id,t.mesh_root_id,r.mount_identity,t.mesh_publish_authorized_at IS NOT NULL AS publishing,
            t.destination_kind,t.destination_object_key,t.bytes_total,t.bytes_transferred,t.source_sha256
        FROM storage_provider_transfers t JOIN mesh_shared_roots r ON r.id=t.mesh_root_id AND r.user_id=t.user_id
        WHERE t.user_id={owner} AND r.device_id={dev} AND r.available AND r.mount_identity IS NOT NULL
          AND (t.mesh_root_identity IS NULL OR t.mesh_root_identity=r.mount_identity)
          AND t.status IN ('pending','in_progress') AND t.operation='copy'
          AND (t.mesh_publish_authorized_at IS NOT NULL OR (SELECT fleet_mib FROM mesh_qos_policy WHERE id=1)=0)
          AND (t.telegram_upload_id IS NULL OR EXISTS(SELECT 1 FROM upload_transfers u
                WHERE u.id=t.telegram_upload_id AND u.user_id=t.user_id AND u.state IN ('queued','transferring','retry_waiting')
                  AND u.tus_terminated_at IS NULL AND u.tus_expires_at>statement_timestamp()
                  AND t.bytes_transferred-u.confirmed_bytes<{backlog}))
          AND ((t.destination_kind='mesh' AND t.source_kind='telegram' AND r.allow_write)
            OR (t.source_kind='mesh' AND t.destination_kind='telegram' AND r.allow_read
                AND (t.bytes_total=0 OR t.bytes_transferred<t.bytes_total)))
        ORDER BY t.updated_at,t.id LIMIT 16").select().await?;
    rows.iter()
        .map(|r| {
            Ok(DeviceTransfer {
                publish_authorized: r.try_get("publishing")?,
                id: r.try_get("id")?,
                request_id: r.try_get("request_id")?,
                root_id: r.try_get("mesh_root_id")?,
                root_identity: r.try_get("mount_identity")?,
                direction: if r.try_get::<String>("destination_kind")? == "mesh" {
                    "to_mesh"
                } else {
                    "to_telegram"
                },
                path: r.try_get("destination_object_key")?,
                offset: r.try_get("bytes_transferred")?,
                size_bytes: r.try_get("bytes_total")?,
                sha256: r.try_get("source_sha256")?,
            })
        })
        .collect()
}

pub(crate) async fn exchange(
    device: AuthenticatedMeshDevice,
    id: i64,
    config: &SpoolStorage,
    chunk: DeviceChunk,
) -> laravel::Result<DeviceAck> {
    let request = validate_uuid_str(&chunk.request_id)?;
    if chunk.offset < 0
        || !matches!(
            chunk.action.as_str(),
            "read" | "write" | "publish" | "receipt" | "failed"
        )
    {
        return Err(laravel::abort_with(422, "Invalid transfer action or offset."));
    }
    let started = tokio::time::Instant::now();
    let policy = super::mesh_qos::policy().await?;
    let rate = match chunk.action.as_str() {
        "read" => Some(policy.download_mib),
        "write" => Some(policy.upload_mib),
        _ => None,
    };
    let offset = chunk.offset;
    let response = db::transaction(async |_| exchange_locked(device, id, config, chunk, &request, &policy).await)
        .await?
        .ok_or_else(|| laravel::abort_with(503, "Preparing Telegram source cache."))?;
    // The device awaits each ACK. Pace its lane after commit, without keeping any database locks.
    if let Some(mib) = rate {
        let seconds = (response.offset - offset) as f64 / (mib as f64 * 1024.0 * 1024.0);
        tokio::time::sleep_until(started + std::time::Duration::from_secs_f64(seconds)).await;
    }
    Ok(response)
}

async fn exchange_locked(
    device: AuthenticatedMeshDevice,
    id: i64,
    config: &SpoolStorage,
    chunk: DeviceChunk,
    request: &str,
    policy: &crate::domains::storage::dto::mesh_qos::MeshQosPolicy,
) -> laravel::Result<Option<DeviceAck>> {
    let owner = device.user_id;
    let dev = device.device_id;
    let token = device.credential_hash();
    let session = device.control_session_hash();
    let mount = chunk.root_identity.as_str();
    let action = chunk.action.as_str();
    let row=db::query!("SELECT t.status,t.destination_kind,t.bytes_total,t.bytes_transferred,t.source_sha256,
                t.telegram_upload_id,r.free_bytes,t.mesh_publish_authorized_at IS NOT NULL AS publishing
            FROM storage_provider_transfers t JOIN mesh_shared_roots r ON r.id=t.mesh_root_id AND r.user_id=t.user_id
            JOIN mesh_devices d ON d.id=r.device_id AND d.user_id=r.user_id JOIN users u ON u.id=t.user_id
            WHERE t.id={id} AND t.user_id={owner} AND t.request_id=CAST({request} AS uuid)
              AND t.operation='copy' AND (t.status IN ('pending','in_progress') OR (t.status='completed' AND {action}='receipt'))
              AND d.id={dev} AND d.revoked_at IS NULL AND d.auth_token_hash={token} AND u.suspended_at IS NULL
              AND ((NOT d.control_session_required AND {session}::text IS NULL)
                OR (d.control_session_required AND d.control_session_hash={session} AND d.control_session_expires_at>clock_timestamp()))
              AND r.available AND r.mount_identity={mount} AND (t.mesh_root_identity IS NULL OR t.mesh_root_identity=r.mount_identity)
              AND ((t.destination_kind='mesh' AND t.source_kind='telegram' AND r.allow_write)
                OR (t.source_kind='mesh' AND t.destination_kind='telegram' AND r.allow_read))
            FOR UPDATE OF t FOR SHARE OF r,d").select_one().await?.ok_or_else(||laravel::abort(404))?;
    let total: i64 = row.try_get("bytes_total")?;
    let progress: i64 = row.try_get("bytes_transferred")?;
    let to_mesh = row.try_get::<String>("destination_kind")? == "mesh";
    if matches!(action, "publish" | "receipt") && to_mesh {
        let digest = validate_optional_sha256(chunk.sha256.as_deref())?.ok_or_else(|| laravel::abort(422))?;
        if progress != total
            || total <= 0
            || chunk.size_bytes != Some(total)
            || digest != row.try_get::<String>("source_sha256")?
        {
            return Err(laravel::abort_with(
                409,
                "Destination receipt does not match this transfer.",
            ));
        }
        if action == "publish" {
            db::query!("UPDATE storage_provider_transfers SET mesh_publish_authorized_at=COALESCE(mesh_publish_authorized_at,clock_timestamp()),
                    updated_at=clock_timestamp() WHERE id={id} AND user_id={owner} AND status='in_progress'").update().await?;
            return Ok(Some(DeviceAck {
                offset: total,
                data: None,
            }));
        }
        if !row.try_get::<bool>("publishing")? {
            return Err(laravel::abort(409));
        }
        db::query!(
            "UPDATE storage_provider_transfers SET status='completed',destination_sha256={digest},
                verified=true,completed_at=clock_timestamp(),updated_at=clock_timestamp(),error_message=NULL
                WHERE id={id} AND user_id={owner} AND status='in_progress'"
        )
        .update()
        .await?;
        return Ok(Some(DeviceAck {
            offset: total,
            data: None,
        }));
    }
    if action == "failed" {
        if let Some(upload) = row.try_get::<Option<i64>>("telegram_upload_id")? {
            telegram_handoff::cancel_upload(owner, upload).await?;
        }
        db::query!(
            "UPDATE storage_provider_transfers SET status='failed',updated_at=clock_timestamp(),
                error_message='Device rejected the transfer. Check the path, file contents and free space.'
                WHERE id={id} AND user_id={owner}"
        )
        .update()
        .await?;
        return Ok(Some(DeviceAck {
            offset: progress,
            data: None,
        }));
    }
    if policy.fleet_mib != 0 {
        return Err(laravel::abort_with(
            429,
            "Device copies paused while the Mesh fleet limit is active.",
        ));
    }
    let offset = chunk.offset;
    let ack = match (to_mesh, action) {
        (true, "read") if offset <= progress && offset < total => {
            if row
                .try_get::<Option<i64>>("free_bytes")?
                .is_some_and(|free| free.saturating_sub(policy.free_reserve_mib * 1024 * 1024) < total - offset)
            {
                return Err(laravel::abort_with(507, "Insufficient space on destination device."));
            }
            let spool = config.open()?;
            let end = total.min(offset + PART_SIZE) as u64;
            let Some(source) = telegram_handoff::source(owner, id, &spool, offset as u64..end).await? else {
                // Commit the cache reservation before notifying the agent to retry.
                db::query!(
                    "UPDATE storage_provider_transfers SET updated_at=clock_timestamp()
                        WHERE user_id={owner} AND id={id}"
                )
                .update()
                .await?;
                return Ok(None);
            };
            let mut bytes = Vec::with_capacity((end - offset as u64) as usize);
            while offset as u64 + (bytes.len() as u64) < end {
                let part = source.read_next(offset as u64 + bytes.len() as u64, end).await?;
                if part.is_empty() {
                    return Err(laravel::abort(409));
                }
                bytes.extend(part);
            }
            DeviceAck {
                offset: end as i64,
                data: Some(STANDARD.encode(bytes)),
            }
        }
        (false, "write") => {
            let size = chunk.size_bytes.ok_or_else(|| laravel::abort(422))?;
            let digest = validate_optional_sha256(chunk.sha256.as_deref())?.ok_or_else(|| laravel::abort(422))?;
            let bytes = STANDARD
                .decode(chunk.data.as_deref().ok_or_else(|| laravel::abort(422))?)
                .map_err(|_| laravel::abort(422))?;
            if size <= offset || bytes.len() as i64 != PART_SIZE.min(size - offset) {
                return Err(laravel::abort_with(422, "Wrong Mesh chunk length."));
            }
            let spool = config.open()?;
            let next = Box::pin(telegram_handoff::append(
                owner, id, &spool, size, &digest, offset, bytes,
            ))
            .await?;
            DeviceAck {
                offset: next,
                data: None,
            }
        }
        _ => return Err(laravel::abort_with(409, "Wrong transfer direction or offset.")),
    };
    db::query!(
        "UPDATE storage_provider_transfers SET mesh_root_identity={mount},status='in_progress',
            bytes_transferred=GREATEST(bytes_transferred,{ack.offset}), updated_at=clock_timestamp(),error_message=NULL
            WHERE id={id} AND user_id={owner}"
    )
    .update()
    .await?;
    Ok(Some(ack))
}

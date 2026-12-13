use crate::domains::storage::dto::mesh::AuthenticatedMeshDevice;
use laravel::db;

// A single short transaction serializes admission across application processes.
// The transfer row itself is the durable reservation; terminal rows retain a
// conservative capacity hold until the destination supplies a later sample.
pub(super) async fn lock_admission() -> laravel::Result<()> {
    db::query!("SELECT 1::bigint FROM pg_advisory_xact_lock(727580210912::bigint)")
        .scalar::<i64>()
        .await?;
    Ok(())
}

pub(super) async fn ensure_root_not_reserved(owner: i64, root_id: i64) -> laravel::Result<()> {
    let blocked = db::query!(
        "SELECT EXISTS(SELECT 1 FROM mesh_transfers t
          WHERE t.user_id = {owner} AND (t.source_root_id = {root_id} OR t.dest_root_id = {root_id})
          AND t.reserved_bytes IS NOT NULL AND (
            t.status IN ('pending', 'in_progress') OR (t.status = 'failed' AND t.publication_authorized_at IS NOT NULL) OR t.completed_at IS NULL OR
            t.completed_at + interval '90 seconds' >= COALESCE((
                SELECT min(r.capacity_reported_at) FROM mesh_shared_roots r
                WHERE r.device_id = t.dest_device_id AND r.user_id = t.user_id AND r.available
                  AND substring(r.mount_identity from '^linux-dev-([0-9]+)-ino-[0-9]+$') = t.reserved_volume
                  AND r.capacity_reported_at > clock_timestamp() - interval '120 seconds'
            ), '-infinity'::timestamptz)
          ))"
    )
    .scalar::<bool>()
    .await?
        == Some(true);
    if blocked {
        return Err(laravel::abort_with(
            409,
            "Shared root has an active or unreconciled Mesh reservation.",
        ));
    }
    Ok(())
}

pub(crate) async fn admit(
    device: &AuthenticatedMeshDevice,
    transfer_id: i64,
    declared_size: Option<i64>,
    mode: &str,
) -> laravel::Result<()> {
    let owner = device.user_id;
    let source = device.device_id;
    let credential = device.credential_hash();
    let session = device.control_session_hash();
    db::transaction(async |_| {
        // Acquire the transaction-scoped lock in a separate statement: subsequent
        // READ COMMITTED queries see the preceding admission's committed reservation.
        lock_admission().await?;
        let policy = super::mesh_qos::policy().await?;
        let free_reserve = policy.free_reserve_mib * 1024 * 1024;
        let row = db::query!(
            "SELECT t.dest_device_id, t.size_bytes, t.reserved_bytes, t.reserved_root_identity,
                    r.mount_identity, substring(r.mount_identity from '^linux-dev-([0-9]+)-ino-[0-9]+$') AS volume,
                    r.free_bytes, r.capacity_reported_at IS NOT NULL AND
                       r.capacity_reported_at > clock_timestamp() - interval '120 seconds' AS capacity_fresh
             FROM mesh_transfers t
             JOIN mesh_shared_roots r ON r.id = t.dest_root_id AND r.user_id = t.user_id AND r.device_id = t.dest_device_id
             JOIN mesh_shared_roots sr ON sr.id = t.source_root_id AND sr.user_id = t.user_id AND sr.device_id = t.source_device_id
             JOIN mesh_devices sd ON sd.id = t.source_device_id AND sd.user_id = t.user_id
             JOIN mesh_devices dd ON dd.id = t.dest_device_id AND dd.user_id = t.user_id
             WHERE t.id = {transfer_id} AND t.user_id = {owner} AND t.source_device_id = {source}
               AND t.transport_mode = {mode} AND t.status IN ('pending', 'in_progress')
               AND t.ticket_secret IS NOT NULL AND t.expires_at > clock_timestamp()
               AND sd.revoked_at IS NULL AND dd.revoked_at IS NULL
               AND sd.auth_token_hash={credential}
               AND ((NOT sd.control_session_required AND {session}::text IS NULL)
                 OR (sd.control_session_required AND sd.control_session_hash={session} AND sd.control_session_expires_at>clock_timestamp()))
               AND (NOT sd.control_session_required OR sd.control_session_expires_at>clock_timestamp())
               AND (NOT dd.control_session_required OR dd.control_session_expires_at>clock_timestamp())
               AND ((t.transport_mode = 'iroh_p2p' AND sd.quic_protocol_version = 3 AND dd.quic_protocol_version = 3) OR (t.lan_scoped AND ((t.lan_source_key IS NULL AND dd.lan_protocol_version=1 AND dd.lan_public_key IS NULL AND sd.lan_public_key IS NULL)
                    OR (t.lan_source_key IS NOT NULL AND dd.lan_protocol_version=2 AND sd.lan_protocol_version=2
                    AND dd.lan_public_key=t.lan_dest_key AND sd.lan_public_key=t.lan_source_key))))
               AND sr.allow_read AND sr.available AND r.allow_write AND r.available
               AND dd.last_seen_at > clock_timestamp() - interval '120 seconds'
             FOR UPDATE OF t"
        ).select_one().await?.ok_or_else(|| laravel::abort_with(404, "Active mesh transfer unavailable for this device."))?;
        let size: Option<i64> = row.try_get("size_bytes")?;
        if declared_size.zip(size).is_some_and(|(a,b)| a != b) {
            return Err(laravel::abort_with(404, "Transfer source size changed."));
        }
        let bytes = declared_size.or(size).ok_or_else(|| laravel::abort_with(422, "Exact source size required for Mesh admission."))?;
        let dest: i64 = row.try_get("dest_device_id")?;
        if policy.fleet_mib != 0 {
            if mode != "iroh_p2p" { return Err(laravel::abort_with(429, "Scoped LAN is paused while fleet bandwidth policy is enabled.")); }
            let ready=db::query!("SELECT EXISTS(SELECT 1 FROM mesh_bandwidth_leases l JOIN mesh_devices d ON d.id=l.device_id AND d.qos_session=l.session_id WHERE l.device_id={source} AND l.outgoing AND l.expires_at>clock_timestamp()) AND EXISTS(SELECT 1 FROM mesh_bandwidth_leases l JOIN mesh_devices d ON d.id=l.device_id AND d.qos_session=l.session_id WHERE l.device_id={dest} AND NOT l.outgoing AND l.expires_at>clock_timestamp())").scalar::<bool>().await? == Some(true);
            if !ready { return Err(laravel::abort_with(429,"Mesh bandwidth lease unavailable; transfer remains queued.")); }
        }
        let root_identity: Option<String> = row.try_get("mount_identity")?;
        let volume: Option<String> = row.try_get("volume")?;
        let existing: Option<i64> = row.try_get("reserved_bytes")?;
        let previous_identity: Option<String> = row.try_get("reserved_root_identity")?;
        let fresh: bool = row.try_get::<Option<bool>>("capacity_fresh")?.unwrap_or(false);
        let free: Option<i64> = row.try_get("free_bytes")?;
        let (Some(root_identity), Some(volume), Some(_)) = (root_identity, volume, free) else {
            return Err(laravel::abort_with(409, "Destination volume capacity is unknown."));
        };
        if !fresh {
            return Err(laravel::abort_with(409, "Destination volume capacity is stale."));
        }
        if let Some(reserved) = existing {
            if reserved != bytes || previous_identity.as_deref() != Some(root_identity.as_str()) {
                return Err(laravel::abort_with(409, "Reserved source size or destination identity changed."));
            }
        } else {
            let counts = db::query!(
                "SELECT count(*) AS global_count,
                    count(*) FILTER (WHERE user_id = {owner}) AS account_count,
                    count(*) FILTER (WHERE source_device_id = {source}) AS outgoing_count,
                    count(*) FILTER (WHERE dest_device_id = {dest}) AS incoming_count,
                    count(*) FILTER (WHERE (source_device_id = {source} AND dest_device_id = {dest})
                        OR (source_device_id = {dest} AND dest_device_id = {source})) AS peer_count
                 FROM mesh_transfers
                 WHERE reserved_bytes IS NOT NULL AND (
                    status IN ('pending', 'in_progress') OR
                    (status IN ('failed', 'cancelled') AND completed_at > clock_timestamp() - interval '90 seconds'))"
            ).select_one().await?.ok_or_else(|| laravel::abort_with(500, "Mesh capacity counts unavailable."))?;
            if counts.try_get::<i64>("global_count")? >= policy.global_limit
                || counts.try_get::<i64>("account_count")? >= policy.account_limit
                || counts.try_get::<i64>("outgoing_count")? >= policy.direction_limit
                || counts.try_get::<i64>("incoming_count")? >= policy.direction_limit
                || counts.try_get::<i64>("peer_count")? >= policy.peer_limit {
                return Err(laravel::abort_with(429, "Mesh concurrency limit reached; transfer remains queued."));
            }
            // All roots on the same registered device and Linux st_dev share a
            // capacity budget. The oldest fresh sample is deliberately conservative.
            let capacity = db::query!(
                "WITH samples AS (
                    SELECT min(free_bytes)::bigint AS free_bytes, min(capacity_reported_at) AS sampled_at
                    FROM mesh_shared_roots
                    WHERE device_id = {dest} AND user_id = {owner} AND available
                      AND substring(mount_identity from '^linux-dev-([0-9]+)-ino-[0-9]+$') = {volume}
                      AND capacity_reported_at > clock_timestamp() - interval '120 seconds'
                )
                SELECT COALESCE(s.free_bytes::numeric, 0) >=
                    {bytes}::numeric + {free_reserve}::numeric + COALESCE((
                        SELECT sum(t.reserved_bytes) FROM mesh_transfers t
                        WHERE t.dest_device_id = {dest} AND t.user_id = {owner}
                          AND t.reserved_volume = {volume} AND t.reserved_bytes IS NOT NULL
                          AND (t.status IN ('pending', 'in_progress') OR (t.status = 'failed' AND t.publication_authorized_at IS NOT NULL) OR t.completed_at IS NULL
                            OR s.sampled_at IS NULL
                            OR t.completed_at + interval '90 seconds' >= s.sampled_at)
                    ),0) AS fits FROM samples s"
            ).scalar::<bool>().await? == Some(true);
            if !capacity {
                return Err(laravel::abort_with(409, "Insufficient unreserved destination volume capacity; transfer remains queued."));
            }
        }
        let updated = db::query!(
            "UPDATE mesh_transfers
             SET reserved_bytes = {bytes}, reserved_volume = {volume}, reserved_root_identity = {root_identity},
                 reserved_at = COALESCE(reserved_at, clock_timestamp()),
                 size_bytes = {bytes}, status = 'in_progress', error_message = NULL, updated_at = clock_timestamp()
             WHERE id = {transfer_id} AND user_id = {owner} AND source_device_id = {source}
               AND status IN ('pending', 'in_progress') AND expires_at > clock_timestamp()"
        ).update().await?;
        if updated != 1 { return Err(laravel::abort_with(404, "Active mesh transfer unavailable.")); }
        Ok(())
    }).await
}

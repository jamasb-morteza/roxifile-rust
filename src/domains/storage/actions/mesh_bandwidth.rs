//! Serialized, conservative grants for cooperative scoped QUIC agents.
use crate::domains::storage::dto::{mesh::AuthenticatedMeshDevice, mesh_qos::MeshQosPolicy};
use laravel::db;

// The client uses ten seconds measured from request initiation; the DB holds
// the reservation for twenty seconds after allocation, including lost responses.
pub(super) async fn allocate(
    device: AuthenticatedMeshDevice,
    policy: &MeshQosPolicy,
    session: &str,
    outgoing: bool,
) -> laravel::Result<i64> {
    let owner = device.user_id;
    let id = device.device_id;
    let budget = policy.fleet_mib * 1024 * 1024;
    let ceiling = if outgoing {
        policy.upload_mib
    } else {
        policy.download_mib
    } * 1024
        * 1024;
    let target = db::query!(
        "WITH demand AS (
            SELECT DISTINCT t.user_id, CASE WHEN {outgoing} THEN t.source_device_id ELSE t.dest_device_id END AS device_id
            FROM mesh_transfers t
            JOIN mesh_devices s ON s.id=t.source_device_id AND s.user_id=t.user_id
            JOIN mesh_devices d ON d.id=t.dest_device_id AND d.user_id=t.user_id
            WHERE t.transport_mode='iroh_p2p' AND t.status IN ('pending','in_progress') AND t.ticket_secret IS NOT NULL
              AND t.expires_at > statement_timestamp()
              AND s.revoked_at IS NULL AND d.revoked_at IS NULL
              AND s.connection_type <> 'offline' AND d.connection_type <> 'offline'
              AND EXISTS(SELECT 1 FROM users u WHERE u.id=t.user_id AND u.suspended_at IS NULL)
              AND EXISTS(SELECT 1 FROM mesh_shared_roots r WHERE r.id=t.source_root_id AND r.device_id=s.id AND r.user_id=t.user_id AND r.allow_read AND r.available)
              AND EXISTS(SELECT 1 FROM mesh_shared_roots r WHERE r.id=t.dest_root_id AND r.device_id=d.id AND r.user_id=t.user_id AND r.allow_write AND r.available)
              AND s.quic_protocol_version=3 AND d.quic_protocol_version=3
              AND s.qos_session IS NOT NULL AND d.qos_session IS NOT NULL
              AND s.last_seen_at > statement_timestamp()-interval '20 seconds'
              AND d.last_seen_at > statement_timestamp()-interval '20 seconds'
        ), counts AS (
            SELECT count(DISTINCT user_id)::bigint AS accounts, count(*) FILTER(WHERE user_id={owner})::bigint AS devices,
                   bool_or(device_id={id} AND user_id={owner}) AS wanted FROM demand
        )
        SELECT CASE WHEN wanted THEN LEAST({ceiling}, {budget}/NULLIF(accounts,0)/NULLIF(devices,0)) ELSE 0 END FROM counts"
    ).scalar::<i64>().await?.unwrap_or(0);
    let held = db::query!(
        "SELECT session_id, rate_bps FROM mesh_bandwidth_leases WHERE device_id={id} AND outgoing={outgoing} AND expires_at > clock_timestamp()"
    ).select_one().await?;
    if let Some(row) = &held {
        let previous: i64 = row.try_get("rate_bps")?;
        // Never shrink/reassign an outstanding grant early, even after revocation,
        // configuration changes or a process restart. A smaller share waits for expiry.
        if row.try_get::<String>("session_id")? != session || previous > target {
            return Ok(0);
        }
    }
    let used = db::query!(
        "SELECT COALESCE(sum(rate_bps),0)::bigint FROM mesh_bandwidth_leases WHERE outgoing={outgoing} AND device_id<>{id} AND expires_at>clock_timestamp()"
    ).scalar::<i64>().await?.unwrap_or(0);
    let rate = target.min((budget - used).max(0));
    if rate < 65536
        || held
            .as_ref()
            .is_some_and(|r| r.try_get::<i64>("rate_bps").unwrap_or(i64::MAX) > rate)
    {
        return Ok(0);
    }
    db::query!(
        "INSERT INTO mesh_bandwidth_leases(device_id,user_id,outgoing,session_id,rate_bps,expires_at)
         VALUES ({id},{owner},{outgoing},{session},{rate},clock_timestamp()+interval '20 seconds')
         ON CONFLICT(device_id,outgoing) DO UPDATE SET user_id=EXCLUDED.user_id,session_id=EXCLUDED.session_id,rate_bps=EXCLUDED.rate_bps,expires_at=EXCLUDED.expires_at"
    ).statement().await?;
    Ok(rate)
}

pub(super) async fn guard_budget_change(previous: i64, next: i64) -> laravel::Result<()> {
    if previous == next {
        return Ok(());
    }
    if previous == 0 || next == 0 {
        // Do not switch between leased and unlimited policies while old scoped
        // sessions can still have live tickets.
        let busy = db::query!("SELECT EXISTS(SELECT 1 FROM mesh_transfers WHERE transport_mode='iroh_p2p' AND reserved_bytes IS NOT NULL AND (status IN ('pending','in_progress') OR completed_at IS NULL OR completed_at>clock_timestamp()-interval '90 seconds')) OR EXISTS(SELECT 1 FROM mesh_bandwidth_leases WHERE expires_at>clock_timestamp())").scalar::<bool>().await? == Some(true);
        if busy {
            return Err(laravel::abort_with(
                409,
                "Drain scoped Mesh transfers and outstanding bandwidth leases before toggling the fleet budget.",
            ));
        }
    } else {
        let budget = next * 1024 * 1024;
        let busy=db::query!("SELECT EXISTS(SELECT 1 FROM mesh_bandwidth_leases WHERE expires_at>clock_timestamp() GROUP BY outgoing HAVING sum(rate_bps)>{budget})").scalar::<bool>().await? == Some(true);
        if busy {
            return Err(laravel::abort_with(
                409,
                "Wait for outstanding bandwidth leases to expire before reducing this fleet budget.",
            ));
        }
    }
    Ok(())
}

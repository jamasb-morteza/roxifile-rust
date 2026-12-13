use super::mesh_admission::lock_admission;
use crate::domains::storage::dto::mesh_qos::MeshQosPolicy;
use crate::models::User;
use laravel::{db, hash::Password};
use serde_json::{Value, json};

pub(crate) async fn policy() -> laravel::Result<MeshQosPolicy> {
    let row = db::query!("SELECT revision, global_limit, account_limit, direction_limit, peer_limit, free_reserve_mib, upload_mib, download_mib, adaptive_enabled, fleet_mib FROM mesh_qos_policy WHERE id = 1")
        .select_one().await?.ok_or_else(|| laravel::abort(503))?;
    Ok(MeshQosPolicy {
        revision: row.try_get("revision")?,
        global_limit: row.try_get("global_limit")?,
        account_limit: row.try_get("account_limit")?,
        direction_limit: row.try_get("direction_limit")?,
        peer_limit: row.try_get("peer_limit")?,
        free_reserve_mib: row.try_get("free_reserve_mib")?,
        upload_mib: row.try_get("upload_mib")?,
        download_mib: row.try_get("download_mib")?,
        adaptive_enabled: row.try_get("adaptive_enabled")?,
        fleet_mib: row.try_get("fleet_mib")?,
    })
}

pub(crate) async fn snapshot(actor: &User) -> laravel::Result<Value> {
    if !crate::domains::identity::is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    let row = db::query!(
        "WITH slots AS (
            SELECT * FROM mesh_transfers WHERE reserved_bytes IS NOT NULL AND (
                status IN ('pending', 'in_progress') OR
                (status IN ('failed', 'cancelled') AND completed_at > clock_timestamp() - interval '90 seconds'))
         ), active AS (
            SELECT * FROM mesh_transfers WHERE status IN ('pending','in_progress') AND (transport_mode = 'iroh_p2p' OR lan_scoped)
         )
         , telemetry AS (
            SELECT qos_sample AS sample FROM mesh_devices WHERE revoked_at IS NULL
              AND quic_protocol_version = 3 AND connection_type <> 'offline'
              AND last_seen_at > clock_timestamp() - interval '120 seconds'
              AND qos_sampled_at > clock_timestamp() - interval '120 seconds'
         )
         SELECT p.revision, p.global_limit, p.account_limit, p.direction_limit, p.peer_limit, p.free_reserve_mib, p.upload_mib, p.download_mib, p.adaptive_enabled, p.fleet_mib,
            extract(epoch from clock_timestamp())::bigint AS sampled_at,
            (SELECT count(*) FROM slots) AS occupied,
            (SELECT count(*) FROM slots WHERE status IN ('failed','cancelled')) AS draining,
            (SELECT count(*) FROM active WHERE reserved_bytes IS NULL) AS queued,
            (SELECT count(*) FROM active WHERE reserved_bytes IS NULL AND priority = 'high') AS queued_high,
            (SELECT count(*) FROM active WHERE reserved_bytes IS NULL AND priority = 'normal') AS queued_normal,
            (SELECT count(*) FROM active WHERE reserved_bytes IS NULL AND priority = 'low') AS queued_low,
            (SELECT count(*) FROM active WHERE reserved_bytes IS NOT NULL) AS admitted,
            (SELECT COALESCE(sum(reserved_bytes),0)::text FROM slots) AS reserved_bytes,
            (SELECT COALESCE(sum(transferred_bytes),0)::text FROM active) AS transferred_bytes,
            (SELECT count(*) FROM (SELECT user_id FROM slots GROUP BY user_id HAVING count(*) >= p.account_limit) a) AS saturated_accounts,
            (SELECT count(*) FROM (SELECT source_device_id FROM slots GROUP BY source_device_id HAVING count(*) >= p.direction_limit) a) AS saturated_outgoing,
            (SELECT count(*) FROM (SELECT dest_device_id FROM slots GROUP BY dest_device_id HAVING count(*) >= p.direction_limit) a) AS saturated_incoming,
            (SELECT count(*) FROM (SELECT least(source_device_id,dest_device_id),greatest(source_device_id,dest_device_id) FROM slots GROUP BY 1,2 HAVING count(*) >= p.peer_limit) a) AS saturated_peers
            , (SELECT count(*) FROM mesh_devices WHERE revoked_at IS NULL AND quic_protocol_version = 3 AND connection_type <> 'offline' AND last_seen_at > clock_timestamp() - interval '120 seconds') AS online_quic_agents
            , (SELECT min((sample->'upload'->>'effective_bytes_per_second')::bigint) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS min_upload_limit
            , (SELECT max((sample->'upload'->>'effective_bytes_per_second')::bigint) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS max_upload_limit
            , (SELECT min((sample->'download'->>'effective_bytes_per_second')::bigint) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS min_download_limit
            , (SELECT max((sample->'download'->>'effective_bytes_per_second')::bigint) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS max_download_limit
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS reporting_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint <> p.revision) AS outdated_agents
            , (SELECT sum((sample->'upload'->>'bytes_per_second')::bigint)::text FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS upload_bps
            , (SELECT sum((sample->'download'->>'bytes_per_second')::bigint)::text FROM telemetry WHERE (sample->>'revision')::bigint = p.revision) AS download_bps
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND ((sample->'upload'->>'paced')::boolean OR (sample->'download'->>'paced')::boolean)) AS paced_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND ((sample->'upload'->>'paced')::boolean AND sample->'upload'->>'reason' = 'local_limit' OR (sample->'download'->>'paced')::boolean AND sample->'download'->>'reason' = 'local_limit')) AS locally_paced_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND ((sample->'upload'->>'paced')::boolean AND sample->'upload'->>'reason' = 'central_limit' OR (sample->'download'->>'paced')::boolean AND sample->'download'->>'reason' = 'central_limit')) AS centrally_paced_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND (sample->'upload'->>'reason' = 'io_backpressure' OR sample->'download'->>'reason' = 'io_backpressure')) AS backpressure_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND sample->'upload'->>'reason' = 'interactive_read') AS interactive_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND (sample->'upload'->>'reason' = 'fleet_share' OR sample->'download'->>'reason' = 'fleet_share')) AS fleet_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND (sample->'upload'->>'reason' IN ('music_playback','music_buffer_risk') OR sample->'download'->>'reason' IN ('music_playback','music_buffer_risk'))) AS music_agents
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND (sample->'upload'->>'reason' = 'music_buffer_risk' OR sample->'download'->>'reason' = 'music_buffer_risk')) AS music_risk_agents
            , (SELECT count(*) FROM mesh_bandwidth_leases WHERE expires_at>statement_timestamp()) AS bandwidth_leases
            , (SELECT COALESCE(sum(rate_bps),0)::text FROM mesh_bandwidth_leases WHERE outgoing AND expires_at>statement_timestamp()) AS leased_upload_bps
            , (SELECT COALESCE(sum(rate_bps),0)::text FROM mesh_bandwidth_leases WHERE NOT outgoing AND expires_at>statement_timestamp()) AS leased_download_bps
            , (SELECT count(*) FROM telemetry WHERE (sample->>'revision')::bigint = p.revision AND (sample->'upload'->>'reason'='lease_wait' OR sample->'download'->>'reason'='lease_wait')) AS lease_wait_agents
          FROM mesh_qos_policy p WHERE id = 1"
    ).select_one().await?.ok_or_else(|| laravel::abort(503))?;
    let global_limit = row.try_get::<i64>("global_limit")?;
    let occupied = row.try_get::<i64>("occupied")?;
    Ok(json!({
        "policy": {
            "revision": row.try_get::<i64>("revision")?,
            "global_limit": global_limit,
            "account_limit": row.try_get::<i64>("account_limit")?,
            "direction_limit": row.try_get::<i64>("direction_limit")?,
            "peer_limit": row.try_get::<i64>("peer_limit")?,
            "free_reserve_mib": row.try_get::<i64>("free_reserve_mib")?,
            "upload_mib": row.try_get::<i64>("upload_mib")?,
            "download_mib": row.try_get::<i64>("download_mib")?,
            "adaptive_enabled": row.try_get::<bool>("adaptive_enabled")?,
            "fleet_mib": row.try_get::<i64>("fleet_mib")?,
        },
        "online_quic_agents": row.try_get::<i64>("online_quic_agents")?,
        "min_upload_limit": row.try_get::<Option<i64>>("min_upload_limit")?,
        "max_upload_limit": row.try_get::<Option<i64>>("max_upload_limit")?,
        "min_download_limit": row.try_get::<Option<i64>>("min_download_limit")?,
        "max_download_limit": row.try_get::<Option<i64>>("max_download_limit")?,
        "reporting_agents": row.try_get::<i64>("reporting_agents")?,
        "outdated_agents": row.try_get::<i64>("outdated_agents")?,
        "upload_bps": row.try_get::<Option<String>>("upload_bps")?,
        "download_bps": row.try_get::<Option<String>>("download_bps")?,
        "paced_agents": row.try_get::<i64>("paced_agents")?,
        "locally_paced_agents": row.try_get::<i64>("locally_paced_agents")?,
        "centrally_paced_agents": row.try_get::<i64>("centrally_paced_agents")?,
        "sampled_at": row.try_get::<i64>("sampled_at")?,
        "occupied": occupied,
        "available": (global_limit - occupied).max(0),
        "draining": row.try_get::<i64>("draining")?,
        "queued": row.try_get::<i64>("queued")?,
        "queued_high": row.try_get::<i64>("queued_high")?,
        "queued_normal": row.try_get::<i64>("queued_normal")?,
        "queued_low": row.try_get::<i64>("queued_low")?,
        "backpressure_agents": row.try_get::<i64>("backpressure_agents")?,
        "interactive_agents": row.try_get::<i64>("interactive_agents")?,
        "lease_wait_agents": row.try_get::<i64>("lease_wait_agents")?,
        "bandwidth_leases": row.try_get::<i64>("bandwidth_leases")?,
        "leased_upload_bps": row.try_get::<String>("leased_upload_bps")?,
        "leased_download_bps": row.try_get::<String>("leased_download_bps")?,
        "fleet_agents": row.try_get::<i64>("fleet_agents")?,
        "music_agents": row.try_get::<i64>("music_agents")?,
        "music_risk_agents": row.try_get::<i64>("music_risk_agents")?,
        "admitted": row.try_get::<i64>("admitted")?,
        "reserved_bytes": row.try_get::<String>("reserved_bytes")?,
        "transferred_bytes": row.try_get::<String>("transferred_bytes")?,
        "saturated_accounts": row.try_get::<i64>("saturated_accounts")?,
        "saturated_outgoing": row.try_get::<i64>("saturated_outgoing")?,
        "saturated_incoming": row.try_get::<i64>("saturated_incoming")?,
        "saturated_peers": row.try_get::<i64>("saturated_peers")?,
    }))
}

pub(crate) async fn update(
    actor: &User,
    mut requested: MeshQosPolicy,
    password: &Password,
    rates: (Option<i64>, Option<i64>),
    adaptive_enabled: Option<bool>,
    fleet_mib: Option<i64>,
) -> laravel::Result<MeshQosPolicy> {
    if !crate::domains::identity::is_administrator(actor).await?
        || !laravel::hash::check(password, &actor.password).await
    {
        return Err(laravel::abort(403));
    }
    let owner = i64::try_from(actor.id)?;
    db::transaction(async |_| {
        lock_admission().await?;
        let row = db::query!("SELECT u.password FROM users u JOIN account_administrators a ON a.user_id = u.id WHERE u.id = {owner} AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL FOR SHARE OF u,a")
            .select_one().await?.ok_or_else(|| laravel::abort(403))?;
        if row.try_get::<String>("password")? != actor.password.as_str() {
            return Err(laravel::abort(403));
        }
        let previous = policy().await?;
        requested.upload_mib = rates.0.unwrap_or(previous.upload_mib);
        requested.download_mib = rates.1.unwrap_or(previous.download_mib);
        requested.adaptive_enabled = adaptive_enabled.unwrap_or(previous.adaptive_enabled);
        requested.fleet_mib = fleet_mib.unwrap_or(previous.fleet_mib);
        requested.validate()?;
        super::mesh_bandwidth::guard_budget_change(previous.fleet_mib, requested.fleet_mib).await?;
        let MeshQosPolicy { revision, global_limit, account_limit, direction_limit, peer_limit, free_reserve_mib, upload_mib, download_mib, adaptive_enabled, fleet_mib } = requested;
        let changed = db::query!("UPDATE mesh_qos_policy SET revision = revision + 1, global_limit = {global_limit}, account_limit = {account_limit}, direction_limit = {direction_limit}, peer_limit = {peer_limit}, free_reserve_mib = {free_reserve_mib}, upload_mib = {upload_mib}, download_mib = {download_mib}, adaptive_enabled = {adaptive_enabled}, fleet_mib = {fleet_mib} WHERE id = 1 AND revision = {revision}").update().await?;
        if changed != 1 {
            return Err(laravel::abort_with(409, "Mesh QoS policy changed; reload before saving."));
        }
        let current = policy().await?;
        crate::domains::identity::record_audit_event(Some(owner), None, "mesh_qos_policy_updated", "Mesh QoS policy updated", json!({"previous":previous,"current":current})).await?;
        Ok(current)
    }).await
}

// Allocate and read the policy under the same lock as transfer admission and admin updates.
pub(crate) async fn runtime(
    device: crate::domains::storage::dto::mesh::AuthenticatedMeshDevice,
    session: Option<&str>,
) -> laravel::Result<(MeshQosPolicy, Value)> {
    let (policy, upload, download) = db::transaction(async |_| {
        lock_admission().await?;
        let policy=policy().await?;
        if policy.fleet_mib == 0 { return Ok((policy,None,None)); }
        let Some(session)=session else { return Ok((policy,Some(0),Some(0))); };
        let valid=db::query!("SELECT EXISTS(SELECT 1 FROM mesh_devices WHERE id={device.device_id} AND user_id={device.user_id} AND revoked_at IS NULL AND qos_session={session} AND quic_protocol_version=3)").scalar::<bool>().await? == Some(true);
        if !valid { return Ok((policy,Some(0),Some(0))); }
        db::query!("DELETE FROM mesh_bandwidth_leases WHERE expires_at<=clock_timestamp()").statement().await?;
        let upload=super::mesh_bandwidth::allocate(device,&policy,session,true).await?;
        let download=super::mesh_bandwidth::allocate(device,&policy,session,false).await?;
        Ok((policy,Some(upload),Some(download)))
    }).await?;
    use crate::domains::transfers::playback::{self, Pressure};
    let pressure = if policy.adaptive_enabled {
        playback::read(device.user_id).await
    } else {
        Pressure::Idle
    };
    let playback = match pressure {
        Pressure::Idle => "idle",
        Pressure::Active => "active",
        Pressure::AtRisk => "at_risk",
    };
    let runtime = json!({"revision":policy.revision,"upload_bps":upload,"download_bps":download,"playback":playback,"lease_ttl_ms":10000});
    Ok((policy, runtime))
}

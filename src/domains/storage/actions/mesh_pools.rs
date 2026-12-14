use super::super::dto::{
    mesh::validate_label,
    mesh_pools::{
        CreateStoragePoolDto, PlacementResolution, PoolAvailabilityCopy, PoolFileAvailabilityReport, PoolMemberStatus,
        StoragePoolSummary,
    },
};
use super::mesh;
use crate::domains::identity;
use crate::models::User;
use laravel::db;
use std::collections::HashSet;

struct NormalizedMember {
    provider_kind: String,
    tg_id: Option<i64>,
    s3_id: Option<i64>,
    mesh_dev_id: Option<i64>,
    mesh_root_id: Option<i64>,
    priority: i16,
    role: String,
    enabled: bool,
}

#[derive(Clone)]
struct EvaluatedMember {
    status: PoolMemberStatus,
    telegram_session_id: Option<i64>,
    s3_connection_id: Option<i64>,
    mesh_device_id: Option<i64>,
    mesh_root_id: Option<i64>,
    remaining_numeric: Option<i64>,
}

fn role_rank(role: &str) -> u8 {
    match role {
        "primary" => 0,
        "replica" => 1,
        _ => 2,
    }
}

async fn load_pool_members_evaluated(
    owner: i64,
    pool_id: i64,
    required_bytes: i64,
) -> laravel::Result<Vec<EvaluatedMember>> {
    let online_window = mesh::DEVICE_ONLINE_THRESHOLD_SECONDS;
    let rows = db::query!(
        "SELECT m.id, m.provider_kind, m.telegram_session_id, m.s3_connection_id,
                m.mesh_device_id, m.mesh_root_id, m.priority, m.role, m.enabled,
                -- Telegram fields
                ts.label AS tg_label, ts.kind AS tg_kind, ts.state AS tg_state,
                ts.invalid_session_at IS NOT NULL AS tg_invalid, ts.circuit_state AS tg_circuit,
                ts.quota_bytes AS tg_quota, ts.max_upload_bytes AS tg_max_up,
                (SELECT COALESCE(SUM(t.total_bytes), 0)::bigint
                 FROM telegram_upload_bindings b
                 JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
                 WHERE b.session_id = m.telegram_session_id
                   AND b.user_id = m.user_id
                   AND t.tus_terminated_at IS NULL
                   AND t.state IN ('queued','uploading','finalizing','completed')) AS tg_used,
                -- S3 fields
                sc.label AS s3_label, sc.enabled AS s3_enabled, sc.last_probe_ok AS s3_probe_ok, sc.quota_bytes AS s3_quota,
                (SELECT COALESCE(SUM(r.size_bytes), 0)::bigint
                 FROM s3_object_replicas r
                 WHERE r.s3_connection_id = m.s3_connection_id AND r.user_id = m.user_id) AS s3_used,
                -- Mesh fields
                md.name AS mesh_dev_name, md.revoked_at IS NOT NULL AS mesh_revoked,
                (md.last_seen_at IS NOT NULL
                 AND md.last_seen_at >= clock_timestamp() - make_interval(secs => {online_window}::double precision)
                 AND md.connection_type <> 'offline') AS mesh_online,
                mr.label AS mesh_root_label, mr.available AS mesh_available,
                mr.allow_write AS mesh_allow_write, mr.allow_read AS mesh_allow_read, mr.free_bytes AS mesh_free
         FROM storage_pool_members m
         LEFT JOIN telegram_sessions ts ON ts.id = m.telegram_session_id AND ts.user_id = m.user_id
         LEFT JOIN s3_storage_connections sc ON sc.id = m.s3_connection_id AND sc.user_id = m.user_id
         LEFT JOIN mesh_devices md ON md.id = m.mesh_device_id AND md.user_id = m.user_id
         LEFT JOIN mesh_shared_roots mr ON mr.id = m.mesh_root_id AND mr.device_id = m.mesh_device_id AND mr.user_id = m.user_id
         WHERE m.pool_id = {pool_id} AND m.user_id = {owner}
         ORDER BY m.priority ASC, m.id ASC"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let member_id = r.try_get::<i64>("id")?.to_string();
        let kind: String = r.try_get("provider_kind")?;
        let role: String = r.try_get("role")?;
        let priority: i16 = r.try_get("priority")?;
        let enabled: bool = r.try_get("enabled")?;
        let tg_id: Option<i64> = r.try_get("telegram_session_id")?;
        let s3_id: Option<i64> = r.try_get("s3_connection_id")?;
        let mesh_dev_id: Option<i64> = r.try_get("mesh_device_id")?;
        let mesh_root_id: Option<i64> = r.try_get("mesh_root_id")?;

        let (target_id, label, mut eligible, mut health_status, mut reason, remaining_numeric) = match kind.as_str() {
            "telegram" => {
                let sid = tg_id.unwrap_or(0);
                let raw_label: String = r.try_get::<Option<String>>("tg_label")?.unwrap_or_default();
                let tg_kind: String = r
                    .try_get::<Option<String>>("tg_kind")?
                    .unwrap_or_else(|| "personal".to_owned());
                let lbl = if raw_label.trim().is_empty() {
                    format!("telegram:{tg_kind}:{sid}")
                } else {
                    raw_label
                };
                let state: String = r.try_get::<Option<String>>("tg_state")?.unwrap_or_default();
                let invalid: bool = r.try_get::<Option<bool>>("tg_invalid")?.unwrap_or(true);
                let circuit: String = r
                    .try_get::<Option<String>>("tg_circuit")?
                    .unwrap_or_else(|| "open".to_owned());
                let quota: Option<i64> = r.try_get("tg_quota")?;
                let max_up: Option<i64> = r.try_get("tg_max_up")?;
                let used: i64 = r.try_get::<Option<i64>>("tg_used")?.unwrap_or(0);
                let rem = quota.map(|q| q.saturating_sub(used).max(0));

                if state != "authorized" || invalid {
                    (
                        sid.to_string(),
                        lbl,
                        false,
                        "unavailable",
                        Some("telegram_unauthorized".to_owned()),
                        rem,
                    )
                } else if circuit != "closed" {
                    (
                        sid.to_string(),
                        lbl,
                        false,
                        "degraded",
                        Some(format!("telegram_circuit_{circuit}")),
                        rem,
                    )
                } else if max_up.is_some_and(|m| required_bytes > m) {
                    (
                        sid.to_string(),
                        lbl,
                        false,
                        "healthy",
                        Some("exceeds_max_upload_bytes".to_owned()),
                        rem,
                    )
                } else if rem.is_some_and(|r_left| required_bytes > r_left) {
                    (
                        sid.to_string(),
                        lbl,
                        false,
                        "healthy",
                        Some("quota_insufficient".to_owned()),
                        rem,
                    )
                } else {
                    (sid.to_string(), lbl, true, "healthy", None, rem)
                }
            }
            "s3" => {
                let cid = s3_id.unwrap_or(0);
                let lbl: String = r
                    .try_get::<Option<String>>("s3_label")?
                    .unwrap_or_else(|| format!("s3:{cid}"));
                let s3_en: bool = r.try_get::<Option<bool>>("s3_enabled")?.unwrap_or(false);
                let probe_ok: Option<bool> = r.try_get("s3_probe_ok")?;
                let quota: Option<i64> = r.try_get("s3_quota")?;
                let used: i64 = r.try_get::<Option<i64>>("s3_used")?.unwrap_or(0);
                let rem = quota.map(|q| q.saturating_sub(used).max(0));

                if !s3_en {
                    (
                        cid.to_string(),
                        lbl,
                        false,
                        "unavailable",
                        Some("s3_disabled".to_owned()),
                        rem,
                    )
                } else if probe_ok == Some(false) {
                    (
                        cid.to_string(),
                        lbl,
                        false,
                        "degraded",
                        Some("s3_probe_failed".to_owned()),
                        rem,
                    )
                } else if rem.is_some_and(|r_left| required_bytes > r_left) {
                    (
                        cid.to_string(),
                        lbl,
                        false,
                        "healthy",
                        Some("quota_insufficient".to_owned()),
                        rem,
                    )
                } else {
                    (cid.to_string(), lbl, true, "healthy", None, rem)
                }
            }
            "mesh" => {
                let did = mesh_dev_id.unwrap_or(0);
                let rid = mesh_root_id.unwrap_or(0);
                let dev_name: String = r
                    .try_get::<Option<String>>("mesh_dev_name")?
                    .unwrap_or_else(|| format!("device:{did}"));
                let root_lbl: String = r
                    .try_get::<Option<String>>("mesh_root_label")?
                    .unwrap_or_else(|| format!("root:{rid}"));
                let lbl = format!("{dev_name}/{root_lbl}");
                let revoked: bool = r.try_get::<Option<bool>>("mesh_revoked")?.unwrap_or(true);
                let online: bool = r.try_get::<Option<bool>>("mesh_online")?.unwrap_or(false);
                let avail: bool = r.try_get::<Option<bool>>("mesh_available")?.unwrap_or(false);
                let allow_write: bool = r.try_get::<Option<bool>>("mesh_allow_write")?.unwrap_or(false);
                let free: Option<i64> = r.try_get("mesh_free")?;

                if revoked || !online {
                    (
                        format!("{did}:{rid}"),
                        lbl,
                        false,
                        "unavailable",
                        Some("mesh_device_offline".to_owned()),
                        free,
                    )
                } else if !avail {
                    (
                        format!("{did}:{rid}"),
                        lbl,
                        false,
                        "unavailable",
                        Some("mesh_root_unavailable".to_owned()),
                        free,
                    )
                } else if !allow_write {
                    (
                        format!("{did}:{rid}"),
                        lbl,
                        false,
                        "healthy",
                        Some("mesh_root_read_only".to_owned()),
                        free,
                    )
                } else if free.is_some_and(|f| required_bytes > f) {
                    (
                        format!("{did}:{rid}"),
                        lbl,
                        false,
                        "healthy",
                        Some("free_space_insufficient".to_owned()),
                        free,
                    )
                } else {
                    (format!("{did}:{rid}"), lbl, true, "healthy", None, free)
                }
            }
            _ => (
                "0".to_owned(),
                "unknown".to_owned(),
                false,
                "unavailable",
                Some("unknown_provider".to_owned()),
                None,
            ),
        };

        if !enabled {
            eligible = false;
            health_status = "unavailable";
            reason = Some("member_disabled".to_owned());
        }

        out.push(EvaluatedMember {
            status: PoolMemberStatus {
                id: member_id,
                provider_kind: kind,
                target_id,
                label,
                role,
                priority,
                enabled,
                eligible,
                health_status,
                reason,
                remaining_bytes: remaining_numeric.map(|v| v.to_string()),
            },
            telegram_session_id: tg_id,
            s3_connection_id: s3_id,
            mesh_device_id: mesh_dev_id,
            mesh_root_id,
            remaining_numeric,
        });
    }
    Ok(out)
}

async fn build_pool_summary(owner: i64, row: &laravel::db::Row) -> laravel::Result<StoragePoolSummary> {
    let id: i64 = row.try_get("id")?;
    let min_verified_replicas: i16 = row.try_get("min_verified_replicas")?;
    let evaluated = load_pool_members_evaluated(owner, id, 0).await?;
    let eligible_count = evaluated.iter().filter(|m| m.status.eligible).count();
    let status = if eligible_count == 0 {
        "unavailable"
    } else if eligible_count < usize::try_from(min_verified_replicas).unwrap_or(1)
        || evaluated.iter().any(|m| m.status.enabled && !m.status.eligible)
    {
        "degraded"
    } else {
        "healthy"
    };

    Ok(StoragePoolSummary {
        id: id.to_string(),
        name: row.try_get("name")?,
        placement_policy: row.try_get("placement_policy")?,
        min_verified_replicas,
        allow_failover: row.try_get("allow_failover")?,
        status,
        eligible_member_count: eligible_count,
        members: evaluated.into_iter().map(|m| m.status).collect(),
    })
}

pub async fn create_pool(user: &User, dto: CreateStoragePoolDto) -> laravel::Result<StoragePoolSummary> {
    let owner = identity::owner(user)?;
    let name = validate_label(&dto.name, "storage pool name")?;
    let policy = dto.placement_policy.trim().to_ascii_lowercase();
    if !matches!(
        policy.as_str(),
        "primary_with_failover" | "most_free_space" | "redundant_mirror"
    ) {
        return Err(laravel::abort_with(
            422,
            "Invalid placement_policy (primary_with_failover, most_free_space, or redundant_mirror).",
        ));
    }
    if !(1..=3).contains(&dto.min_verified_replicas) {
        return Err(laravel::abort_with(
            422,
            "min_verified_replicas must be between 1 and 3.",
        ));
    }
    if dto.members.is_empty() || dto.members.len() > 12 {
        return Err(laravel::abort_with(
            422,
            "Storage pool must declare between 1 and 12 members.",
        ));
    }

    let existing_name =
        db::query!("SELECT EXISTS(SELECT 1 FROM storage_pools WHERE user_id = {owner} AND name = {name})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
    if existing_name {
        return Err(laravel::abort_with(
            409,
            "A storage pool with this name already exists.",
        ));
    }

    let mut seen_targets: HashSet<String> = HashSet::new();
    let mut normalized = Vec::with_capacity(dto.members.len());
    for m in &dto.members {
        let kind = m.provider_kind.trim().to_ascii_lowercase();
        let priority = m.priority.unwrap_or(100);
        if !(1..=1000).contains(&priority) {
            return Err(laravel::abort_with(422, "Member priority must be between 1 and 1000."));
        }
        let role = m.role.as_deref().unwrap_or("primary").trim().to_ascii_lowercase();
        if !matches!(role.as_str(), "primary" | "replica" | "failover") {
            return Err(laravel::abort_with(
                422,
                "Member role must be primary, replica, or failover.",
            ));
        }
        let enabled = m.enabled.unwrap_or(true);

        let (tg_id, s3_id, mesh_dev_id, mesh_root_id, dedup_key) = match kind.as_str() {
            "telegram" => {
                let sid = m
                    .telegram_session_id
                    .filter(|v| *v > 0)
                    .ok_or_else(|| laravel::abort_with(422, "telegram_session_id required for telegram member."))?;
                let exists = db::query!(
                    "SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE id = {sid} AND user_id = {owner} AND invalid_session_at IS NULL)"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
                if !exists {
                    return Err(laravel::abort(404));
                }
                (Some(sid), None, None, None, format!("tg:{sid}"))
            }
            "s3" => {
                let cid = m
                    .s3_connection_id
                    .filter(|v| *v > 0)
                    .ok_or_else(|| laravel::abort_with(422, "s3_connection_id required for s3 member."))?;
                let exists = db::query!(
                    "SELECT EXISTS(SELECT 1 FROM s3_storage_connections WHERE id = {cid} AND user_id = {owner})"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
                if !exists {
                    return Err(laravel::abort(404));
                }
                (None, Some(cid), None, None, format!("s3:{cid}"))
            }
            "mesh" => {
                let did = m
                    .mesh_device_id
                    .filter(|v| *v > 0)
                    .ok_or_else(|| laravel::abort_with(422, "mesh_device_id required for mesh member."))?;
                let rid = m
                    .mesh_root_id
                    .filter(|v| *v > 0)
                    .ok_or_else(|| laravel::abort_with(422, "mesh_root_id required for mesh member."))?;
                let row = db::query!(
                    "SELECT d.revoked_at IS NOT NULL AS revoked, r.allow_write
                     FROM mesh_shared_roots r
                     JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
                     WHERE r.id = {rid} AND r.device_id = {did} AND r.user_id = {owner}"
                )
                .select_one()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
                if row.try_get::<bool>("revoked")? {
                    return Err(laravel::abort_with(409, "Selected Mesh device is revoked."));
                }
                if !row.try_get::<bool>("allow_write")? {
                    return Err(laravel::abort_with(409, "Pool Mesh root must permit write access."));
                }
                (None, None, Some(did), Some(rid), format!("mesh:{did}:{rid}"))
            }
            _ => {
                return Err(laravel::abort_with(
                    422,
                    "Invalid member provider_kind (telegram, s3, or mesh).",
                ));
            }
        };

        if !seen_targets.insert(dedup_key) {
            return Err(laravel::abort_with(422, "Duplicate target in storage pool members."));
        }
        normalized.push(NormalizedMember {
            provider_kind: kind,
            tg_id,
            s3_id,
            mesh_dev_id,
            mesh_root_id,
            priority,
            role,
            enabled,
        });
    }

    let pool_row = db::transaction(async |_| {
        let pool_id = db::query!(
            "INSERT INTO storage_pools (user_id, name, placement_policy, min_verified_replicas, allow_failover)
             VALUES ({owner}, {name}, {policy}, {dto.min_verified_replicas}, {dto.allow_failover})
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create storage pool."))?;

        for m in &normalized {
            db::query!(
                "INSERT INTO storage_pool_members (
                    pool_id, user_id, provider_kind, telegram_session_id, s3_connection_id,
                    mesh_device_id, mesh_root_id, priority, role, enabled
                 )
                 VALUES (
                    {pool_id}, {owner}, {m.provider_kind}, {m.tg_id}, {m.s3_id},
                    {m.mesh_dev_id}, {m.mesh_root_id}, {m.priority}, {m.role}, {m.enabled}
                 )"
            )
            .insert()
            .await?;
        }

        db::query!(
            "SELECT id, name, placement_policy, min_verified_replicas, allow_failover
             FROM storage_pools
             WHERE id = {pool_id} AND user_id = {owner}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))
    })
    .await?;

    build_pool_summary(owner, &pool_row).await
}

pub async fn list_pools(user: &User) -> laravel::Result<Vec<StoragePoolSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, name, placement_policy, min_verified_replicas, allow_failover
         FROM storage_pools
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(build_pool_summary(owner, row).await?);
    }
    Ok(out)
}

pub async fn delete_pool(user: &User, pool_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if pool_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid pool identifier."));
    }
    let deleted = db::query!("DELETE FROM storage_pools WHERE id = {pool_id} AND user_id = {owner}")
        .delete()
        .await?;
    if deleted == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub async fn resolve_placement(user: &User, pool_id: i64, required_bytes: i64) -> laravel::Result<PlacementResolution> {
    let owner = identity::owner(user)?;
    if pool_id <= 0 || required_bytes < 0 {
        return Err(laravel::abort_with(422, "Invalid pool_id or required_bytes."));
    }

    let pool = db::query!(
        "SELECT placement_policy, min_verified_replicas, allow_failover
         FROM storage_pools
         WHERE id = {pool_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let policy: String = pool.try_get("placement_policy")?;
    let min_replicas: i16 = pool.try_get("min_verified_replicas")?;
    let allow_failover: bool = pool.try_get("allow_failover")?;

    let evaluated = load_pool_members_evaluated(owner, pool_id, required_bytes).await?;
    let mut eligible: Vec<EvaluatedMember> = Vec::new();
    let mut skipped: Vec<PoolMemberStatus> = Vec::new();
    for item in evaluated {
        if item.status.eligible {
            eligible.push(item);
        } else {
            skipped.push(item.status);
        }
    }

    let (selected_targets, failover_activated) = match policy.as_str() {
        "primary_with_failover" => {
            eligible.sort_by_key(|m| (role_rank(&m.status.role), m.status.priority));
            let Some(chosen) = eligible.first() else {
                return Err(laravel::abort_with(
                    503,
                    "No healthy storage pool member has sufficient capacity.",
                ));
            };
            let is_primary = chosen.status.role == "primary";
            if !is_primary && !allow_failover {
                return Err(laravel::abort_with(
                    503,
                    "No healthy primary storage member available and failover is disabled.",
                ));
            }
            (vec![chosen.status.clone()], !is_primary)
        }
        "most_free_space" => {
            eligible.sort_by(|a, b| {
                let a_key = a.remaining_numeric.map(|v| (0u8, std::cmp::Reverse(v)));
                let b_key = b.remaining_numeric.map(|v| (0u8, std::cmp::Reverse(v)));
                let ord = match (a_key, b_key) {
                    (Some(ak), Some(bk)) => ak.cmp(&bk),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
                ord.then_with(|| a.status.priority.cmp(&b.status.priority))
            });
            let Some(chosen) = eligible.first() else {
                return Err(laravel::abort_with(
                    503,
                    "No healthy storage pool member has sufficient capacity.",
                ));
            };
            let failover = chosen.status.role == "failover";
            if failover && !allow_failover {
                return Err(laravel::abort_with(
                    503,
                    "Only failover storage members are eligible and failover is disabled.",
                ));
            }
            (vec![chosen.status.clone()], failover)
        }
        "redundant_mirror" => {
            eligible.sort_by_key(|m| (role_rank(&m.status.role), m.status.priority));
            let needed = usize::try_from(min_replicas).unwrap_or(1);
            let pool_candidates: Vec<&EvaluatedMember> = if allow_failover {
                eligible.iter().collect()
            } else {
                eligible.iter().filter(|m| m.status.role != "failover").collect()
            };
            if pool_candidates.len() < needed {
                return Err(laravel::abort_with(
                    503,
                    "Insufficient healthy storage pool members to satisfy redundancy policy.",
                ));
            }
            let picked: Vec<PoolMemberStatus> = pool_candidates
                .into_iter()
                .take(needed)
                .map(|m| m.status.clone())
                .collect();
            let failover = picked.iter().any(|m| m.role == "failover");
            (picked, failover)
        }
        _ => {
            return Err(laravel::abort_with(500, "Unsupported placement policy."));
        }
    };

    Ok(PlacementResolution {
        pool_id: pool_id.to_string(),
        placement_policy: policy,
        required_bytes: required_bytes.to_string(),
        failover_activated,
        selected_targets,
        skipped_members: skipped,
    })
}

pub async fn evaluate_file_availability(
    user: &User,
    pool_id: i64,
    file_id: i64,
) -> laravel::Result<PoolFileAvailabilityReport> {
    let owner = identity::owner(user)?;
    if pool_id <= 0 || file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid pool_id or file_id."));
    }

    let pool = db::query!(
        "SELECT min_verified_replicas, allow_failover
         FROM storage_pools
         WHERE id = {pool_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let min_replicas: i16 = pool.try_get("min_verified_replicas")?;
    let allow_failover: bool = pool.try_get("allow_failover")?;

    let file_row = db::query!(
        "SELECT f.object_id, o.size_bytes, o.sha256, encode(o.sha256, 'hex') AS sha256_hex
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         WHERE f.id = {file_id} AND f.user_id = {owner} AND f.deleted_at IS NULL"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let object_id: i64 = file_row.try_get("object_id")?;
    let size_bytes: i64 = file_row.try_get("size_bytes")?;
    let sha_bytes: Vec<u8> = file_row.try_get("sha256")?;
    let sha256_hex: String = file_row.try_get("sha256_hex")?;

    let members = load_pool_members_evaluated(owner, pool_id, 0).await?;
    let online_window = mesh::DEVICE_ONLINE_THRESHOLD_SECONDS;

    let mut copies = Vec::with_capacity(members.len());
    let mut verified_accessible_copies = 0usize;
    let mut verified_offline_copies = 0usize;

    for m in &members {
        if !m.status.enabled {
            copies.push(PoolAvailabilityCopy {
                member_id: m.status.id.clone(),
                provider_kind: m.status.provider_kind.clone(),
                target_id: m.status.target_id.clone(),
                label: m.status.label.clone(),
                role: m.status.role.clone(),
                priority: m.status.priority,
                verified_copy_present: false,
                accessible_now: false,
                status_reason: Some("member_disabled".to_owned()),
            });
            continue;
        }

        let (verified_copy_present, accessible_now, status_reason) = match m.status.provider_kind.as_str() {
            "telegram" => {
                let sid = m.telegram_session_id.unwrap_or(0);
                let has_binding = db::query!(
                    "SELECT EXISTS(
                        SELECT 1 FROM telegram_upload_bindings b
                        JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
                        WHERE b.transfer_id = {object_id} AND b.session_id = {sid} AND b.user_id = {owner}
                          AND t.state = 'completed'
                     )"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
                let acc = has_binding && m.status.health_status == "healthy";
                let rsn = if !has_binding {
                    Some("copy_absent".to_owned())
                } else {
                    m.status.reason.clone()
                };
                (has_binding, acc, rsn)
            }
            "s3" => {
                let cid = m.s3_connection_id.unwrap_or(0);
                let has_replica = db::query!(
                    "SELECT EXISTS(
                        SELECT 1 FROM s3_object_replicas
                        WHERE user_id = {owner} AND s3_connection_id = {cid}
                          AND sha256 = {sha_bytes} AND size_bytes = {size_bytes}
                     )"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
                let acc = has_replica && m.status.health_status == "healthy";
                let rsn = if !has_replica {
                    Some("copy_absent".to_owned())
                } else {
                    m.status.reason.clone()
                };
                (has_replica, acc, rsn)
            }
            "mesh" => {
                let did = m.mesh_device_id.unwrap_or(0);
                let rid = m.mesh_root_id.unwrap_or(0);
                let row = db::query!(
                    "SELECT
                        EXISTS(
                            SELECT 1 FROM mesh_indexed_entries e
                            WHERE e.user_id = {owner} AND e.device_id = {did} AND e.root_id = {rid}
                              AND e.sha256_hex = {sha256_hex} AND e.size_bytes = {size_bytes}
                              AND e.is_directory = false
                        ) AS has_indexed,
                        COALESCE((
                            SELECT (d.revoked_at IS NULL
                                AND d.last_seen_at IS NOT NULL
                                AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {online_window}::double precision)
                                AND d.connection_type <> 'offline'
                                AND r.available AND r.allow_read)
                            FROM mesh_shared_roots r
                            JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
                            WHERE r.id = {rid} AND r.device_id = {did} AND r.user_id = {owner}
                        ), false) AS readable_now"
                )
                .select_one()
                .await?
                .ok_or_else(|| laravel::abort(500))?;
                let has_indexed: bool = row.try_get("has_indexed")?;
                let readable_now: bool = row.try_get("readable_now")?;
                let acc = has_indexed && readable_now;
                let rsn = if !has_indexed {
                    Some("copy_absent".to_owned())
                } else if !readable_now {
                    Some("mesh_offline_or_unreadable".to_owned())
                } else {
                    None
                };
                (has_indexed, acc, rsn)
            }
            _ => (false, false, Some("unknown_provider".to_owned())),
        };

        if verified_copy_present {
            if accessible_now {
                verified_accessible_copies += 1;
            } else {
                verified_offline_copies += 1;
            }
        }

        copies.push(PoolAvailabilityCopy {
            member_id: m.status.id.clone(),
            provider_kind: m.status.provider_kind.clone(),
            target_id: m.status.target_id.clone(),
            label: m.status.label.clone(),
            role: m.status.role.clone(),
            priority: m.status.priority,
            verified_copy_present,
            accessible_now,
            status_reason,
        });
    }

    let mut candidate_reads: Vec<&PoolAvailabilityCopy> = copies
        .iter()
        .filter(|c| c.verified_copy_present && c.accessible_now && (allow_failover || c.role == "primary"))
        .collect();
    candidate_reads.sort_by_key(|c| (role_rank(&c.role), c.priority));

    let recommended_read_target = candidate_reads.first().map(|c| (*c).clone());
    let read_failover_active = recommended_read_target
        .as_ref()
        .is_some_and(|c| c.role != "primary" && verified_offline_copies > 0);
    let available_now = recommended_read_target.is_some();
    let meets_redundancy_target = verified_accessible_copies >= usize::try_from(min_replicas).unwrap_or(1);

    Ok(PoolFileAvailabilityReport {
        pool_id: pool_id.to_string(),
        file_id: file_id.to_string(),
        sha256_hex,
        size_bytes: size_bytes.to_string(),
        available_now,
        meets_redundancy_target,
        min_verified_replicas: min_replicas,
        verified_accessible_copies,
        verified_offline_copies,
        read_failover_active,
        recommended_read_target,
        copies,
    })
}

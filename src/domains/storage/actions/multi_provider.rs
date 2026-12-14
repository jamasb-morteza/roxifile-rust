use super::super::{
    dto::{
        cross_provider::{CreateCrossTransferDto, CrossProviderTransferSummary},
        multi_provider::{
            BackupManifest, BackupManifestFile, BackupManifestReplica, MeshRootQuotaSummary, MultiProviderHealthReport,
            MultiProviderOverview, MultiProviderQuotaSummary, MultiProviderReconciliationReport,
            ProviderKindHealthSummary, ProviderTargetHealth, RecoverReplicaDto, ReplicaVerificationReport,
            S3ConnectionQuotaSummary, S3ReplicaReconciliationEntry, StorageSelectionSummary,
            TelegramConnectionQuotaSummary, TransferReconciliationEntry, UpdateStorageSelectionDto,
        },
    },
    services::s3::{self as s3_svc, S3_MULTIPART_PART_BYTES},
};
use super::{cross_provider, mesh, quota, reconciliation};
use crate::domains::identity;
use crate::models::User;
use laravel::db;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_REPLICA_HASH_VERIFY_BYTES: u64 = 64 * 1024 * 1024;
const BACKUP_MANIFEST_SCHEMA_VERSION: &str = "roxifile.backup-manifest.v1";

fn now_unix_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string()
}

pub async fn get_storage_selection(user: &User) -> laravel::Result<StorageSelectionSummary> {
    let owner = identity::owner(user)?;
    let row = db::query!(
        "SELECT default_provider, default_telegram_session_id, default_s3_connection_id,
                default_mesh_device_id, default_mesh_root_id,
                floor(extract(epoch FROM updated_at))::bigint::text AS updated_at_unix
         FROM storage_provider_preferences
         WHERE user_id = {owner}"
    )
    .select_one()
    .await?;

    if let Some(r) = row {
        Ok(StorageSelectionSummary {
            default_provider: r.try_get("default_provider")?,
            default_telegram_session_id: r
                .try_get::<Option<i64>>("default_telegram_session_id")?
                .map(|v| v.to_string()),
            default_s3_connection_id: r
                .try_get::<Option<i64>>("default_s3_connection_id")?
                .map(|v| v.to_string()),
            default_mesh_device_id: r
                .try_get::<Option<i64>>("default_mesh_device_id")?
                .map(|v| v.to_string()),
            default_mesh_root_id: r.try_get::<Option<i64>>("default_mesh_root_id")?.map(|v| v.to_string()),
            updated_at_unix: r.try_get("updated_at_unix")?,
        })
    } else {
        Ok(StorageSelectionSummary {
            default_provider: "telegram".to_owned(),
            default_telegram_session_id: None,
            default_s3_connection_id: None,
            default_mesh_device_id: None,
            default_mesh_root_id: None,
            updated_at_unix: None,
        })
    }
}

pub async fn update_storage_selection(
    user: &User,
    dto: UpdateStorageSelectionDto,
) -> laravel::Result<StorageSelectionSummary> {
    let owner = identity::owner(user)?;
    let provider = dto.default_provider.trim().to_ascii_lowercase();
    if !matches!(provider.as_str(), "telegram" | "s3" | "mesh") {
        return Err(laravel::abort_with(
            422,
            "Invalid default storage provider (telegram, s3, or mesh).",
        ));
    }

    let mut tg_id: Option<i64> = None;
    let mut s3_id: Option<i64> = None;
    let mut mesh_dev_id: Option<i64> = None;
    let mut mesh_root_id: Option<i64> = None;

    match provider.as_str() {
        "telegram" => {
            if let Some(sid) = dto.telegram_session_id {
                if sid <= 0 {
                    return Err(laravel::abort_with(422, "Invalid telegram_session_id."));
                }
                let row = db::query!(
                    "SELECT state, invalid_session_at IS NOT NULL AS is_invalid
                     FROM telegram_sessions
                     WHERE id = {sid} AND user_id = {owner}"
                )
                .select_one()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
                if row.try_get::<String>("state")? != "authorized" || row.try_get::<bool>("is_invalid")? {
                    return Err(laravel::abort_with(
                        409,
                        "Selected Telegram connection is not authorized.",
                    ));
                }
                tg_id = Some(sid);
            }
        }
        "s3" => {
            let cid = dto
                .s3_connection_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "s3_connection_id is required when selecting S3."))?;
            let row = db::query!(
                "SELECT enabled
                 FROM s3_storage_connections
                 WHERE id = {cid} AND user_id = {owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
            if !row.try_get::<bool>("enabled")? {
                return Err(laravel::abort_with(409, "Selected S3 connection is disabled."));
            }
            s3_id = Some(cid);
        }
        "mesh" => {
            let did = dto
                .mesh_device_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "mesh_device_id is required when selecting Mesh."))?;
            let rid = dto
                .mesh_root_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "mesh_root_id is required when selecting Mesh."))?;

            let dev_row = db::query!(
                "SELECT revoked_at IS NOT NULL AS revoked
                 FROM mesh_devices
                 WHERE id = {did} AND user_id = {owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
            if dev_row.try_get::<bool>("revoked")? {
                return Err(laravel::abort_with(409, "Selected Mesh device is revoked."));
            }

            let root_row = db::query!(
                "SELECT available, allow_write
                 FROM mesh_shared_roots
                 WHERE id = {rid} AND device_id = {did} AND user_id = {owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
            if !root_row.try_get::<bool>("available")? {
                return Err(laravel::abort_with(409, "Selected Mesh root is unavailable."));
            }
            if !root_row.try_get::<bool>("allow_write")? {
                return Err(laravel::abort_with(
                    409,
                    "Selected Mesh root does not grant write permission.",
                ));
            }
            mesh_dev_id = Some(did);
            mesh_root_id = Some(rid);
        }
        _ => unreachable!(),
    }

    let row = db::query!(
        "INSERT INTO storage_provider_preferences (
            user_id, default_provider, default_telegram_session_id,
            default_s3_connection_id, default_mesh_device_id, default_mesh_root_id, updated_at
         )
         VALUES ({owner}, {provider}, {tg_id}, {s3_id}, {mesh_dev_id}, {mesh_root_id}, clock_timestamp())
         ON CONFLICT (user_id) DO UPDATE
           SET default_provider = EXCLUDED.default_provider,
               default_telegram_session_id = EXCLUDED.default_telegram_session_id,
               default_s3_connection_id = EXCLUDED.default_s3_connection_id,
               default_mesh_device_id = EXCLUDED.default_mesh_device_id,
               default_mesh_root_id = EXCLUDED.default_mesh_root_id,
               updated_at = clock_timestamp()
         RETURNING default_provider, default_telegram_session_id, default_s3_connection_id,
                   default_mesh_device_id, default_mesh_root_id,
                   floor(extract(epoch FROM updated_at))::bigint::text AS updated_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to update storage provider selection."))?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;

    Ok(StorageSelectionSummary {
        default_provider: row.try_get("default_provider")?,
        default_telegram_session_id: row
            .try_get::<Option<i64>>("default_telegram_session_id")?
            .map(|v| v.to_string()),
        default_s3_connection_id: row
            .try_get::<Option<i64>>("default_s3_connection_id")?
            .map(|v| v.to_string()),
        default_mesh_device_id: row
            .try_get::<Option<i64>>("default_mesh_device_id")?
            .map(|v| v.to_string()),
        default_mesh_root_id: row
            .try_get::<Option<i64>>("default_mesh_root_id")?
            .map(|v| v.to_string()),
        updated_at_unix: row.try_get("updated_at_unix")?,
    })
}

pub async fn multi_provider_quotas(user: &User) -> laravel::Result<MultiProviderQuotaSummary> {
    let owner = identity::owner(user)?;
    let telegram_account = quota::usage(user).await?;

    let tg_rows = db::query!(
        "SELECT s.id, s.label, s.kind, s.quota_bytes, s.max_upload_bytes,
                COALESCE(SUM(t.total_bytes), 0)::bigint AS used_bytes
         FROM telegram_sessions s
         LEFT JOIN telegram_upload_bindings b ON b.session_id = s.id AND b.user_id = s.user_id
         LEFT JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
           AND t.tus_terminated_at IS NULL
           AND t.state IN ('queued','uploading','finalizing','completed')
         WHERE s.user_id = {owner} AND s.invalid_session_at IS NULL
         GROUP BY s.id, s.label, s.kind, s.quota_bytes, s.max_upload_bytes
         ORDER BY s.is_default DESC, s.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut telegram_connections = Vec::with_capacity(tg_rows.len());
    for r in &tg_rows {
        let used: i64 = r.try_get("used_bytes")?;
        let quota_opt: Option<i64> = r.try_get("quota_bytes")?;
        let remaining = quota_opt.map(|q| q.saturating_sub(used).max(0).to_string());
        telegram_connections.push(TelegramConnectionQuotaSummary {
            id: r.try_get::<i64>("id")?.to_string(),
            label: r.try_get("label")?,
            kind: r.try_get("kind")?,
            used_bytes: used.to_string(),
            quota_bytes: quota_opt.map(|q| q.to_string()),
            remaining_bytes: remaining,
            max_upload_bytes: r.try_get::<Option<i64>>("max_upload_bytes")?.map(|m| m.to_string()),
        });
    }

    let s3_rows = db::query!(
        "SELECT c.id, c.label, c.bucket, c.enabled, c.quota_bytes,
                COUNT(r.id)::bigint AS replica_count,
                COALESCE(SUM(r.size_bytes), 0)::bigint AS used_bytes
         FROM s3_storage_connections c
         LEFT JOIN s3_object_replicas r ON r.s3_connection_id = c.id AND r.user_id = c.user_id
         WHERE c.user_id = {owner}
         GROUP BY c.id, c.label, c.bucket, c.enabled, c.quota_bytes
         ORDER BY c.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut s3_connections = Vec::with_capacity(s3_rows.len());
    let mut total_s3: i128 = 0;
    for r in &s3_rows {
        let used: i64 = r.try_get("used_bytes")?;
        total_s3 += i128::from(used);
        let quota_opt: Option<i64> = r.try_get("quota_bytes")?;
        let remaining = quota_opt.map(|q| q.saturating_sub(used).max(0).to_string());
        s3_connections.push(S3ConnectionQuotaSummary {
            id: r.try_get::<i64>("id")?.to_string(),
            label: r.try_get("label")?,
            bucket: r.try_get("bucket")?,
            enabled: r.try_get("enabled")?,
            replica_count: r.try_get::<i64>("replica_count")?.to_string(),
            used_bytes: used.to_string(),
            quota_bytes: quota_opt.map(|q| q.to_string()),
            remaining_bytes: remaining,
        });
    }

    let online_window = mesh::DEVICE_ONLINE_THRESHOLD_SECONDS;
    let mesh_rows = db::query!(
        "SELECT d.id AS device_id, d.name AS device_name, r.id AS root_id, r.label,
                (d.last_seen_at IS NOT NULL
                 AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {online_window}::double precision)
                 AND d.connection_type <> 'offline') AS online,
                r.available, r.total_bytes, r.free_bytes
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
         WHERE r.user_id = {owner} AND d.revoked_at IS NULL
         ORDER BY d.id DESC, r.id ASC
         LIMIT 100"
    )
    .select()
    .await?;

    let mut mesh_roots = Vec::with_capacity(mesh_rows.len());
    let mut total_mesh_used: i128 = 0;
    for r in &mesh_rows {
        let total: Option<i64> = r.try_get("total_bytes")?;
        let free: Option<i64> = r.try_get("free_bytes")?;
        let used = match (total, free) {
            (Some(t), Some(f)) => {
                let u = t.saturating_sub(f).max(0);
                total_mesh_used += i128::from(u);
                Some(u.to_string())
            }
            _ => None,
        };
        mesh_roots.push(MeshRootQuotaSummary {
            device_id: r.try_get::<i64>("device_id")?.to_string(),
            device_name: r.try_get("device_name")?,
            root_id: r.try_get::<i64>("root_id")?.to_string(),
            label: r.try_get("label")?,
            online: r.try_get("online")?,
            available: r.try_get("available")?,
            total_bytes: total.map(|v| v.to_string()),
            free_bytes: free.map(|v| v.to_string()),
            used_bytes: used,
        });
    }

    let tg_charged: i128 = telegram_account.charged_bytes.parse::<i128>().unwrap_or(0);
    let total_tracked = tg_charged + total_s3 + total_mesh_used;

    Ok(MultiProviderQuotaSummary {
        telegram_account,
        telegram_connections,
        s3_connections,
        mesh_roots,
        total_s3_bytes: total_s3.to_string(),
        total_mesh_used_bytes: total_mesh_used.to_string(),
        total_tracked_bytes: total_tracked.to_string(),
    })
}

fn summarize_kind_health(provider_kind: &'static str, targets: Vec<ProviderTargetHealth>) -> ProviderKindHealthSummary {
    let total = targets.len();
    let healthy = targets.iter().filter(|t| t.status == "healthy").count();
    let degraded = targets.iter().filter(|t| t.status == "degraded").count();
    let unprobed = targets.iter().filter(|t| t.status == "unprobed").count();
    let unavailable = targets
        .iter()
        .filter(|t| matches!(t.status, "unavailable" | "disabled"))
        .count();

    let status = if total == 0 || unavailable == total {
        "unavailable"
    } else if degraded > 0 || (healthy > 0 && unavailable > 0) {
        "degraded"
    } else if healthy > 0 {
        "healthy"
    } else if unprobed > 0 {
        "unprobed"
    } else {
        "degraded"
    };

    ProviderKindHealthSummary {
        provider_kind,
        status,
        total,
        healthy,
        degraded,
        unavailable,
        targets,
    }
}

pub async fn provider_health(user: &User) -> laravel::Result<MultiProviderHealthReport> {
    let owner = identity::owner(user)?;

    let tg_rows = db::query!(
        "SELECT id, label, kind, state, circuit_state, cooldown_reason,
                floor(extract(epoch FROM COALESCE(cooldown_until, updated_at)))::bigint::text AS checked_unix
         FROM telegram_sessions
         WHERE user_id = {owner} AND invalid_session_at IS NULL
         ORDER BY is_default DESC, id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut tg_targets = Vec::with_capacity(tg_rows.len());
    for r in &tg_rows {
        let state: String = r.try_get("state")?;
        let circuit_state: String = r.try_get("circuit_state")?;
        let cooldown_reason: Option<String> = r.try_get("cooldown_reason")?;
        let raw_label: String = r.try_get("label")?;
        let kind: String = r.try_get("kind")?;
        let id = r.try_get::<i64>("id")?.to_string();
        let label = if raw_label.trim().is_empty() {
            format!("telegram:{kind}:{id}")
        } else {
            raw_label
        };

        let (status, detail) = if state != "authorized" {
            ("unavailable", Some(state))
        } else if circuit_state == "closed" {
            ("healthy", None)
        } else {
            ("degraded", cooldown_reason.or(Some(circuit_state)))
        };

        tg_targets.push(ProviderTargetHealth {
            provider_kind: "telegram",
            target_id: id,
            label,
            status,
            detail,
            last_checked_unix: r.try_get("checked_unix")?,
        });
    }

    let s3_rows = db::query!(
        "SELECT id, label, bucket, enabled, last_probe_ok,
                floor(extract(epoch FROM last_probe_at))::bigint::text AS last_probe_unix
         FROM s3_storage_connections
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut s3_targets = Vec::with_capacity(s3_rows.len());
    for r in &s3_rows {
        let enabled: bool = r.try_get("enabled")?;
        let last_probe_ok: Option<bool> = r.try_get("last_probe_ok")?;
        let bucket: String = r.try_get("bucket")?;
        let (status, detail) = if !enabled {
            ("disabled", Some("connection_disabled".to_owned()))
        } else {
            match last_probe_ok {
                Some(true) => ("healthy", Some(format!("bucket:{bucket}"))),
                None => ("unprobed", Some("probe_pending".to_owned())),
                Some(false) => ("degraded", Some("last_probe_failed".to_owned())),
            }
        };
        s3_targets.push(ProviderTargetHealth {
            provider_kind: "s3",
            target_id: r.try_get::<i64>("id")?.to_string(),
            label: r.try_get("label")?,
            status,
            detail,
            last_checked_unix: r.try_get("last_probe_unix")?,
        });
    }

    let online_window = mesh::DEVICE_ONLINE_THRESHOLD_SECONDS;
    let mesh_rows = db::query!(
        "SELECT d.id, d.name, d.connection_type,
                (d.last_seen_at IS NOT NULL
                 AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {online_window}::double precision)
                 AND d.connection_type <> 'offline') AS online,
                floor(extract(epoch FROM d.last_seen_at))::bigint::text AS last_seen_unix,
                COALESCE(COUNT(r.id) FILTER (WHERE r.available), 0)::bigint AS available_roots
         FROM mesh_devices d
         LEFT JOIN mesh_shared_roots r ON r.device_id = d.id AND r.user_id = d.user_id
         WHERE d.user_id = {owner} AND d.revoked_at IS NULL
         GROUP BY d.id, d.name, d.connection_type, d.last_seen_at
         ORDER BY d.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut mesh_targets = Vec::with_capacity(mesh_rows.len());
    for r in &mesh_rows {
        let online: bool = r.try_get("online")?;
        let conn_type: String = r.try_get("connection_type")?;
        let available_roots: i64 = r.try_get("available_roots")?;
        let (status, detail) = if !online {
            ("unavailable", Some(conn_type))
        } else if available_roots > 0 {
            ("healthy", Some(conn_type))
        } else {
            ("degraded", Some("no_available_roots".to_owned()))
        };
        mesh_targets.push(ProviderTargetHealth {
            provider_kind: "mesh",
            target_id: r.try_get::<i64>("id")?.to_string(),
            label: r.try_get("name")?,
            status,
            detail,
            last_checked_unix: r.try_get("last_seen_unix")?,
        });
    }

    let providers = vec![
        summarize_kind_health("telegram", tg_targets),
        summarize_kind_health("s3", s3_targets),
        summarize_kind_health("mesh", mesh_targets),
    ];

    let any_healthy = providers.iter().any(|p| p.healthy > 0);
    let any_degraded = providers.iter().any(|p| p.status == "degraded");
    let any_unavailable = providers.iter().any(|p| p.total > 0 && p.status == "unavailable");
    let overall_status = if !any_healthy && !any_degraded {
        "unavailable"
    } else if any_degraded || any_unavailable {
        "degraded"
    } else {
        "healthy"
    };

    Ok(MultiProviderHealthReport {
        overall_status,
        checked_at_unix: now_unix_string(),
        providers,
    })
}

pub async fn reconcile_multi_provider(user: &User) -> laravel::Result<MultiProviderReconciliationReport> {
    let owner = identity::owner(user)?;
    let catalog_audit = reconciliation::audit(owner, 0).await?;
    let catalog_entries_scanned = catalog_audit.entries.len();
    let catalog_findings_count = catalog_audit.entries.iter().filter(|e| !e.findings.is_empty()).count();

    let replica_rows = db::query!(
        "SELECT r.id, r.s3_connection_id, r.file_id, r.object_key, r.size_bytes,
                encode(r.sha256, 'hex') AS replica_sha256_hex,
                c.enabled AS conn_enabled, c.last_probe_ok,
                f.id IS NOT NULL AS file_exists,
                f.deleted_at IS NOT NULL AS file_trashed,
                o.id IS NOT NULL AS object_exists,
                o.size_bytes AS object_size_bytes,
                encode(o.sha256, 'hex') AS object_sha256_hex
         FROM s3_object_replicas r
         JOIN s3_storage_connections c ON c.id = r.s3_connection_id AND c.user_id = r.user_id
         LEFT JOIN files f ON f.id = r.file_id AND f.user_id = r.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         WHERE r.user_id = {owner}
         ORDER BY r.id DESC
         LIMIT 200"
    )
    .select()
    .await?;

    let s3_replicas_scanned = replica_rows.len();
    let mut s3_replica_findings = Vec::new();
    for r in &replica_rows {
        let mut findings = Vec::new();
        let file_exists: bool = r.try_get("file_exists")?;
        let file_trashed: bool = r.try_get("file_trashed")?;
        let object_exists: bool = r.try_get("object_exists")?;
        let replica_size: i64 = r.try_get("size_bytes")?;
        let replica_sha: String = r.try_get("replica_sha256_hex")?;
        let object_size: Option<i64> = r.try_get("object_size_bytes")?;
        let object_sha: Option<String> = r.try_get("object_sha256_hex")?;
        let conn_enabled: bool = r.try_get("conn_enabled")?;
        let last_probe_ok: Option<bool> = r.try_get("last_probe_ok")?;

        if !file_exists {
            findings.push("replica_orphaned_file");
        } else if file_trashed {
            findings.push("replica_file_trashed");
        }
        if object_exists && (object_size != Some(replica_size) || object_sha.as_deref() != Some(replica_sha.as_str())) {
            findings.push("replica_digest_drift");
        }
        if !conn_enabled {
            findings.push("replica_connection_disabled");
        }
        if last_probe_ok == Some(false) {
            findings.push("replica_connection_probe_failed");
        }

        if !findings.is_empty() {
            s3_replica_findings.push(S3ReplicaReconciliationEntry {
                replica_id: r.try_get::<i64>("id")?.to_string(),
                s3_connection_id: r.try_get::<i64>("s3_connection_id")?.to_string(),
                file_id: r.try_get::<Option<i64>>("file_id")?.map(|v| v.to_string()),
                object_key: r.try_get("object_key")?,
                size_bytes: replica_size.to_string(),
                sha256_hex: replica_sha,
                findings,
            });
        }
    }

    let transfer_rows = db::query!(
        "SELECT id, request_id::text AS request_id_text, operation, source_kind, destination_kind,
                status, verified,
                (status IN ('pending','in_progress') AND updated_at < clock_timestamp() - interval '15 minutes') AS is_stale
         FROM storage_provider_transfers
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 200"
    )
    .select()
    .await?;

    let transfers_scanned = transfer_rows.len();
    let mut transfer_findings = Vec::new();
    for r in &transfer_rows {
        let mut findings = Vec::new();
        let status: String = r.try_get("status")?;
        let verified: bool = r.try_get("verified")?;
        let is_stale: bool = r.try_get("is_stale")?;
        if status == "failed" {
            findings.push("transfer_failed");
        }
        if status == "completed" && !verified {
            findings.push("transfer_unverified_completion");
        }
        if is_stale {
            findings.push("transfer_stale_in_progress");
        }
        if !findings.is_empty() {
            transfer_findings.push(TransferReconciliationEntry {
                transfer_id: r.try_get::<i64>("id")?.to_string(),
                request_id: r.try_get("request_id_text")?,
                operation: r.try_get("operation")?,
                source_kind: r.try_get("source_kind")?,
                destination_kind: r.try_get("destination_kind")?,
                status,
                verified,
                findings,
            });
        }
    }

    let healthy = catalog_findings_count == 0 && s3_replica_findings.is_empty() && transfer_findings.is_empty();

    Ok(MultiProviderReconciliationReport {
        healthy,
        catalog_entries_scanned,
        catalog_findings_count,
        catalog_has_more: catalog_audit.next_after.is_some(),
        s3_replicas_scanned,
        s3_replica_findings,
        transfers_scanned,
        transfer_findings,
    })
}

pub async fn verify_s3_replica(user: &User, replica_id: i64) -> laravel::Result<ReplicaVerificationReport> {
    let owner = identity::owner(user)?;
    if replica_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid replica identifier."));
    }

    let row = db::query!(
        "SELECT r.id, r.s3_connection_id, r.object_key, r.size_bytes, r.sha256,
                floor(extract(epoch FROM r.verified_at))::bigint::text AS verified_at_unix,
                c.enabled
         FROM s3_object_replicas r
         JOIN s3_storage_connections c ON c.id = r.s3_connection_id AND c.user_id = r.user_id
         WHERE r.id = {replica_id} AND r.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let s3_conn_id: i64 = row.try_get("s3_connection_id")?;
    let object_key: String = row.try_get("object_key")?;
    let expected_size: i64 = row.try_get("size_bytes")?;
    let expected_sha: Vec<u8> = row.try_get("sha256")?;
    let expected_sha_hex = cross_provider::hex_lower(&expected_sha);
    let enabled: bool = row.try_get("enabled")?;
    let mut verified_at_unix: Option<String> = row.try_get("verified_at_unix")?;

    if !enabled {
        return Ok(ReplicaVerificationReport {
            replica_id: replica_id.to_string(),
            s3_connection_id: s3_conn_id.to_string(),
            object_key,
            verified: false,
            remote_exists: false,
            expected_size_bytes: expected_size.to_string(),
            remote_size_bytes: None,
            expected_sha256: expected_sha_hex,
            actual_sha256: None,
            findings: vec!["connection_disabled"],
            verified_at_unix,
        });
    }

    let cfg = cross_provider::load_s3_config(owner, s3_conn_id).await?;
    let Some(remote_size) = s3_svc::head_object(&cfg, &object_key).await? else {
        return Ok(ReplicaVerificationReport {
            replica_id: replica_id.to_string(),
            s3_connection_id: s3_conn_id.to_string(),
            object_key,
            verified: false,
            remote_exists: false,
            expected_size_bytes: expected_size.to_string(),
            remote_size_bytes: None,
            expected_sha256: expected_sha_hex,
            actual_sha256: None,
            findings: vec!["remote_missing"],
            verified_at_unix,
        });
    };

    let mut findings = Vec::new();
    let expected_u64 = u64::try_from(expected_size).unwrap_or(0);
    if remote_size != expected_u64 {
        findings.push("size_mismatch");
    }

    let mut actual_sha256 = None;
    if findings.is_empty() {
        if remote_size > MAX_REPLICA_HASH_VERIFY_BYTES {
            findings.push("hash_verification_cap_exceeded");
        } else {
            let mut hasher = Sha256::new();
            let chunk_cap = S3_MULTIPART_PART_BYTES as u64;
            let mut pos: u64 = 0;
            while pos < remote_size {
                let end_inclusive = (pos + chunk_cap - 1).min(remote_size - 1);
                let slice = s3_svc::get_object_range(&cfg, &object_key, pos, end_inclusive).await?;
                hasher.update(&slice);
                pos = end_inclusive + 1;
            }
            let digest: [u8; 32] = hasher.finalize().into();
            let digest_hex = cross_provider::hex_lower(&digest);
            actual_sha256 = Some(digest_hex);
            if digest.as_slice() != expected_sha.as_slice() {
                findings.push("sha256_mismatch");
            }
        }
    }

    let verified = findings.is_empty();
    if verified {
        let updated_ts = db::query!(
            "UPDATE s3_object_replicas
             SET verified_at = clock_timestamp()
             WHERE id = {replica_id} AND user_id = {owner}
             RETURNING floor(extract(epoch FROM verified_at))::bigint::text AS verified_at_unix"
        )
        .scalar::<String>()
        .await?;
        verified_at_unix = updated_ts;
    }

    Ok(ReplicaVerificationReport {
        replica_id: replica_id.to_string(),
        s3_connection_id: s3_conn_id.to_string(),
        object_key,
        verified,
        remote_exists: true,
        expected_size_bytes: expected_size.to_string(),
        remote_size_bytes: Some(remote_size.to_string()),
        expected_sha256: expected_sha_hex,
        actual_sha256,
        findings,
        verified_at_unix,
    })
}

pub async fn export_backup_manifest(user: &User) -> laravel::Result<BackupManifest> {
    let owner = identity::owner(user)?;
    let default_selection = get_storage_selection(user).await?;

    let replica_rows = db::query!(
        "SELECT r.id, r.s3_connection_id, r.file_id, r.object_key, r.size_bytes,
                encode(r.sha256, 'hex') AS sha256_hex,
                floor(extract(epoch FROM r.verified_at))::bigint::text AS verified_at_unix,
                c.bucket
         FROM s3_object_replicas r
         JOIN s3_storage_connections c ON c.id = r.s3_connection_id AND c.user_id = r.user_id
         WHERE r.user_id = {owner}
         ORDER BY r.id ASC
         LIMIT 500"
    )
    .select()
    .await?;

    let mut replicas_by_file: HashMap<i64, Vec<BackupManifestReplica>> = HashMap::new();
    let mut replica_count = 0usize;
    for r in &replica_rows {
        replica_count += 1;
        if let Some(fid) = r.try_get::<Option<i64>>("file_id")? {
            replicas_by_file.entry(fid).or_default().push(BackupManifestReplica {
                replica_id: r.try_get::<i64>("id")?.to_string(),
                s3_connection_id: r.try_get::<i64>("s3_connection_id")?.to_string(),
                bucket: r.try_get("bucket")?,
                object_key: r.try_get("object_key")?,
                size_bytes: r.try_get::<i64>("size_bytes")?.to_string(),
                sha256_hex: r.try_get("sha256_hex")?,
                verified_at_unix: r.try_get("verified_at_unix")?,
            });
        }
    }

    let file_rows = db::query!(
        "SELECT f.id, f.name, f.directory_id, f.current_version,
                o.size_bytes, encode(o.sha256, 'hex') AS sha256_hex, o.mime_type,
                EXISTS(
                    SELECT 1 FROM telegram_upload_bindings b
                    WHERE b.transfer_id = o.id AND b.user_id = f.user_id
                ) AS has_telegram_binding
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         WHERE f.user_id = {owner} AND f.deleted_at IS NULL
         ORDER BY f.id ASC
         LIMIT 500"
    )
    .select()
    .await?;

    let mut files = Vec::with_capacity(file_rows.len());
    for r in &file_rows {
        let fid: i64 = r.try_get("id")?;
        files.push(BackupManifestFile {
            file_id: fid.to_string(),
            name: r.try_get("name")?,
            directory_id: r.try_get::<Option<i64>>("directory_id")?.map(|d| d.to_string()),
            current_version: r.try_get("current_version")?,
            size_bytes: r.try_get::<i64>("size_bytes")?.to_string(),
            sha256_hex: r.try_get("sha256_hex")?,
            mime_type: r.try_get("mime_type")?,
            has_telegram_binding: r.try_get("has_telegram_binding")?,
            s3_replicas: replicas_by_file.remove(&fid).unwrap_or_default(),
        });
    }

    let canonical_payload = serde_json::to_vec(&files)?;
    let manifest_digest: [u8; 32] = Sha256::digest(&canonical_payload).into();
    let manifest_sha256 = cross_provider::hex_lower(&manifest_digest);

    Ok(BackupManifest {
        schema_version: BACKUP_MANIFEST_SCHEMA_VERSION,
        generated_at_unix: now_unix_string(),
        owner_id: owner.to_string(),
        default_selection,
        file_count: files.len(),
        replica_count,
        manifest_sha256,
        files,
    })
}

async fn resolve_recovery_telegram_session(owner: i64, requested: Option<i64>) -> laravel::Result<i64> {
    if let Some(sid) = requested {
        if sid <= 0 {
            return Err(laravel::abort_with(422, "Invalid destination_telegram_session_id."));
        }
        return Ok(sid);
    }

    let pref_sid = db::query!(
        "SELECT s.id
         FROM storage_provider_preferences p
         JOIN telegram_sessions s ON s.id = p.default_telegram_session_id AND s.user_id = p.user_id
         WHERE p.user_id = {owner} AND s.state = 'authorized' AND s.invalid_session_at IS NULL"
    )
    .scalar::<i64>()
    .await?;
    if let Some(sid) = pref_sid {
        return Ok(sid);
    }

    db::query!(
        "SELECT id
         FROM telegram_sessions
         WHERE user_id = {owner} AND state = 'authorized' AND invalid_session_at IS NULL
         ORDER BY is_default DESC, id DESC
         LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| {
        laravel::abort_with(
            409,
            "No authorized Telegram destination connection available for replica recovery.",
        )
    })
}

pub async fn recover_s3_replica(
    user: &User,
    replica_id: i64,
    dto: RecoverReplicaDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let owner = identity::owner(user)?;
    if replica_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid replica identifier."));
    }
    let request_id = cross_provider::validate_uuid_str(&dto.request_id)?;

    // Idempotent replay before touching remote S3.
    let existing_list = cross_provider::list_cross_transfers(user).await?;
    if let Some(found) = existing_list.into_iter().find(|t| t.request_id == request_id) {
        return Ok(found);
    }

    let replica_row = db::query!(
        "SELECT r.s3_connection_id, r.object_key, r.size_bytes, r.sha256, c.enabled
         FROM s3_object_replicas r
         JOIN s3_storage_connections c ON c.id = r.s3_connection_id AND c.user_id = r.user_id
         WHERE r.id = {replica_id} AND r.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    if !replica_row.try_get::<bool>("enabled")? {
        return Err(laravel::abort_with(
            409,
            "Source S3 connection for this replica is disabled.",
        ));
    }

    let s3_conn_id: i64 = replica_row.try_get("s3_connection_id")?;
    let object_key: String = replica_row.try_get("object_key")?;
    let expected_size: i64 = replica_row.try_get("size_bytes")?;
    let expected_sha: Vec<u8> = replica_row.try_get("sha256")?;
    let telegram_session_id = resolve_recovery_telegram_session(owner, dto.destination_telegram_session_id).await?;

    let transfer_dto = CreateCrossTransferDto {
        request_id: request_id.clone(),
        operation: "copy".to_owned(),
        source_kind: "s3".to_owned(),
        source_file_id: None,
        source_connection_id: Some(s3_conn_id),
        source_object_key: Some(object_key),
        source_device_id: None,
        source_root_id: None,
        destination_kind: "telegram".to_owned(),
        destination_connection_id: Some(telegram_session_id),
        destination_object_key: None,
        destination_device_id: None,
        destination_root_id: None,
        destination_directory_id: dto.destination_directory_id,
        destination_name: dto.destination_name,
    };

    cross_provider::import_s3_object_to_telegram(
        owner,
        &request_id,
        "copy",
        &transfer_dto,
        Some(expected_size),
        Some(&expected_sha),
    )
    .await
}

pub async fn overview(user: &User) -> laravel::Result<MultiProviderOverview> {
    let capabilities = cross_provider::capabilities_overview(user).await?;
    let selection = get_storage_selection(user).await?;
    let quotas = multi_provider_quotas(user).await?;
    let health = provider_health(user).await?;

    Ok(MultiProviderOverview {
        capabilities,
        selection,
        quotas,
        health,
    })
}

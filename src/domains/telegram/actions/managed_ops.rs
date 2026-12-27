//! Managed Telegram transactional outbox, independent fan-out hooks, capacity
//! reconciliation, operational alerts, and sanitized beneficiary backup export (`ROXI-MTG.14`).
use std::collections::HashSet;

use laravel::db;
use laravel::notification;
use serde_json::{Value, json};

use crate::domains::identity;
use crate::domains::telegram::dto::managed_ops::{
    BackupChecklistItem, ManagedAccountCapacitySummary, ManagedBackupDriveEntry, ManagedBackupExport,
    ManagedBackupFileEntry, ManagedBackupSummary, ManagedHookKind, ManagedOperationalAlertSummary, ManagedOpsOverview,
    ManagedOutboxDispatchReport, ManagedReconciliationRunSummary,
};
use crate::events::{CacheInvalidationRequested, CacheInvalidationScope, StorageNetworkUpdated};
use crate::models::User;
use crate::notifications::ManagedOpsAlertNotification;

const MAX_OUTBOX_ATTEMPTS: i16 = 5;

#[derive(Clone, Debug)]
struct ClaimedOutboxEvent {
    id: i64,
    event_key: String,
    event_type: String,
    user_id: i64,
    drive_id: Option<i64>,
    resource_id: i64,
    payload_json: String,
    attempts: i16,
    audit_done: bool,
    cache_done: bool,
    broadcast_done: bool,
    webhooks_done: bool,
}

#[derive(Clone, Debug)]
struct PendingAlertSpec {
    alert_key: String,
    severity: &'static str,
    category: &'static str,
    message: String,
}

fn webhook_event_for(event_type: &str) -> Option<&'static str> {
    match event_type {
        "pairing_observed" => Some("managed.pairing.observed"),
        "drive_activated" => Some("managed.drive.activated"),
        "access_revoked" => Some("managed.access.revoked"),
        "inbox_imported" => Some("managed.inbox.imported"),
        "transfer_verified" => Some("managed.transfer.verified"),
        _ => None,
    }
}

fn safe_drive_label(label: &str, title: Option<&str>, kind: &str) -> String {
    let trimmed = label.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        return t.to_owned();
    }
    match kind {
        "direct_user" => "Quick Drive".to_owned(),
        "channel" => "Channel Drive".to_owned(),
        "group" => "Group Drive".to_owned(),
        _ => "Managed Drive".to_owned(),
    }
}

fn truncate_msg(raw: String) -> String {
    raw.chars().take(255).collect()
}

fn build_sanitized_payload(
    event_key: &str,
    kind: ManagedHookKind,
    drive_id: Option<i64>,
    resource_id: i64,
    extra: Value,
) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("event_id".to_owned(), json!(event_key));
    map.insert("event".to_owned(), json!(kind.webhook_event_name()));
    map.insert("scope".to_owned(), json!("managed_telegram"));
    if let Some(d) = drive_id {
        map.insert("drive_id".to_owned(), json!(d.to_string()));
    }
    map.insert("resource_id".to_owned(), json!(resource_id.to_string()));
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            // Defense in depth: only allow safe scalar metadata keys in outbox payloads.
            if matches!(
                k.as_str(),
                "generation" | "file_id" | "bytes" | "destination_kind" | "grant_role" | "reason"
            ) {
                map.insert(k, v);
            }
        }
    }
    Value::Object(map)
}

/// Persists a deduplicated transactional outbox event inside the caller's active
/// database transaction. Never pass secrets, peer IDs, session IDs, chat titles, or codes.
pub async fn record_outbox_event(
    event_key: &str,
    kind: ManagedHookKind,
    user_id: i64,
    managed_account_id: Option<i64>,
    drive_id: Option<i64>,
    resource_id: i64,
    extra: Value,
) -> laravel::Result<()> {
    let payload = build_sanitized_payload(event_key, kind, drive_id, resource_id, extra);
    let mut payload_json = serde_json::to_string(&payload)?;
    if payload_json.len() > 2048 {
        payload_json = serde_json::to_string(&json!({
            "event_id": event_key,
            "event": kind.webhook_event_name(),
            "scope": "managed_telegram",
            "resource_id": resource_id.to_string(),
        }))?;
    }
    let event_type = kind.as_str();
    db::query!(
        "INSERT INTO managed_telegram_outbox_events
            (event_key, event_type, user_id, managed_account_id, drive_id, resource_id, payload_json)
         VALUES ({event_key}, {event_type}, {user_id}, {managed_account_id}, {drive_id}, {resource_id}, {payload_json})
         ON CONFLICT (event_key) DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

/// Records `TransferVerified` inside the caller's finalization transaction only when
/// `transfer_id` belongs to a Managed Telegram upload binding.
pub async fn record_transfer_verified_if_managed(user_id: i64, transfer_id: i64, bytes: i64) -> laravel::Result<()> {
    let row = db::query!(
        "SELECT managed_account_id, drive_id, generation
         FROM managed_telegram_uploads
         WHERE transfer_id={transfer_id} AND user_id={user_id}"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let managed_account_id: i64 = row.try_get("managed_account_id")?;
    let drive_id: i64 = row.try_get("drive_id")?;
    let generation: i64 = row.try_get("generation")?;
    let event_key = format!("transfer_verified:{transfer_id}");
    record_outbox_event(
        &event_key,
        ManagedHookKind::TransferVerified,
        user_id,
        Some(managed_account_id),
        Some(drive_id),
        transfer_id,
        json!({
            "generation": generation,
            "bytes": bytes,
        }),
    )
    .await
}

async fn claim_due_outbox(limit: i64) -> laravel::Result<Vec<ClaimedOutboxEvent>> {
    let bounded = limit.clamp(1, 100);
    db::transaction(async |_| {
        let rows = db::query!(
            "SELECT id, event_key, event_type, user_id, drive_id, resource_id, payload_json,
                    attempts, audit_done, cache_done, broadcast_done, webhooks_done
             FROM managed_telegram_outbox_events
             WHERE state='pending' AND available_at <= clock_timestamp()
             ORDER BY available_at ASC, id ASC
             LIMIT {bounded}
             FOR UPDATE SKIP LOCKED"
        )
        .select()
        .await?;
        let mut claimed = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: i64 = row.try_get("id")?;
            db::query!(
                "UPDATE managed_telegram_outbox_events
                 SET available_at = clock_timestamp() + interval '2 minutes',
                     updated_at = clock_timestamp()
                 WHERE id = {id}"
            )
            .update()
            .await?;
            claimed.push(ClaimedOutboxEvent {
                id,
                event_key: row.try_get("event_key")?,
                event_type: row.try_get("event_type")?,
                user_id: row.try_get("user_id")?,
                drive_id: row.try_get("drive_id")?,
                resource_id: row.try_get("resource_id")?,
                payload_json: row.try_get("payload_json")?,
                attempts: row.try_get("attempts")?,
                audit_done: row.try_get("audit_done")?,
                cache_done: row.try_get("cache_done")?,
                broadcast_done: row.try_get("broadcast_done")?,
                webhooks_done: row.try_get("webhooks_done")?,
            });
        }
        Ok(claimed)
    })
    .await
}

async fn run_audit_consumer(ev: &ClaimedOutboxEvent) -> laravel::Result<()> {
    let event_key = ev.event_key.as_str();
    let user_id = ev.user_id;
    let event_type = format!("managed.{}", ev.event_type);
    let summary = truncate_msg(format!("Managed Telegram event: {}", ev.event_type));
    let metadata = json!({
        "event_key": ev.event_key,
        "drive_id": ev.drive_id,
        "resource_id": ev.resource_id,
        "scope": "managed_telegram",
    });
    db::query!(
        "INSERT INTO account_security_audit_logs (target_user_id, event_type, summary, metadata)
         SELECT {user_id}, {event_type}, {summary}, {metadata}::jsonb
         WHERE NOT EXISTS (
             SELECT 1 FROM account_security_audit_logs
             WHERE metadata->>'event_key' = {event_key}
         )"
    )
    .insert()
    .await?;
    Ok(())
}

async fn run_cache_consumer(ev: &ClaimedOutboxEvent) -> laravel::Result<()> {
    CacheInvalidationRequested {
        scope: CacheInvalidationScope::StorageCapabilities { owner: ev.user_id },
    }
    .dispatch()
    .await?;
    CacheInvalidationRequested {
        scope: CacheInvalidationScope::AdminDashboard,
    }
    .dispatch()
    .await?;
    Ok(())
}

async fn run_broadcast_consumer(ev: &ClaimedOutboxEvent) -> laravel::Result<()> {
    StorageNetworkUpdated {
        user_id: ev.user_id,
        provider: "telegram_managed".to_owned(),
        action: ev.event_type.clone(),
        resource_id: ev.resource_id,
    }
    .dispatch()
    .await?;
    Ok(())
}

async fn run_webhooks_consumer(ev: &ClaimedOutboxEvent) -> laravel::Result<()> {
    let Some(webhook_event) = webhook_event_for(&ev.event_type) else {
        return Err(laravel::abort_with(500, "Unknown managed outbox event type."));
    };
    let payload: Value = serde_json::from_str(&ev.payload_json)?;
    let _ =
        crate::domains::identity::webhooks::enqueue_for_user_event(ev.user_id, webhook_event, &ev.event_key, payload)
            .await?;
    Ok(())
}

/// Claims due outbox events using `FOR UPDATE SKIP LOCKED` and executes each
/// consumer (`audit`, `cache`, `broadcast`, `webhooks`) independently outside
/// the claim transaction so partial failures retry without repeating completed consumers.
pub async fn process_due_outbox(batch_limit: i64) -> laravel::Result<ManagedOutboxDispatchReport> {
    let claimed = claim_due_outbox(batch_limit).await?;
    let mut report = ManagedOutboxDispatchReport {
        claimed: claimed.len(),
        ..ManagedOutboxDispatchReport::default()
    };

    for ev in claimed {
        let mut audit_done = ev.audit_done;
        let mut cache_done = ev.cache_done;
        let mut broadcast_done = ev.broadcast_done;
        let mut webhooks_done = ev.webhooks_done;
        let mut errors = Vec::new();

        if !audit_done {
            match run_audit_consumer(&ev).await {
                Ok(()) => audit_done = true,
                Err(err) => errors.push(format!("audit: {err}")),
            }
        }
        if !cache_done {
            match run_cache_consumer(&ev).await {
                Ok(()) => cache_done = true,
                Err(err) => errors.push(format!("cache: {err}")),
            }
        }
        if !broadcast_done {
            match run_broadcast_consumer(&ev).await {
                Ok(()) => broadcast_done = true,
                Err(err) => errors.push(format!("broadcast: {err}")),
            }
        }
        if !webhooks_done {
            match run_webhooks_consumer(&ev).await {
                Ok(()) => webhooks_done = true,
                Err(err) => errors.push(format!("webhooks: {err}")),
            }
        }

        let id = ev.id;
        if audit_done && cache_done && broadcast_done && webhooks_done {
            db::query!(
                "UPDATE managed_telegram_outbox_events
                 SET state='processed',
                     audit_done=TRUE,
                     cache_done=TRUE,
                     broadcast_done=TRUE,
                     webhooks_done=TRUE,
                     processed_at=clock_timestamp(),
                     last_error=NULL,
                     updated_at=clock_timestamp()
                 WHERE id={id}"
            )
            .update()
            .await?;
            report.processed += 1;
        } else {
            let next_attempts = ev.attempts.saturating_add(1);
            let last_error = truncate_msg(errors.join("; "));
            if next_attempts >= MAX_OUTBOX_ATTEMPTS {
                db::query!(
                    "UPDATE managed_telegram_outbox_events
                     SET state='failed',
                         attempts={next_attempts},
                         audit_done={audit_done},
                         cache_done={cache_done},
                         broadcast_done={broadcast_done},
                         webhooks_done={webhooks_done},
                         last_error={last_error},
                         updated_at=clock_timestamp()
                     WHERE id={id}"
                )
                .update()
                .await?;
                report.failed += 1;
            } else {
                let shift = u32::try_from((next_attempts - 1).max(0)).unwrap_or(0).min(6);
                let backoff_seconds = i64::from(30_i32.saturating_mul(1_i32 << shift));
                db::query!(
                    "UPDATE managed_telegram_outbox_events
                     SET attempts={next_attempts},
                         audit_done={audit_done},
                         cache_done={cache_done},
                         broadcast_done={broadcast_done},
                         webhooks_done={webhooks_done},
                         last_error={last_error},
                         available_at=clock_timestamp() + make_interval(secs => {backoff_seconds}::double precision),
                         updated_at=clock_timestamp()
                     WHERE id={id}"
                )
                .update()
                .await?;
                report.retrying += 1;
            }
        }
    }

    Ok(report)
}

async fn sweep_expired_challenges() -> laravel::Result<i32> {
    let p = db::query!(
        "WITH stale AS (
            SELECT id FROM managed_telegram_pairings
            WHERE state IN ('issued','observed') AND expires_at <= clock_timestamp()
            ORDER BY id LIMIT 500 FOR UPDATE SKIP LOCKED
         )
         UPDATE managed_telegram_pairings p
         SET state='expired', updated_at=clock_timestamp()
         FROM stale WHERE p.id=stale.id"
    )
    .update()
    .await?;
    let c = db::query!(
        "WITH stale AS (
            SELECT id FROM managed_telegram_channel_challenges
            WHERE state IN ('issued','observed') AND expires_at <= clock_timestamp()
            ORDER BY id LIMIT 500 FOR UPDATE SKIP LOCKED
         )
         UPDATE managed_telegram_channel_challenges c
         SET state='expired', updated_at=clock_timestamp()
         FROM stale WHERE c.id=stale.id"
    )
    .update()
    .await?;
    let g = db::query!(
        "WITH stale AS (
            SELECT id FROM managed_telegram_group_challenges
            WHERE state IN ('issued','observed') AND expires_at <= clock_timestamp()
            ORDER BY id LIMIT 500 FOR UPDATE SKIP LOCKED
         )
         UPDATE managed_telegram_group_challenges g
         SET state='expired', updated_at=clock_timestamp()
         FROM stale WHERE g.id=stale.id"
    )
    .update()
    .await?;
    Ok(i32::try_from(p.saturating_add(c).saturating_add(g)).unwrap_or(i32::MAX))
}

async fn revoke_stale_workspace_grants() -> laravel::Result<i32> {
    db::transaction(async |_| {
        let rows = db::query!(
            "SELECT g.id, g.drive_id, g.grantee_user_id, d.managed_account_id
             FROM managed_telegram_group_grants g
             JOIN managed_telegram_drives d ON d.id=g.drive_id AND d.destination_kind='group'
             WHERE g.scope='workspace' AND g.state='active'
               AND NOT EXISTS (
                   SELECT 1 FROM sharing_workspace_members wm
                   WHERE wm.workspace_id=g.workspace_id AND wm.user_id=g.grantee_user_id
               )
             ORDER BY g.id
             FOR UPDATE OF g"
        )
        .select()
        .await?;
        if rows.is_empty() {
            return Ok(0);
        }

        let mut affected_drives = HashSet::new();
        let mut revoked_count = 0_i32;
        for row in &rows {
            let grant_id: i64 = row.try_get("id")?;
            let drive_id: i64 = row.try_get("drive_id")?;
            let grantee_id: i64 = row.try_get("grantee_user_id")?;
            let managed_account_id: i64 = row.try_get("managed_account_id")?;
            let changed = db::query!(
                "UPDATE managed_telegram_group_grants
                 SET state='revoked', revoked_at=clock_timestamp(), updated_at=clock_timestamp()
                 WHERE id={grant_id} AND state='active'"
            )
            .update()
            .await?;
            if changed == 1 {
                affected_drives.insert(drive_id);
                revoked_count = revoked_count.saturating_add(1);
                let event_key = format!("access_revoked:stale_workspace_grant:{grant_id}");
                record_outbox_event(
                    &event_key,
                    ManagedHookKind::AccessRevoked,
                    grantee_id,
                    Some(managed_account_id),
                    Some(drive_id),
                    grant_id,
                    json!({
                        "destination_kind": "group",
                        "reason": "workspace_membership_removed",
                    }),
                )
                .await?;
            }
        }
        for drive_id in affected_drives {
            db::query!(
                "UPDATE managed_telegram_drives
                 SET generation=generation+1, updated_at=clock_timestamp()
                 WHERE id={drive_id}"
            )
            .update()
            .await?;
        }
        Ok(revoked_count)
    })
    .await
}

fn utilization_percent(total_allocated: i64, ceiling: i64) -> u32 {
    if ceiling <= 0 || total_allocated <= 0 {
        return 0;
    }
    let pct = (i128::from(total_allocated) * 100) / i128::from(ceiling);
    u32::try_from(pct.clamp(0, 999)).unwrap_or(999)
}

async fn load_account_capacities(owner_filter: Option<i64>) -> laravel::Result<Vec<ManagedAccountCapacitySummary>> {
    let rows = db::query!(
        "SELECT m.id, m.label, m.state, m.quota_mib, m.max_users,
                COALESCE(m.username_verified_at > clock_timestamp() - interval '15 minutes', FALSE) AS username_verified,
                COALESCE(s.state='authorized' AND s.invalid_session_at IS NULL
                 AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
                 AND s.verified_home_dc IS NOT NULL AND s.shared_enabled=FALSE
                 AND s.kind='personal' AND s.telegram_account_id=m.telegram_account_id, FALSE) AS healthy,
                s.quota_bytes AS service_quota_bytes,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN upload_transfers t ON t.id=q.transfer_id
                    JOIN managed_telegram_uploads b ON b.transfer_id=q.transfer_id
                    WHERE b.managed_account_id=m.id AND t.state='completed'
                ), 0)::bigint AS used_bytes,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN upload_transfers t ON t.id=q.transfer_id
                    JOIN managed_telegram_uploads b ON b.transfer_id=q.transfer_id
                    WHERE b.managed_account_id=m.id AND t.state<>'completed'
                ), 0)::bigint AS pending_bytes,
                COALESCE((
                    SELECT COUNT(DISTINCT d.user_id)::bigint
                    FROM managed_telegram_drives d
                    WHERE d.managed_account_id=m.id AND d.state IN ('active','permission_lost')
                ), 0)::bigint AS active_beneficiaries,
                COALESCE((
                    SELECT COUNT(*)::bigint
                    FROM managed_telegram_drives d
                    WHERE d.managed_account_id=m.id AND d.state='permission_lost'
                ), 0)::bigint AS permission_lost_drives,
                COALESCE((
                    SELECT COUNT(*)::bigint
                    FROM managed_telegram_drives d
                    WHERE d.managed_account_id=m.id AND d.state IN ('active','permission_lost')
                      AND COALESCE((
                          SELECT SUM(q.total_bytes)::bigint
                          FROM storage_quota_charges q
                          JOIN managed_telegram_uploads b ON b.transfer_id=q.transfer_id
                          WHERE b.drive_id=d.id
                      ), 0) > LEAST(d.quota_bytes, m.quota_mib * 1048576)
                ), 0)::bigint AS drive_quota_overages,
                COALESCE((
                    SELECT COUNT(*)::bigint
                    FROM managed_telegram_outbox_events o
                    WHERE o.managed_account_id=m.id AND o.state='pending'
                ), 0)::bigint AS outbox_pending,
                COALESCE((
                    SELECT COUNT(*)::bigint
                    FROM managed_telegram_outbox_events o
                    WHERE o.managed_account_id=m.id AND o.state='failed'
                ), 0)::bigint AS outbox_failed
         FROM managed_telegram_accounts m
         JOIN telegram_sessions s ON s.id=m.session_id AND s.user_id=m.owner_user_id
         WHERE ({owner_filter}::bigint IS NULL OR m.owner_user_id={owner_filter})
         ORDER BY m.id ASC"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let id: i64 = row.try_get("id")?;
        let quota_mib: i64 = row.try_get("quota_mib")?;
        let max_users: i64 = row.try_get("max_users")?;
        let service_quota_bytes: Option<i64> = row.try_get("service_quota_bytes")?;
        let used_bytes: i64 = row.try_get("used_bytes")?;
        let pending_bytes: i64 = row.try_get("pending_bytes")?;
        let per_user_quota_bytes = quota_mib.saturating_mul(1_048_576);
        let fleet_ceiling_bytes =
            service_quota_bytes.unwrap_or_else(|| per_user_quota_bytes.saturating_mul(max_users.max(1)));
        let total_allocated = used_bytes.saturating_add(pending_bytes);
        out.push(ManagedAccountCapacitySummary {
            id: id.to_string(),
            label: row.try_get("label")?,
            state: row.try_get("state")?,
            healthy: row.try_get("healthy")?,
            username_verified: row.try_get("username_verified")?,
            used_bytes: used_bytes.to_string(),
            pending_bytes: pending_bytes.to_string(),
            per_user_quota_bytes: per_user_quota_bytes.to_string(),
            service_quota_bytes: service_quota_bytes.map(|v| v.to_string()),
            fleet_ceiling_bytes: fleet_ceiling_bytes.to_string(),
            storage_utilization_percent: utilization_percent(total_allocated, fleet_ceiling_bytes),
            active_beneficiaries: row.try_get("active_beneficiaries")?,
            max_users,
            permission_lost_drives: row.try_get("permission_lost_drives")?,
            drive_quota_overages: row.try_get("drive_quota_overages")?,
            outbox_pending: row.try_get("outbox_pending")?,
            outbox_failed: row.try_get("outbox_failed")?,
        });
    }
    Ok(out)
}

fn evaluate_alerts(cap: &ManagedAccountCapacitySummary) -> Vec<PendingAlertSpec> {
    let mut specs = Vec::new();
    let id = &cap.id;
    let user_pct = utilization_percent(cap.active_beneficiaries, cap.max_users);

    if !cap.healthy {
        specs.push(PendingAlertSpec {
            alert_key: format!("session_unhealthy:{id}"),
            severity: "critical",
            category: "health",
            message: format!("Managed account #{} session requires re-authentication or repair.", id),
        });
    }
    if cap.state == "pairing" && !cap.username_verified {
        specs.push(PendingAlertSpec {
            alert_key: format!("username_stale:{id}"),
            severity: "warning",
            category: "health",
            message: format!("Managed account #{} username verification is stale.", id),
        });
    }
    if cap.storage_utilization_percent >= 95 || user_pct >= 100 {
        specs.push(PendingAlertSpec {
            alert_key: format!("capacity_crit:{id}"),
            severity: "critical",
            category: "capacity",
            message: format!(
                "Managed account #{} near hard limit ({}% storage, {}/{} users).",
                id, cap.storage_utilization_percent, cap.active_beneficiaries, cap.max_users
            ),
        });
    } else if cap.storage_utilization_percent >= 80 || user_pct >= 80 {
        specs.push(PendingAlertSpec {
            alert_key: format!("capacity_warn:{id}"),
            severity: "warning",
            category: "capacity",
            message: format!(
                "Managed account #{} approaching limit ({}% storage, {}/{} users).",
                id, cap.storage_utilization_percent, cap.active_beneficiaries, cap.max_users
            ),
        });
    }
    if cap.drive_quota_overages > 0 {
        specs.push(PendingAlertSpec {
            alert_key: format!("quota_drift:{id}"),
            severity: "warning",
            category: "reconciliation",
            message: format!(
                "Managed account #{} has {} drive(s) exceeding configured quota.",
                id, cap.drive_quota_overages
            ),
        });
    }
    if cap.permission_lost_drives > 0 {
        specs.push(PendingAlertSpec {
            alert_key: format!("permission_lost:{id}"),
            severity: "warning",
            category: "permissions",
            message: format!(
                "Managed account #{} has {} drive(s) in permission_lost state.",
                id, cap.permission_lost_drives
            ),
        });
    }
    if cap.outbox_failed > 0 {
        specs.push(PendingAlertSpec {
            alert_key: format!("outbox_failed:{id}"),
            severity: "warning",
            category: "hooks",
            message: format!(
                "Managed account #{} has {} failed outbox hook event(s).",
                id, cap.outbox_failed
            ),
        });
    }
    specs
}

/// Runs daily or operator-triggered reconciliation across managed Telegram accounts:
/// sweeps expired challenges, revokes stale workspace grants, checks capacity/quota drift,
/// updates/auto-resolves operational alerts, and queues one notification per newly opened alert.
pub async fn reconcile_all(triggered_by: Option<i64>) -> laravel::Result<ManagedReconciliationRunSummary> {
    let expired_challenges_swept = sweep_expired_challenges().await?;
    let stale_workspace_grants_revoked = revoke_stale_workspace_grants().await?;
    let capacities = load_account_capacities(None).await?;

    let owner_rows = db::query!("SELECT id, owner_user_id FROM managed_telegram_accounts ORDER BY id")
        .select()
        .await?;
    let mut owners_by_account = std::collections::HashMap::with_capacity(owner_rows.len());
    for row in &owner_rows {
        let id: i64 = row.try_get("id")?;
        let owner: i64 = row.try_get("owner_user_id")?;
        owners_by_account.insert(id, owner);
    }

    let drives_checked =
        db::query!("SELECT COUNT(*)::integer FROM managed_telegram_drives WHERE state IN ('active','permission_lost')")
            .scalar::<i32>()
            .await?
            .unwrap_or(0);

    let mut permission_lost_total = 0_i32;
    let mut quota_drift_accounts = 0_i32;
    let mut alerts_raised = 0_i32;
    let mut pending_notifications = Vec::new();

    for cap in &capacities {
        let account_id: i64 = cap.id.parse().map_err(|_| laravel::abort(500))?;
        let Some(&owner_id) = owners_by_account.get(&account_id) else {
            continue;
        };
        permission_lost_total =
            permission_lost_total.saturating_add(i32::try_from(cap.permission_lost_drives).unwrap_or(i32::MAX));
        if cap.drive_quota_overages > 0 {
            quota_drift_accounts = quota_drift_accounts.saturating_add(1);
        }

        let specs = evaluate_alerts(cap);
        let active_keys: Vec<String> = specs.iter().map(|s| s.alert_key.clone()).collect();

        for spec in &specs {
            let alert_key = spec.alert_key.as_str();
            let severity = spec.severity;
            let category = spec.category;
            let message = truncate_msg(spec.message.clone());
            let row = db::query!(
                "INSERT INTO managed_telegram_operational_alerts
                    (managed_account_id, owner_user_id, alert_key, severity, category, message, state)
                 VALUES ({account_id}, {owner_id}, {alert_key}, {severity}, {category}, {message}, 'open')
                 ON CONFLICT (alert_key) WHERE state IN ('open','acknowledged')
                 DO UPDATE SET severity=EXCLUDED.severity,
                               message=EXCLUDED.message,
                               updated_at=clock_timestamp()
                 RETURNING id, (notified_at IS NULL) AS needs_notify"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
            let alert_id: i64 = row.try_get("id")?;
            let needs_notify: bool = row.try_get("needs_notify")?;
            if needs_notify {
                alerts_raised = alerts_raised.saturating_add(1);
                pending_notifications.push((
                    alert_id,
                    owner_id,
                    ManagedOpsAlertNotification {
                        managed_account_id: account_id,
                        account_label: cap.label.clone(),
                        severity: severity.to_owned(),
                        category: category.to_owned(),
                        message,
                    },
                ));
            }
        }

        let open_rows = db::query!(
            "SELECT id, alert_key FROM managed_telegram_operational_alerts
             WHERE managed_account_id={account_id} AND state IN ('open','acknowledged')"
        )
        .select()
        .await?;
        for open_row in &open_rows {
            let alert_id: i64 = open_row.try_get("id")?;
            let key: String = open_row.try_get("alert_key")?;
            if !active_keys.iter().any(|k| k == &key) {
                db::query!(
                    "UPDATE managed_telegram_operational_alerts
                     SET state='resolved', resolved_at=clock_timestamp(), updated_at=clock_timestamp()
                     WHERE id={alert_id} AND state IN ('open','acknowledged')"
                )
                .update()
                .await?;
            }
        }
    }

    for (alert_id, owner_id, payload) in pending_notifications {
        if let Ok(uid) = u64::try_from(owner_id)
            && let Ok(Some(owner)) = User::find(uid).await
        {
            match notification::to(&owner).queue(payload).await {
                Ok(()) => {
                    db::query!(
                        "UPDATE managed_telegram_operational_alerts
                         SET notified_at=clock_timestamp(), updated_at=clock_timestamp()
                         WHERE id={alert_id}"
                    )
                    .update()
                    .await?;
                }
                Err(error) => {
                    tracing::warn!(
                        alert_id,
                        owner_id,
                        error = %error,
                        "Failed to queue managed Telegram operational alert notification"
                    );
                }
            }
        }
    }

    let accounts_checked = i32::try_from(capacities.len()).unwrap_or(i32::MAX);
    let summary_json = serde_json::to_string(&json!({
        "accounts_checked": accounts_checked,
        "drives_checked": drives_checked,
        "stale_workspace_grants_revoked": stale_workspace_grants_revoked,
        "expired_challenges_swept": expired_challenges_swept,
        "permission_lost_drives": permission_lost_total,
        "quota_drift_accounts": quota_drift_accounts,
        "alerts_raised": alerts_raised,
    }))?;
    let run_row = db::query!(
        "INSERT INTO managed_telegram_reconciliation_runs (
            triggered_by_user_id, accounts_checked, drives_checked,
            stale_workspace_grants_revoked, expired_challenges_swept,
            permission_lost_drives, quota_drift_accounts, alerts_raised, summary_json
         )
         VALUES (
            {triggered_by}, {accounts_checked}, {drives_checked},
            {stale_workspace_grants_revoked}, {expired_challenges_swept},
            {permission_lost_total}, {quota_drift_accounts}, {alerts_raised}, {summary_json}
         )
         RETURNING id, floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(500))?;

    Ok(ManagedReconciliationRunSummary {
        id: run_row.try_get::<i64>("id")?.to_string(),
        accounts_checked,
        drives_checked,
        stale_workspace_grants_revoked,
        expired_challenges_swept,
        permission_lost_drives: permission_lost_total,
        quota_drift_accounts,
        alerts_raised,
        created_at_unix: run_row.try_get("created_at_unix")?,
    })
}

async fn require_admin(actor: &User) -> laravel::Result<i64> {
    let owner = super::connections::require_verified_owner(actor).await?;
    if !identity::is_administrator(actor).await? {
        return Err(laravel::abort_with(403, "Administrator access required."));
    }
    Ok(owner)
}

pub async fn admin_ops_overview(actor: &User) -> laravel::Result<ManagedOpsOverview> {
    let owner = require_admin(actor).await?;
    let accounts = load_account_capacities(Some(owner)).await?;
    let outbox_pending: i64 = accounts.iter().map(|a| a.outbox_pending).sum();
    let outbox_failed: i64 = accounts.iter().map(|a| a.outbox_failed).sum();

    let alert_rows = db::query!(
        "SELECT id, managed_account_id, alert_key, severity, category, message, state,
                floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix,
                floor(extract(epoch FROM acknowledged_at))::bigint::text AS acknowledged_at_unix,
                floor(extract(epoch FROM resolved_at))::bigint::text AS resolved_at_unix
         FROM managed_telegram_operational_alerts
         WHERE owner_user_id={owner}
         ORDER BY (state='open') DESC, (state='acknowledged') DESC, id DESC
         LIMIT 50"
    )
    .select()
    .await?;
    let mut alerts = Vec::with_capacity(alert_rows.len());
    for row in &alert_rows {
        alerts.push(ManagedOperationalAlertSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            managed_account_id: row.try_get::<i64>("managed_account_id")?.to_string(),
            alert_key: row.try_get("alert_key")?,
            severity: row.try_get("severity")?,
            category: row.try_get("category")?,
            message: row.try_get("message")?,
            state: row.try_get("state")?,
            created_at_unix: row.try_get("created_at_unix")?,
            acknowledged_at_unix: row.try_get("acknowledged_at_unix")?,
            resolved_at_unix: row.try_get("resolved_at_unix")?,
        });
    }

    let run_rows = db::query!(
        "SELECT id, accounts_checked, drives_checked, stale_workspace_grants_revoked,
                expired_challenges_swept, permission_lost_drives, quota_drift_accounts,
                alerts_raised, floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix
         FROM managed_telegram_reconciliation_runs
         ORDER BY id DESC
         LIMIT 10"
    )
    .select()
    .await?;
    let mut recent_runs = Vec::with_capacity(run_rows.len());
    for row in &run_rows {
        recent_runs.push(ManagedReconciliationRunSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            accounts_checked: row.try_get("accounts_checked")?,
            drives_checked: row.try_get("drives_checked")?,
            stale_workspace_grants_revoked: row.try_get("stale_workspace_grants_revoked")?,
            expired_challenges_swept: row.try_get("expired_challenges_swept")?,
            permission_lost_drives: row.try_get("permission_lost_drives")?,
            quota_drift_accounts: row.try_get("quota_drift_accounts")?,
            alerts_raised: row.try_get("alerts_raised")?,
            created_at_unix: row.try_get("created_at_unix")?,
        });
    }

    let backup_checklist = vec![
        BackupChecklistItem {
            key: "postgres_dump".to_owned(),
            label: "Independent PostgreSQL backup".to_owned(),
            detail: "Schedule encrypted off-host pg_dump backups and test periodic pg_restore drills.".to_owned(),
        },
        BackupChecklistItem {
            key: "vault_recovery_kits".to_owned(),
            label: "Private Vault recovery kits".to_owned(),
            detail: "Remind beneficiaries to store downloaded ROXIF001 recovery kits offline.".to_owned(),
        },
        BackupChecklistItem {
            key: "beneficiary_export".to_owned(),
            label: "Beneficiary catalog export".to_owned(),
            detail: "Users can export their SHA-256 verified file manifest from Storage Network.".to_owned(),
        },
    ];

    Ok(ManagedOpsOverview {
        accounts,
        alerts,
        recent_runs,
        outbox_pending,
        outbox_failed,
        backup_checklist,
    })
}

pub async fn admin_run_reconciliation(actor: &User) -> laravel::Result<ManagedReconciliationRunSummary> {
    let owner = require_admin(actor).await?;
    reconcile_all(Some(owner)).await
}

pub async fn acknowledge_alert(actor: &User, alert_id: i64) -> laravel::Result<ManagedOperationalAlertSummary> {
    let owner = require_admin(actor).await?;
    if alert_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid operational alert identifier."));
    }
    let row = db::query!(
        "UPDATE managed_telegram_operational_alerts
         SET state='acknowledged', acknowledged_at=COALESCE(acknowledged_at, clock_timestamp()), updated_at=clock_timestamp()
         WHERE id={alert_id} AND owner_user_id={owner} AND state IN ('open','acknowledged')
         RETURNING id, managed_account_id, alert_key, severity, category, message, state,
                   floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix,
                   floor(extract(epoch FROM acknowledged_at))::bigint::text AS acknowledged_at_unix,
                   floor(extract(epoch FROM resolved_at))::bigint::text AS resolved_at_unix"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Operational alert not found."))?;

    Ok(ManagedOperationalAlertSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        managed_account_id: row.try_get::<i64>("managed_account_id")?.to_string(),
        alert_key: row.try_get("alert_key")?,
        severity: row.try_get("severity")?,
        category: row.try_get("category")?,
        message: row.try_get("message")?,
        state: row.try_get("state")?,
        created_at_unix: row.try_get("created_at_unix")?,
        acknowledged_at_unix: row.try_get("acknowledged_at_unix")?,
        resolved_at_unix: row.try_get("resolved_at_unix")?,
    })
}

/// Exports a strictly owner-scoped, SHA-256 annotated manifest of a beneficiary's
/// non-revoked Managed Telegram drives and active catalog files. Never exposes
/// `service_session_id`, `managed_account_id`, `peer_id`, or `destination_chat_id`.
pub async fn export_beneficiary_backup(actor: &User) -> laravel::Result<ManagedBackupExport> {
    let owner = super::connections::require_verified_owner(actor).await?;
    let drive_rows = db::query!(
        "SELECT d.id, d.label, d.destination_title, d.destination_kind, d.state, d.deletion_policy,
                LEAST(d.quota_bytes, a.quota_mib * 1048576)::bigint AS quota_bytes,
                EXISTS (
                    SELECT 1 FROM managed_protection_vault_envelopes v
                    WHERE v.user_id=d.user_id AND v.drive_id=d.id
                ) AS has_private_vault,
                COALESCE((
                    SELECT SUM(o.size_bytes)::bigint
                    FROM files f
                    JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id
                    JOIN managed_telegram_uploads u ON u.transfer_id=o.id AND u.user_id=f.user_id
                    WHERE f.user_id=d.user_id AND f.deleted_at IS NULL AND u.drive_id=d.id
                ), 0)::bigint AS used_bytes,
                COALESCE((
                    SELECT COUNT(*)::bigint
                    FROM files f
                    JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id
                    JOIN managed_telegram_uploads u ON u.transfer_id=o.id AND u.user_id=f.user_id
                    WHERE f.user_id=d.user_id AND f.deleted_at IS NULL AND u.drive_id=d.id
                ), 0)::bigint AS file_count
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
         WHERE d.user_id={owner} AND d.state IN ('active','permission_lost')
         ORDER BY d.id ASC"
    )
    .select()
    .await?;

    let mut drives = Vec::with_capacity(drive_rows.len());
    let mut vault_count = 0usize;
    for row in &drive_rows {
        let id: i64 = row.try_get("id")?;
        let label: String = row.try_get("label")?;
        let title: Option<String> = row.try_get("destination_title")?;
        let kind: String = row.try_get("destination_kind")?;
        let has_private_vault: bool = row.try_get("has_private_vault")?;
        if has_private_vault {
            vault_count += 1;
        }
        drives.push(ManagedBackupDriveEntry {
            drive_id: id.to_string(),
            label: safe_drive_label(&label, title.as_deref(), &kind),
            destination_kind: kind,
            state: row.try_get("state")?,
            deletion_policy: row.try_get("deletion_policy")?,
            has_private_vault,
            used_bytes: row.try_get::<i64>("used_bytes")?.to_string(),
            quota_bytes: row.try_get::<i64>("quota_bytes")?.to_string(),
            file_count: row.try_get("file_count")?,
        });
    }

    let file_rows = db::query!(
        "SELECT f.id AS file_id, u.drive_id, f.name, o.size_bytes, o.mime_type,
                encode(o.sha256, 'hex') AS sha256_hex,
                (t.protected_header IS NOT NULL OR lower(o.mime_type) = 'application/x-roxifile-encrypted' OR lower(f.name) LIKE '%.roxif') AS is_protected,
                u.origin,
                floor(extract(epoch FROM f.created_at))::bigint::text AS created_at_unix
         FROM files f
         JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id
         JOIN upload_transfers t ON t.id=o.id AND t.user_id=f.user_id
         JOIN managed_telegram_uploads u ON u.transfer_id=o.id AND u.user_id=f.user_id
         JOIN managed_telegram_drives d ON d.id=u.drive_id AND d.user_id=f.user_id
         WHERE f.user_id={owner} AND f.deleted_at IS NULL AND d.state IN ('active','permission_lost')
         ORDER BY f.id ASC
         LIMIT 5000"
    )
    .select()
    .await?;

    let mut files = Vec::with_capacity(file_rows.len());
    let mut total_bytes: i128 = 0;
    let mut protected_file_count = 0usize;
    for row in &file_rows {
        let file_id: i64 = row.try_get("file_id")?;
        let drive_id: i64 = row.try_get("drive_id")?;
        let size_bytes: i64 = row.try_get("size_bytes")?;
        let is_protected: bool = row.try_get("is_protected")?;
        total_bytes += i128::from(size_bytes.max(0));
        if is_protected {
            protected_file_count += 1;
        }
        files.push(ManagedBackupFileEntry {
            file_id: file_id.to_string(),
            drive_id: drive_id.to_string(),
            name: row.try_get("name")?,
            size_bytes: size_bytes.to_string(),
            mime_type: row.try_get("mime_type")?,
            sha256_hex: row.try_get("sha256_hex")?,
            is_protected,
            origin: row.try_get("origin")?,
            created_at_unix: row.try_get("created_at_unix")?,
            download_path: format!("/files/{file_id}/download"),
        });
    }

    let exported_at_unix = laravel::now().timestamp().as_second().to_string();
    Ok(ManagedBackupExport {
        format: "roxifile-managed-export-v1".to_owned(),
        exported_at_unix,
        availability_notice: "Telegram availability is not guaranteed. Keep independent backups of critical files and offline copies of Private Vault recovery kits.".to_owned(),
        summary: ManagedBackupSummary {
            drive_count: drives.len(),
            file_count: files.len(),
            total_bytes: total_bytes.to_string(),
            protected_file_count,
            vault_count,
        },
        drives,
        files,
    })
}

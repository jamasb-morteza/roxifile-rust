use crate::models::User;
use laravel::{db, hash::Password, model::create, validation::Validate};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Validate)]
struct AdministratorInput {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, password(min = 12))]
    password: Password,
}

#[derive(Validate)]
struct ExistingAccount {
    #[validate(required, email, max_length(255))]
    email: String,
}

// The OS operator is the authority for explicit local bootstrap.
fn require_local_operator() -> laravel::Result<()> {
    let context = laravel::context::Context::current().ok_or_else(|| laravel::abort(403))?;
    if context.is_request() || !matches!(laravel::config().app.env.as_str(), "local" | "testing") {
        return Err(laravel::abort_with(
            403,
            "Administrator bootstrap is restricted to local development.",
        ));
    }
    Ok(())
}

pub(in crate::domains::identity) async fn create_administrator(
    name: String,
    email: String,
    password: Password,
) -> laravel::Result<u64> {
    require_local_operator()?;
    let input = AdministratorInput {
        name: name.trim().to_owned(),
        email: email.trim().to_ascii_lowercase(),
        password,
    };
    input.validate().await?;
    if input.password.as_str().len() > 72 {
        return Err(laravel::abort_with(422, "Password exceeds the 72-byte bcrypt limit."));
    }
    let id = db::transaction(async |_| {
        let email = &input.email;
        if db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE lower(email)={email})")
            .scalar::<bool>()
            .await?
            == Some(true)
        {
            return Err(laravel::abort_with(
                409,
                "Account already exists; use user:promote-admin.",
            ));
        }
        let user = create!(User {
            name: &input.name,
            email: &input.email,
            password: &input.password,
            email_verified_at: laravel::now()
        })
        .await?;
        let owner = i64::try_from(user.id)?;
        db::query!("INSERT INTO account_administrators(user_id) VALUES ({owner})")
            .insert()
            .await?;
        record_audit_event(
            Some(owner),
            Some(owner),
            "local_administrator_created",
            "Local administrator account created via CLI bootstrap",
            serde_json::json!({ "source": "cli" }),
        )
        .await?;
        Ok::<_, laravel::Error>(user.id)
    })
    .await?;
    tracing::info!(
        user_id = id,
        event = "local_administrator_created",
        "Account security event"
    );
    Ok(id)
}

pub(in crate::domains::identity) async fn promote_administrator(email: String, verify: bool) -> laravel::Result<u64> {
    require_local_operator()?;
    let input = ExistingAccount {
        email: email.trim().to_ascii_lowercase(),
    };
    input.validate().await?;
    let id=db::transaction(async |_| {
        let email=&input.email;
        let rows=db::query!("SELECT id,email_verified_at IS NOT NULL AS verified FROM users WHERE lower(email)={email} FOR UPDATE").select().await?;
        let [row]=rows.as_slice() else {
            return Err(laravel::abort_with(404,"Expected exactly one existing account."));
        };
        let owner=row.try_get::<i64>("id")?;
        if !row.try_get::<bool>("verified")? {
            if !verify {return Err(laravel::abort_with(403,"Email is unverified; explicitly request --verify."));}
            db::query!("UPDATE users SET email_verified_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id={owner} AND email_verified_at IS NULL").update().await?;
        }
        db::query!("INSERT INTO account_administrators(user_id) VALUES ({owner}) ON CONFLICT(user_id) DO NOTHING").insert().await?;
        record_audit_event(
            Some(owner),
            Some(owner),
            "local_administrator_promoted",
            "Existing account promoted to administrator via CLI bootstrap",
            serde_json::json!({ "manual_verification": verify }),
        )
        .await?;
        Ok::<_,laravel::Error>(u64::try_from(owner)?)
    }).await?;
    tracing::info!(
        user_id = id,
        manual_verification = verify,
        event = "local_administrator_promoted",
        "Account security event"
    );
    Ok(id)
}

pub(crate) async fn is_administrator(actor: &User) -> laravel::Result<bool> {
    let id = i64::try_from(actor.id)?;
    Ok(db::query!("SELECT EXISTS(SELECT 1 FROM account_administrators a JOIN users u ON u.id=a.user_id WHERE u.id={id} AND u.email_verified_at IS NOT NULL)").scalar::<bool>().await? == Some(true))
}

#[derive(Serialize)]
pub(in crate::domains::identity) struct ManagedUser {
    id: String,
    name: String,
    email: String,
    verified: bool,
    administrator: bool,
    current: bool,
    suspended: bool,
    plan_id: Option<String>,
    plan_slug: String,
    plan_name: String,
    effective_limits: crate::domains::identity::dto::plans::EffectiveUserLimits,
    overrides: crate::domains::identity::dto::plans::UserLimitOverrides,
}

#[derive(Serialize)]
pub(in crate::domains::identity) struct SecurityAuditEntry {
    id: String,
    actor_user_id: Option<String>,
    target_user_id: Option<String>,
    event_type: String,
    summary: String,
    created_at_unix: String,
}

#[derive(Serialize)]
pub(in crate::domains::identity) struct AdminOverview {
    database_ok: bool,
    database_latency_ms: u64,
    users_total: i64,
    users_verified: i64,
    users_administrators: i64,
    users_suspended: i64,
    sessions_total: i64,
    sessions_authorized: i64,
    sessions_pending: i64,
    sessions_invalidated: i64,
    sessions_circuit_open: i64,
    sessions_circuit_half_open: i64,
    sessions_cooling_down: i64,
    upload_queued: i64,
    upload_active: i64,
    upload_retry_waiting: i64,
    upload_failed: i64,
    upload_completed: i64,
    download_queued: i64,
    download_ready: i64,
    download_failed: i64,
    storage_verified_objects: i64,
    storage_total_bytes: i64,
    storage_active_files: i64,
    proxies_total: i64,
    proxies_enabled: i64,
    proxies_recent_probe_failures: i64,
    jobs_pending: i64,
    jobs_failed: i64,
    worker_reserved_jobs: i64,
    worker_oldest_pending_age_secs: Option<i64>,
    workflows_active: i64,
    workflows_failed: i64,
    redis_configured: bool,
    redis_ok: bool,
    redis_latency_ms: Option<u64>,
    reverb_configured: bool,
    reverb_ok: bool,
    reverb_latency_ms: Option<u64>,
    spool_path: String,
    spool_reserved_bytes: i64,
    spool_active_reservations: i64,
    spool_disk_total_bytes: Option<i64>,
    spool_disk_free_bytes: Option<i64>,
    mesh_devices_online: i64,
    mesh_transfers_active: i64,
    host_load_1m: Option<f64>,
    host_mem_total_bytes: Option<i64>,
    host_mem_available_bytes: Option<i64>,
    cache_hits: u64,
    cache_misses: u64,
    cache_errors: u64,
    cache_invalidations: u64,
    cache_oversized_skips: u64,
    cache_hit_rate_percent: Option<f64>,
    db_deadlock_retries_total: u64,
    process_rss_bytes: Option<u64>,
    process_open_fds: Option<u64>,
    transfer_upload_bytes_total: u64,
    transfer_upload_part_rpcs_total: u64,
    transfer_upload_part_failures_total: u64,
    transfer_upload_part_avg_latency_ms: Option<f64>,
    transfer_download_bytes_total: u64,
    transfer_download_chunks_total: u64,
    transfer_download_chunk_avg_latency_ms: Option<f64>,
    transfer_retries_scheduled_total: u64,
    telegram_flood_waits_total: u64,
    telegram_flood_wait_seconds_total: u64,
    opentelemetry_compiled: bool,
    opentelemetry_configured: bool,
    error_counts_by_class: crate::observability::correlation::ErrorClassSnapshot,
    resource_budgets: crate::observability::budgets::ResourceBudgetReport,
    recent_security_events: Vec<SecurityAuditEntry>,
}

#[derive(Clone, Serialize, Deserialize)]
struct AdminDashboardDbStats {
    users_total: i64,
    users_verified: i64,
    users_administrators: i64,
    users_suspended: i64,
    sessions_total: i64,
    sessions_authorized: i64,
    sessions_pending: i64,
    sessions_invalidated: i64,
    sessions_circuit_open: i64,
    sessions_circuit_half_open: i64,
    sessions_cooling_down: i64,
    upload_queued: i64,
    upload_active: i64,
    upload_retry_waiting: i64,
    upload_failed: i64,
    upload_completed: i64,
    download_queued: i64,
    download_ready: i64,
    download_failed: i64,
    storage_verified_objects: i64,
    storage_total_bytes: i64,
    storage_active_files: i64,
    proxies_total: i64,
    proxies_enabled: i64,
    proxies_recent_probe_failures: i64,
    jobs_pending: i64,
    jobs_failed: i64,
    worker_reserved_jobs: i64,
    worker_oldest_pending_age_secs: Option<i64>,
    workflows_active: i64,
    workflows_failed: i64,
    spool_reserved_bytes: i64,
    spool_active_reservations: i64,
    mesh_devices_online: i64,
    mesh_transfers_active: i64,
}

async fn probe_redis_health() -> (bool, bool, Option<u64>) {
    let raw = std::env::var("REDIS_URL").unwrap_or_default();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (false, false, None);
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return (true, false, None);
    };
    let Some(host) = parsed.host_str() else {
        return (true, false, None);
    };
    let port = parsed.port().unwrap_or(6379);
    let addr = format!("{host}:{port}");
    let start = Instant::now();
    let probe = tokio::time::timeout(Duration::from_millis(500), async move {
        let mut stream = TcpStream::connect(&addr).await?;
        stream.write_all(b"PING\r\n").await?;
        let mut buf = [0u8; 32];
        let n = stream.read(&mut buf).await?;
        Ok::<bool, std::io::Error>(buf[..n].starts_with(b"+PONG"))
    })
    .await;
    match probe {
        Ok(Ok(true)) => {
            let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            (true, true, Some(ms))
        }
        _ => (true, false, None),
    }
}

async fn probe_spool_disk(path: &str) -> (Option<i64>, Option<i64>) {
    let owned = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let Ok(file) = std::fs::File::open(&owned) else {
            return (None, None);
        };
        let Ok(stat) = rustix::fs::fstatvfs(&file) else {
            return (None, None);
        };
        let total = i64::try_from(stat.f_blocks.saturating_mul(stat.f_frsize)).ok();
        let free = i64::try_from(stat.f_bavail.saturating_mul(stat.f_frsize)).ok();
        (total, free)
    })
    .await
    .unwrap_or((None, None))
}

fn parse_proc_loadavg(contents: &str) -> Option<f64> {
    contents.split_whitespace().next()?.parse::<f64>().ok()
}

fn parse_proc_meminfo(contents: &str) -> (Option<i64>, Option<i64>) {
    let mut total_kb: Option<i64> = None;
    let mut avail_kb: Option<i64> = None;
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|v| v.parse::<i64>().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|v| v.parse::<i64>().ok());
        }
        if total_kb.is_some() && avail_kb.is_some() {
            break;
        }
    }
    (
        total_kb.and_then(|kb| kb.checked_mul(1024)),
        avail_kb.and_then(|kb| kb.checked_mul(1024)),
    )
}

async fn probe_host_telemetry() -> (Option<f64>, Option<i64>, Option<i64>) {
    tokio::task::spawn_blocking(|| {
        let load_1m = std::fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|s| parse_proc_loadavg(&s));
        let (mem_total, mem_avail) = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .map(|s| parse_proc_meminfo(&s))
            .unwrap_or((None, None));
        (load_1m, mem_total, mem_avail)
    })
    .await
    .unwrap_or((None, None, None))
}

pub(crate) async fn record_audit_event(
    actor_user_id: Option<i64>,
    target_user_id: Option<i64>,
    event_type: &str,
    summary: &str,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    let meta_json = metadata.to_string();
    db::query!(
        "INSERT INTO account_security_audit_logs (actor_user_id, target_user_id, event_type, summary, metadata)
         VALUES ({actor_user_id}, {target_user_id}, {event_type}, {summary}, CAST({meta_json} AS jsonb))"
    )
    .insert()
    .await?;
    Ok(())
}

pub(in crate::domains::identity) async fn list_users(
    actor: &User,
    after: i64,
) -> laravel::Result<(Vec<ManagedUser>, Option<String>)> {
    if after < 0 || !is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    let owner = i64::try_from(actor.id)?;
    let rows=db::query!(
        "SELECT u.id,u.name,u.email,u.email_verified_at IS NOT NULL AS verified,
                u.suspended_at IS NOT NULL AS suspended,
                EXISTS(SELECT 1 FROM account_administrators a WHERE a.user_id=u.id) AS administrator,
                u.plan_id,
                p.id AS eff_plan_id,
                COALESCE(p.slug, 'standard') AS plan_slug,
                COALESCE(p.name, 'Standard') AS plan_name,
                COALESCE(o.max_telegram_connections, p.max_telegram_connections, 10) AS eff_max_conns,
                COALESCE(o.max_drives_per_connection, p.max_drives_per_connection, 20) AS eff_max_drives,
                COALESCE(o.max_channel_drives, p.max_channel_drives, 10) AS eff_max_channels,
                COALESCE(o.max_bot_connections, p.max_bot_connections, 5) AS eff_max_bots,
                COALESCE(o.max_concurrent_uploads, p.max_concurrent_uploads, 10) AS eff_max_uploads,
                o.max_telegram_connections AS ov_max_conns,
                o.max_drives_per_connection AS ov_max_drives,
                o.max_channel_drives AS ov_max_channels,
                o.max_bot_connections AS ov_max_bots,
                o.max_concurrent_uploads AS ov_max_uploads
         FROM users u
         LEFT JOIN user_plans p ON p.id = COALESCE(u.plan_id, (SELECT id FROM user_plans WHERE is_default LIMIT 1))
         LEFT JOIN user_limit_overrides o ON o.user_id = u.id
         WHERE u.id>{after}
           AND EXISTS(SELECT 1 FROM account_administrators a JOIN users x ON x.id=a.user_id WHERE x.id={owner} AND x.email_verified_at IS NOT NULL)
         ORDER BY u.id LIMIT 51"
    ).select().await?;
    let mut users = Vec::new();
    for row in rows {
        let id = row.try_get::<i64>("id")?;
        let ov_conns: Option<i32> = row.try_get("ov_max_conns")?;
        let ov_drives: Option<i32> = row.try_get("ov_max_drives")?;
        let ov_channels: Option<i32> = row.try_get("ov_max_channels")?;
        let ov_bots: Option<i32> = row.try_get("ov_max_bots")?;
        let ov_uploads: Option<i32> = row.try_get("ov_max_uploads")?;
        let has_overrides = ov_conns.is_some()
            || ov_drives.is_some()
            || ov_channels.is_some()
            || ov_bots.is_some()
            || ov_uploads.is_some();
        let plan_slug: String = row.try_get("plan_slug")?;
        let plan_name: String = row.try_get("plan_name")?;
        let eff_plan_id = row.try_get::<Option<i64>>("eff_plan_id")?.map(|v| v.to_string());
        users.push(ManagedUser {
            id: id.to_string(),
            name: row.try_get("name")?,
            email: row.try_get("email")?,
            verified: row.try_get("verified")?,
            administrator: row.try_get("administrator")?,
            current: id == owner,
            suspended: row.try_get("suspended")?,
            plan_id: row.try_get::<Option<i64>>("plan_id")?.map(|v| v.to_string()),
            plan_slug: plan_slug.clone(),
            plan_name: plan_name.clone(),
            effective_limits: crate::domains::identity::dto::plans::EffectiveUserLimits {
                plan_id: eff_plan_id,
                plan_slug,
                plan_name,
                max_telegram_connections: row.try_get("eff_max_conns")?,
                max_drives_per_connection: row.try_get("eff_max_drives")?,
                max_channel_drives: row.try_get("eff_max_channels")?,
                max_bot_connections: row.try_get("eff_max_bots")?,
                max_concurrent_uploads: row.try_get("eff_max_uploads")?,
                has_overrides,
            },
            overrides: crate::domains::identity::dto::plans::UserLimitOverrides {
                max_telegram_connections: ov_conns,
                max_drives_per_connection: ov_drives,
                max_channel_drives: ov_channels,
                max_bot_connections: ov_bots,
                max_concurrent_uploads: ov_uploads,
            },
        });
    }
    let next = if users.len() > 50 {
        users.truncate(50);
        users.last().map(|u| u.id.clone())
    } else {
        None
    };
    Ok((users, next))
}

// Restrict initial web administration to other ordinary accounts, no role or password mutation.
pub(in crate::domains::identity) async fn update_user(
    actor: &User,
    target: i64,
    name: String,
    verify: bool,
    password: &Password,
) -> laravel::Result<()> {
    let owner = i64::try_from(actor.id)?;
    let name = name.trim();
    if target <= 0
        || owner == target
        || name.is_empty()
        || name.chars().count() > 255
        || !is_administrator(actor).await?
        || !laravel::hash::check(password, &actor.password).await
    {
        return Err(laravel::abort(403));
    }
    db::transaction(async |_| {
        let row=db::query!("SELECT u.password FROM users u JOIN account_administrators a ON a.user_id=u.id WHERE u.id={owner} AND u.email_verified_at IS NOT NULL FOR SHARE OF u,a").select_one().await?.ok_or_else(||laravel::abort(403))?;
        if row.try_get::<String>("password")? != actor.password.as_str() {return Err(laravel::abort(403));}
        let row=db::query!("SELECT id FROM users WHERE id={target} FOR UPDATE").select_one().await?.ok_or_else(||laravel::abort(404))?;
        let _:i64=row.try_get("id")?;
        if db::query!("SELECT EXISTS(SELECT 1 FROM account_administrators WHERE user_id={target})").scalar::<bool>().await? == Some(true) {return Err(laravel::abort(403));}
        db::query!("UPDATE users SET name={name},email_verified_at=CASE WHEN {verify} THEN COALESCE(email_verified_at,clock_timestamp()) ELSE email_verified_at END,updated_at=clock_timestamp() WHERE id={target}").update().await?;
        record_audit_event(
            Some(owner),
            Some(target),
            "administrator_user_updated",
            "Administrator updated ordinary account details",
            serde_json::json!({ "manual_verification": verify }),
        )
        .await?;
        Ok::<_,laravel::Error>(())
    }).await?;
    tracing::info!(
        actor_id = owner,
        target_id = target,
        manual_verification = verify,
        event = "administrator_user_updated",
        "Account security event"
    );
    crate::observability::cache::bump_admin_dashboard_epoch();
    Ok(())
}

pub(in crate::domains::identity) async fn set_user_suspension(
    actor: &User,
    target: i64,
    suspend: bool,
    reason: Option<String>,
    password: &Password,
) -> laravel::Result<bool> {
    let owner = i64::try_from(actor.id)?;
    let normalized_reason = match reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(text) => {
            if text.chars().count() > 255 || text.chars().any(char::is_control) {
                return Err(laravel::abort_with(422, "Invalid suspension reason."));
            }
            Some(text.to_owned())
        }
    };
    if target <= 0
        || owner == target
        || !is_administrator(actor).await?
        || !laravel::hash::check(password, &actor.password).await
    {
        return Err(laravel::abort(403));
    }
    db::transaction(async |_| {
        let row = db::query!(
            "SELECT u.password FROM users u JOIN account_administrators a ON a.user_id = u.id
             WHERE u.id = {owner} AND u.email_verified_at IS NOT NULL FOR SHARE OF u, a"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(403))?;
        if row.try_get::<String>("password")? != actor.password.as_str() {
            return Err(laravel::abort(403));
        }
        let target_row = db::query!("SELECT id FROM users WHERE id = {target} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let _: i64 = target_row.try_get("id")?;
        if db::query!("SELECT EXISTS(SELECT 1 FROM account_administrators WHERE user_id = {target})")
            .scalar::<bool>()
            .await?
            == Some(true)
        {
            return Err(laravel::abort(403));
        }
        let stored_reason = if suspend { normalized_reason.as_deref() } else { None };
        db::query!(
            "UPDATE users
             SET suspended_at = CASE WHEN {suspend} THEN clock_timestamp() ELSE NULL END,
                 suspended_reason = {stored_reason},
                 updated_at = clock_timestamp()
             WHERE id = {target}"
        )
        .update()
        .await?;
        let event_type = if suspend {
            "administrator_user_suspended"
        } else {
            "administrator_user_unsuspended"
        };
        let summary = if suspend {
            "Administrator suspended account access"
        } else {
            "Administrator lifted account suspension"
        };
        record_audit_event(
            Some(owner),
            Some(target),
            event_type,
            summary,
            serde_json::json!({ "suspended": suspend }),
        )
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;
    crate::observability::cache::bump_admin_dashboard_epoch();
    Ok(suspend)
}

pub(in crate::domains::identity) async fn list_audit_logs(
    actor: &User,
    limit: i64,
) -> laravel::Result<Vec<SecurityAuditEntry>> {
    if !is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    let clamped = limit.clamp(1, 100);
    let rows = db::query!(
        "SELECT id, actor_user_id, target_user_id, event_type, summary,
            extract(epoch from created_at)::bigint::text AS created_at_unix
         FROM account_security_audit_logs
         ORDER BY id DESC
         LIMIT {clamped}"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        out.push(SecurityAuditEntry {
            id: r.try_get::<i64>("id")?.to_string(),
            actor_user_id: r.try_get::<Option<i64>>("actor_user_id")?.map(|v| v.to_string()),
            target_user_id: r.try_get::<Option<i64>>("target_user_id")?.map(|v| v.to_string()),
            event_type: r.try_get("event_type")?,
            summary: r.try_get("summary")?,
            created_at_unix: r.try_get("created_at_unix")?,
        });
    }
    Ok(out)
}

async fn admin_dashboard_fingerprint() -> laravel::Result<String> {
    let row = db::query!(
        "SELECT
            current_database()::text AS db_name,
            (SELECT count(*)::bigint FROM users) AS u_n,
            (SELECT count(*)::bigint FROM users WHERE suspended_at IS NOT NULL) AS u_susp,
            (SELECT count(*)::bigint FROM users WHERE email_verified_at IS NOT NULL) AS u_ver,
            (SELECT count(*)::bigint FROM account_administrators) AS a_n,
            (SELECT count(*)::bigint FROM telegram_sessions) AS ts_n,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE circuit_state = 'open') AS ts_open,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE circuit_state = 'half_open') AS ts_half,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE (cooldown_until IS NOT NULL AND cooldown_until > clock_timestamp()) OR (flood_until IS NOT NULL AND flood_until > clock_timestamp())) AS ts_cool,
            (SELECT count(*)::bigint FROM upload_transfers) AS ut_n,
            (SELECT count(*)::bigint FROM download_cache) AS dc_n,
            (SELECT count(*)::bigint FROM files WHERE deleted_at IS NULL) AS f_n,
            (SELECT count(*)::bigint FROM jobs) AS j_n,
            (SELECT count(*)::bigint FROM failed_jobs) AS fj_n,
            (SELECT count(*)::bigint FROM workflow_runs) AS wr_n,
            (SELECT count(*)::bigint FROM mesh_devices) AS md_n,
            (SELECT count(*)::bigint FROM mesh_transfers) AS mt_n"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Admin metrics unavailable."))?;

    Ok(format!(
        "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
        row.try_get::<String>("db_name")?,
        row.try_get::<i64>("u_n")?,
        row.try_get::<i64>("u_susp")?,
        row.try_get::<i64>("u_ver")?,
        row.try_get::<i64>("a_n")?,
        row.try_get::<i64>("ts_n")?,
        row.try_get::<i64>("ts_open")?,
        row.try_get::<i64>("ts_half")?,
        row.try_get::<i64>("ts_cool")?,
        row.try_get::<i64>("ut_n")?,
        row.try_get::<i64>("dc_n")?,
        row.try_get::<i64>("f_n")?,
        row.try_get::<i64>("j_n")?,
        row.try_get::<i64>("fj_n")?,
        row.try_get::<i64>("wr_n")?,
        row.try_get::<i64>("md_n")?,
        row.try_get::<i64>("mt_n")?,
    ))
}

async fn load_admin_dashboard_db_stats() -> laravel::Result<AdminDashboardDbStats> {
    let row = db::query!(
        "SELECT
            (SELECT count(*)::bigint FROM users) AS users_total,
            (SELECT count(*)::bigint FROM users WHERE email_verified_at IS NOT NULL) AS users_verified,
            (SELECT count(*)::bigint FROM account_administrators) AS users_administrators,
            (SELECT count(*)::bigint FROM users WHERE suspended_at IS NOT NULL) AS users_suspended,
            (SELECT count(*)::bigint FROM telegram_sessions) AS sessions_total,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE state = 'authorized') AS sessions_authorized,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE state = 'pending') AS sessions_pending,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE state = 'invalidated' OR invalid_session_at IS NOT NULL) AS sessions_invalidated,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE circuit_state = 'open') AS sessions_circuit_open,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE circuit_state = 'half_open') AS sessions_circuit_half_open,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE (cooldown_until IS NOT NULL AND cooldown_until > clock_timestamp()) OR (flood_until IS NOT NULL AND flood_until > clock_timestamp())) AS sessions_cooling_down,
            (SELECT count(*)::bigint FROM upload_transfers WHERE state = 'queued') AS upload_queued,
            (SELECT count(*)::bigint FROM upload_transfers WHERE state IN ('transferring','paused','ready_to_publish','publishing','verifying','needs_review','cancellation_requested')) AS upload_active,
            (SELECT count(*)::bigint FROM upload_transfers WHERE state = 'retry_waiting') AS upload_retry_waiting,
            (SELECT count(*)::bigint FROM upload_transfers WHERE state IN ('failed','cancelled')) AS upload_failed,
            (SELECT count(*)::bigint FROM upload_transfers WHERE state = 'completed') AS upload_completed,
            (SELECT count(*)::bigint FROM download_cache WHERE state IN ('queued','retry_waiting')) AS download_queued,
            (SELECT count(*)::bigint FROM download_cache WHERE state = 'ready') AS download_ready,
            (SELECT count(*)::bigint FROM download_cache WHERE state = 'failed') AS download_failed,
            (SELECT count(*)::bigint FROM storage_objects) AS storage_verified_objects,
            (SELECT COALESCE(sum(size_bytes), 0)::bigint FROM storage_objects) AS storage_total_bytes,
            (SELECT count(*)::bigint FROM files WHERE deleted_at IS NULL) AS storage_active_files,
            (SELECT count(*)::bigint FROM telegram_proxies) AS proxies_total,
            (SELECT count(*)::bigint FROM telegram_proxies WHERE enabled) AS proxies_enabled,
            (SELECT count(*)::bigint FROM telegram_proxy_probes WHERE outcome IN ('failed','timeout','auth_rejected') AND finished_at >= clock_timestamp() - interval '24 hours') AS proxies_recent_probe_failures,
            (SELECT count(*)::bigint FROM jobs) AS jobs_pending,
            (SELECT count(*)::bigint FROM failed_jobs) AS jobs_failed,
            (SELECT count(*)::bigint FROM jobs WHERE reserved_at IS NOT NULL) AS worker_reserved_jobs,
            (SELECT GREATEST(0, floor(extract(epoch FROM (clock_timestamp() - min(created_at)))))::bigint FROM jobs WHERE reserved_at IS NULL) AS worker_oldest_pending_age_secs,
            (SELECT count(*)::bigint FROM workflow_runs WHERE status NOT IN ('completed','failed','cancelled')) AS workflows_active,
            (SELECT count(*)::bigint FROM workflow_runs WHERE status = 'failed') AS workflows_failed,
            (SELECT COALESCE(sum(total_bytes), 0)::bigint FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state <> 'cleaned') AS spool_reserved_bytes,
            (SELECT count(*)::bigint FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state <> 'cleaned') AS spool_active_reservations,
            (SELECT count(*)::bigint FROM mesh_devices WHERE revoked_at IS NULL AND last_seen_at IS NOT NULL AND last_seen_at >= clock_timestamp() - interval '120 seconds' AND connection_type <> 'offline') AS mesh_devices_online,
            (SELECT count(*)::bigint FROM mesh_transfers WHERE status IN ('pending', 'in_progress')) AS mesh_transfers_active"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Admin metrics unavailable."))?;

    Ok(AdminDashboardDbStats {
        users_total: row.try_get("users_total")?,
        users_verified: row.try_get("users_verified")?,
        users_administrators: row.try_get("users_administrators")?,
        users_suspended: row.try_get("users_suspended")?,
        sessions_total: row.try_get("sessions_total")?,
        sessions_authorized: row.try_get("sessions_authorized")?,
        sessions_pending: row.try_get("sessions_pending")?,
        sessions_invalidated: row.try_get("sessions_invalidated")?,
        sessions_circuit_open: row.try_get("sessions_circuit_open")?,
        sessions_circuit_half_open: row.try_get("sessions_circuit_half_open")?,
        sessions_cooling_down: row.try_get("sessions_cooling_down")?,
        upload_queued: row.try_get("upload_queued")?,
        upload_active: row.try_get("upload_active")?,
        upload_retry_waiting: row.try_get("upload_retry_waiting")?,
        upload_failed: row.try_get("upload_failed")?,
        upload_completed: row.try_get("upload_completed")?,
        download_queued: row.try_get("download_queued")?,
        download_ready: row.try_get("download_ready")?,
        download_failed: row.try_get("download_failed")?,
        storage_verified_objects: row.try_get("storage_verified_objects")?,
        storage_total_bytes: row.try_get("storage_total_bytes")?,
        storage_active_files: row.try_get("storage_active_files")?,
        proxies_total: row.try_get("proxies_total")?,
        proxies_enabled: row.try_get("proxies_enabled")?,
        proxies_recent_probe_failures: row.try_get("proxies_recent_probe_failures")?,
        jobs_pending: row.try_get("jobs_pending")?,
        jobs_failed: row.try_get("jobs_failed")?,
        worker_reserved_jobs: row.try_get("worker_reserved_jobs")?,
        worker_oldest_pending_age_secs: row.try_get("worker_oldest_pending_age_secs")?,
        workflows_active: row.try_get("workflows_active")?,
        workflows_failed: row.try_get("workflows_failed")?,
        spool_reserved_bytes: row.try_get("spool_reserved_bytes")?,
        spool_active_reservations: row.try_get("spool_active_reservations")?,
        mesh_devices_online: row.try_get("mesh_devices_online")?,
        mesh_transfers_active: row.try_get("mesh_transfers_active")?,
    })
}

pub(in crate::domains::identity) async fn admin_dashboard_overview(actor: &User) -> laravel::Result<AdminOverview> {
    if !is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }

    let db_start = Instant::now();
    let database_ok = db::query!("SELECT 1").select_one().await?.is_some();
    let database_latency_ms = u64::try_from(db_start.elapsed().as_millis()).unwrap_or(u64::MAX);

    let fp = admin_dashboard_fingerprint().await?;
    let epoch = crate::observability::cache::admin_dashboard_epoch();
    let cache_key = crate::observability::cache::admin_dashboard_stats_key(epoch, &fp);
    let stats = crate::observability::cache::get_or_load(
        &cache_key,
        crate::observability::cache::admin_dashboard_ttl(),
        load_admin_dashboard_db_stats,
    )
    .await?;

    let spool_cfg = laravel::config().section::<crate::config::SpoolStorage>().clone();
    let spool_path = spool_cfg.path.clone();
    let budgets_cfg = laravel::config()
        .get::<crate::config::ResourceBudgets>()
        .cloned()
        .unwrap_or_default();
    let (
        (redis_configured, redis_ok, redis_latency_ms),
        (reverb_configured, reverb_ok, reverb_latency_ms),
        (spool_disk_total_bytes, spool_disk_free_bytes),
        (host_load_1m, host_mem_total_bytes, host_mem_available_bytes),
        recent_security_events,
    ) = tokio::join!(
        probe_redis_health(),
        crate::observability::reverb::probe_reverb_health(),
        probe_spool_disk(&spool_path),
        probe_host_telemetry(),
        list_audit_logs(actor, 20)
    );
    let recent_security_events = recent_security_events?;
    let cache_stats = crate::observability::cache::snapshot();
    let transfer_stats = crate::observability::metrics::snapshot();
    let proc_resources = crate::observability::metrics::probe_process_resources();
    let (opentelemetry_compiled, opentelemetry_configured) = crate::observability::metrics::opentelemetry_status();
    let db_deadlock_retries_total = crate::observability::db_retry::deadlock_retries_total();
    let error_counts_by_class = crate::observability::correlation::error_class_snapshot();
    let resource_budgets = crate::observability::budgets::evaluate_budgets(
        &budgets_cfg,
        crate::observability::budgets::ResourceBudgetObserved {
            active_transfers: u64::try_from(stats.upload_active + stats.upload_queued).unwrap_or(0),
            active_telegram_sessions: u64::try_from(stats.sessions_authorized).unwrap_or(0),
            in_flight_parts: crate::observability::budgets::current_in_flight_parts(),
            open_fds: proc_resources.open_fds,
            db_connections_in_use: None,
            pending_jobs: u64::try_from(stats.jobs_pending).unwrap_or(0),
            process_memory_bytes: proc_resources.rss_bytes,
            spool_bytes: u64::try_from(stats.spool_reserved_bytes).unwrap_or(0),
            spool_limit_bytes: spool_cfg.global_limit_bytes,
            cache_entries: cache_stats.estimated_entries,
        },
    );

    Ok(AdminOverview {
        database_ok,
        database_latency_ms,
        users_total: stats.users_total,
        users_verified: stats.users_verified,
        users_administrators: stats.users_administrators,
        users_suspended: stats.users_suspended,
        sessions_total: stats.sessions_total,
        sessions_authorized: stats.sessions_authorized,
        sessions_pending: stats.sessions_pending,
        sessions_invalidated: stats.sessions_invalidated,
        sessions_circuit_open: stats.sessions_circuit_open,
        sessions_circuit_half_open: stats.sessions_circuit_half_open,
        sessions_cooling_down: stats.sessions_cooling_down,
        upload_queued: stats.upload_queued,
        upload_active: stats.upload_active,
        upload_retry_waiting: stats.upload_retry_waiting,
        upload_failed: stats.upload_failed,
        upload_completed: stats.upload_completed,
        download_queued: stats.download_queued,
        download_ready: stats.download_ready,
        download_failed: stats.download_failed,
        storage_verified_objects: stats.storage_verified_objects,
        storage_total_bytes: stats.storage_total_bytes,
        storage_active_files: stats.storage_active_files,
        proxies_total: stats.proxies_total,
        proxies_enabled: stats.proxies_enabled,
        proxies_recent_probe_failures: stats.proxies_recent_probe_failures,
        jobs_pending: stats.jobs_pending,
        jobs_failed: stats.jobs_failed,
        worker_reserved_jobs: stats.worker_reserved_jobs,
        worker_oldest_pending_age_secs: stats.worker_oldest_pending_age_secs,
        workflows_active: stats.workflows_active,
        workflows_failed: stats.workflows_failed,
        redis_configured,
        redis_ok,
        redis_latency_ms,
        reverb_configured,
        reverb_ok,
        reverb_latency_ms,
        spool_path,
        spool_reserved_bytes: stats.spool_reserved_bytes,
        spool_active_reservations: stats.spool_active_reservations,
        spool_disk_total_bytes,
        spool_disk_free_bytes,
        mesh_devices_online: stats.mesh_devices_online,
        mesh_transfers_active: stats.mesh_transfers_active,
        host_load_1m,
        host_mem_total_bytes,
        host_mem_available_bytes,
        cache_hits: cache_stats.hits,
        cache_misses: cache_stats.misses,
        cache_errors: cache_stats.errors,
        cache_invalidations: cache_stats.invalidations,
        cache_oversized_skips: cache_stats.oversized_skips,
        cache_hit_rate_percent: cache_stats.hit_rate_percent,
        db_deadlock_retries_total,
        process_rss_bytes: proc_resources.rss_bytes,
        process_open_fds: proc_resources.open_fds,
        transfer_upload_bytes_total: transfer_stats.upload_bytes_total,
        transfer_upload_part_rpcs_total: transfer_stats.upload_part_rpcs_total,
        transfer_upload_part_failures_total: transfer_stats.upload_part_failures_total,
        transfer_upload_part_avg_latency_ms: transfer_stats.upload_part_avg_latency_ms,
        transfer_download_bytes_total: transfer_stats.download_bytes_total,
        transfer_download_chunks_total: transfer_stats.download_chunks_total,
        transfer_download_chunk_avg_latency_ms: transfer_stats.download_chunk_avg_latency_ms,
        transfer_retries_scheduled_total: transfer_stats.retries_scheduled_total,
        telegram_flood_waits_total: transfer_stats.flood_waits_total,
        telegram_flood_wait_seconds_total: transfer_stats.flood_wait_seconds_total,
        opentelemetry_compiled,
        opentelemetry_configured,
        error_counts_by_class,
        resource_budgets,
        recent_security_events,
    })
}

pub(in crate::domains::identity) async fn admin_prometheus_metrics(actor: &User) -> laravel::Result<String> {
    use std::fmt::Write;

    let o = admin_dashboard_overview(actor).await?;
    let mut out = String::with_capacity(2048);

    let bool_num = |v: bool| if v { 1_u8 } else { 0_u8 };
    let _ = writeln!(
        out,
        "# HELP roxifile_db_up Database readiness check status (1 = up, 0 = down)."
    );
    let _ = writeln!(out, "# TYPE roxifile_db_up gauge");
    let _ = writeln!(out, "roxifile_db_up {}", bool_num(o.database_ok));
    let _ = writeln!(
        out,
        "# HELP roxifile_db_latency_ms Database probe latency in milliseconds."
    );
    let _ = writeln!(out, "# TYPE roxifile_db_latency_ms gauge");
    let _ = writeln!(out, "roxifile_db_latency_ms {}", o.database_latency_ms);
    let _ = writeln!(
        out,
        "# HELP roxifile_redis_configured Whether REDIS_URL is configured (1/0)."
    );
    let _ = writeln!(out, "# TYPE roxifile_redis_configured gauge");
    let _ = writeln!(out, "roxifile_redis_configured {}", bool_num(o.redis_configured));
    let _ = writeln!(out, "# HELP roxifile_redis_up Redis PING status (1 = up, 0 = down).");
    let _ = writeln!(out, "# TYPE roxifile_redis_up gauge");
    let _ = writeln!(out, "roxifile_redis_up {}", bool_num(o.redis_ok));
    if let Some(ms) = o.redis_latency_ms {
        let _ = writeln!(
            out,
            "# HELP roxifile_redis_latency_ms Redis PING latency in milliseconds."
        );
        let _ = writeln!(out, "# TYPE roxifile_redis_latency_ms gauge");
        let _ = writeln!(out, "roxifile_redis_latency_ms {ms}");
    }
    let _ = writeln!(
        out,
        "# HELP roxifile_reverb_configured Whether Reverb broadcasting is configured (1/0)."
    );
    let _ = writeln!(out, "# TYPE roxifile_reverb_configured gauge");
    let _ = writeln!(out, "roxifile_reverb_configured {}", bool_num(o.reverb_configured));
    let _ = writeln!(
        out,
        "# HELP roxifile_reverb_up Reverb TCP connectivity status (1 = up, 0 = down)."
    );
    let _ = writeln!(out, "# TYPE roxifile_reverb_up gauge");
    let _ = writeln!(out, "roxifile_reverb_up {}", bool_num(o.reverb_ok));
    if let Some(ms) = o.reverb_latency_ms {
        let _ = writeln!(
            out,
            "# HELP roxifile_reverb_latency_ms Reverb TCP handshake latency in milliseconds."
        );
        let _ = writeln!(out, "# TYPE roxifile_reverb_latency_ms gauge");
        let _ = writeln!(out, "roxifile_reverb_latency_ms {ms}");
    }

    let _ = writeln!(out, "# HELP roxifile_users_total Total user accounts.");
    let _ = writeln!(out, "# TYPE roxifile_users_total gauge");
    let _ = writeln!(out, "roxifile_users_total {}", o.users_total);
    let _ = writeln!(
        out,
        "# HELP roxifile_telegram_sessions_authorized Authorized Telegram storage sessions."
    );
    let _ = writeln!(out, "# TYPE roxifile_telegram_sessions_authorized gauge");
    let _ = writeln!(out, "roxifile_telegram_sessions_authorized {}", o.sessions_authorized);
    let _ = writeln!(
        out,
        "# HELP roxifile_telegram_sessions_circuit_open Telegram sessions with open circuit breaker."
    );
    let _ = writeln!(out, "# TYPE roxifile_telegram_sessions_circuit_open gauge");
    let _ = writeln!(
        out,
        "roxifile_telegram_sessions_circuit_open {}",
        o.sessions_circuit_open
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_telegram_sessions_cooling_down Telegram sessions currently cooling down."
    );
    let _ = writeln!(out, "# TYPE roxifile_telegram_sessions_cooling_down gauge");
    let _ = writeln!(
        out,
        "roxifile_telegram_sessions_cooling_down {}",
        o.sessions_cooling_down
    );

    let _ = writeln!(out, "# HELP roxifile_upload_transfers_active Active durable uploads.");
    let _ = writeln!(out, "# TYPE roxifile_upload_transfers_active gauge");
    let _ = writeln!(out, "roxifile_upload_transfers_active {}", o.upload_active);
    let _ = writeln!(
        out,
        "# HELP roxifile_upload_transfers_retry_waiting Uploads waiting for retry."
    );
    let _ = writeln!(out, "# TYPE roxifile_upload_transfers_retry_waiting gauge");
    let _ = writeln!(
        out,
        "roxifile_upload_transfers_retry_waiting {}",
        o.upload_retry_waiting
    );
    let _ = writeln!(out, "# HELP roxifile_upload_transfers_failed Failed uploads.");
    let _ = writeln!(out, "# TYPE roxifile_upload_transfers_failed gauge");
    let _ = writeln!(out, "roxifile_upload_transfers_failed {}", o.upload_failed);
    let _ = writeln!(out, "# HELP roxifile_download_cache_ready Ready cached objects.");
    let _ = writeln!(out, "# TYPE roxifile_download_cache_ready gauge");
    let _ = writeln!(out, "roxifile_download_cache_ready {}", o.download_ready);

    let _ = writeln!(out, "# HELP roxifile_jobs_pending Pending queue jobs.");
    let _ = writeln!(out, "# TYPE roxifile_jobs_pending gauge");
    let _ = writeln!(out, "roxifile_jobs_pending {}", o.jobs_pending);
    let _ = writeln!(out, "# HELP roxifile_jobs_failed Failed queue jobs.");
    let _ = writeln!(out, "# TYPE roxifile_jobs_failed gauge");
    let _ = writeln!(out, "roxifile_jobs_failed {}", o.jobs_failed);
    let _ = writeln!(out, "# HELP roxifile_workflows_active Active durable workflows.");
    let _ = writeln!(out, "# TYPE roxifile_workflows_active gauge");
    let _ = writeln!(out, "roxifile_workflows_active {}", o.workflows_active);
    let _ = writeln!(out, "# HELP roxifile_workflows_failed Failed durable workflows.");
    let _ = writeln!(out, "# TYPE roxifile_workflows_failed gauge");
    let _ = writeln!(out, "roxifile_workflows_failed {}", o.workflows_failed);

    let _ = writeln!(out, "# HELP roxifile_cache_hits_total Metadata cache read hits.");
    let _ = writeln!(out, "# TYPE roxifile_cache_hits_total counter");
    let _ = writeln!(out, "roxifile_cache_hits_total {}", o.cache_hits);
    let _ = writeln!(out, "# HELP roxifile_cache_misses_total Metadata cache read misses.");
    let _ = writeln!(out, "# TYPE roxifile_cache_misses_total counter");
    let _ = writeln!(out, "roxifile_cache_misses_total {}", o.cache_misses);
    let _ = writeln!(out, "# HELP roxifile_cache_errors_total Fail-open cache errors.");
    let _ = writeln!(out, "# TYPE roxifile_cache_errors_total counter");
    let _ = writeln!(out, "roxifile_cache_errors_total {}", o.cache_errors);
    let _ = writeln!(
        out,
        "# HELP roxifile_cache_invalidations_total Cache key invalidations."
    );
    let _ = writeln!(out, "# TYPE roxifile_cache_invalidations_total counter");
    let _ = writeln!(out, "roxifile_cache_invalidations_total {}", o.cache_invalidations);
    let _ = writeln!(
        out,
        "# HELP roxifile_cache_oversized_skips_total Cache writes skipped because payload exceeded max value budget."
    );
    let _ = writeln!(out, "# TYPE roxifile_cache_oversized_skips_total counter");
    let _ = writeln!(out, "roxifile_cache_oversized_skips_total {}", o.cache_oversized_skips);
    let _ = writeln!(
        out,
        "# HELP roxifile_db_deadlock_retries_total Bounded retries executed for retryable PostgreSQL deadlock/serialization conflicts."
    );
    let _ = writeln!(out, "# TYPE roxifile_db_deadlock_retries_total counter");
    let _ = writeln!(
        out,
        "roxifile_db_deadlock_retries_total {}",
        o.db_deadlock_retries_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_budget_limit Configured upper budget per resource."
    );
    let _ = writeln!(out, "# TYPE roxifile_budget_limit gauge");
    let _ = writeln!(
        out,
        "# HELP roxifile_budget_exceeded Whether a resource budget is currently exceeded (1/0)."
    );
    let _ = writeln!(out, "# TYPE roxifile_budget_exceeded gauge");
    for check in &o.resource_budgets.checks {
        let _ = writeln!(
            out,
            "roxifile_budget_limit{{resource=\"{}\"}} {}",
            check.resource, check.limit
        );
        let _ = writeln!(
            out,
            "roxifile_budget_exceeded{{resource=\"{}\"}} {}",
            check.resource,
            bool_num(check.exceeded)
        );
    }

    let _ = writeln!(
        out,
        "# HELP roxifile_transfer_upload_bytes_total Confirmed uploaded part bytes."
    );
    let _ = writeln!(out, "# TYPE roxifile_transfer_upload_bytes_total counter");
    let _ = writeln!(
        out,
        "roxifile_transfer_upload_bytes_total {}",
        o.transfer_upload_bytes_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_transfer_upload_part_rpcs_total Upload part RPC calls attempted."
    );
    let _ = writeln!(out, "# TYPE roxifile_transfer_upload_part_rpcs_total counter");
    let _ = writeln!(
        out,
        "roxifile_transfer_upload_part_rpcs_total {}",
        o.transfer_upload_part_rpcs_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_transfer_upload_part_failures_total Failed upload part RPC calls."
    );
    let _ = writeln!(out, "# TYPE roxifile_transfer_upload_part_failures_total counter");
    let _ = writeln!(
        out,
        "roxifile_transfer_upload_part_failures_total {}",
        o.transfer_upload_part_failures_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_transfer_download_bytes_total Downloaded provider chunk bytes."
    );
    let _ = writeln!(out, "# TYPE roxifile_transfer_download_bytes_total counter");
    let _ = writeln!(
        out,
        "roxifile_transfer_download_bytes_total {}",
        o.transfer_download_bytes_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_transfer_download_chunks_total Download chunk RPC calls attempted."
    );
    let _ = writeln!(out, "# TYPE roxifile_transfer_download_chunks_total counter");
    let _ = writeln!(
        out,
        "roxifile_transfer_download_chunks_total {}",
        o.transfer_download_chunks_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_transfer_retries_scheduled_total Durable upload retries scheduled."
    );
    let _ = writeln!(out, "# TYPE roxifile_transfer_retries_scheduled_total counter");
    let _ = writeln!(
        out,
        "roxifile_transfer_retries_scheduled_total {}",
        o.transfer_retries_scheduled_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_telegram_flood_waits_total Recorded Telegram FLOOD_WAIT events."
    );
    let _ = writeln!(out, "# TYPE roxifile_telegram_flood_waits_total counter");
    let _ = writeln!(
        out,
        "roxifile_telegram_flood_waits_total {}",
        o.telegram_flood_waits_total
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_telegram_flood_wait_seconds_total Cumulative FLOOD_WAIT wait seconds."
    );
    let _ = writeln!(out, "# TYPE roxifile_telegram_flood_wait_seconds_total counter");
    let _ = writeln!(
        out,
        "roxifile_telegram_flood_wait_seconds_total {}",
        o.telegram_flood_wait_seconds_total
    );

    if let Some(rss) = o.process_rss_bytes {
        let _ = writeln!(out, "# HELP roxifile_process_rss_bytes Resident set size bytes.");
        let _ = writeln!(out, "# TYPE roxifile_process_rss_bytes gauge");
        let _ = writeln!(out, "roxifile_process_rss_bytes {rss}");
    }
    if let Some(fds) = o.process_open_fds {
        let _ = writeln!(
            out,
            "# HELP roxifile_process_open_fds Open file descriptors in current process."
        );
        let _ = writeln!(out, "# TYPE roxifile_process_open_fds gauge");
        let _ = writeln!(out, "roxifile_process_open_fds {fds}");
    }
    let _ = writeln!(
        out,
        "# HELP roxifile_opentelemetry_compiled OpenTelemetry feature compiled into binary (1/0)."
    );
    let _ = writeln!(out, "# TYPE roxifile_opentelemetry_compiled gauge");
    let _ = writeln!(
        out,
        "roxifile_opentelemetry_compiled {}",
        bool_num(o.opentelemetry_compiled)
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_opentelemetry_configured OpenTelemetry OTLP exporter enabled in environment (1/0)."
    );
    let _ = writeln!(out, "# TYPE roxifile_opentelemetry_configured gauge");
    let _ = writeln!(
        out,
        "roxifile_opentelemetry_configured {}",
        bool_num(o.opentelemetry_configured)
    );
    let _ = writeln!(
        out,
        "# HELP roxifile_errors_total Classified HTTP, transfer, workflow, and runtime error count."
    );
    let _ = writeln!(out, "# TYPE roxifile_errors_total counter");
    for class in crate::observability::correlation::ErrorClass::ALL {
        let _ = writeln!(
            out,
            "roxifile_errors_total{{class=\"{}\"}} {}",
            class.as_str(),
            o.error_counts_by_class.count(class)
        );
    }

    Ok(out)
}

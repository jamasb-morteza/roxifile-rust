use super::super::{
    dto::proxies::{
        CreateProxyDto, ProbeSampleSummary, ProxyAvailabilitySummary, ProxyDetailResponse, ProxyProbeRunSummary,
        ProxySummary, RunProbeResponse, UpdateProxyDto,
    },
    proxy::ProxyRoute,
    proxy_probe::{self, Sample},
    proxy_registry,
};
use crate::domains::identity;
use crate::models::User;
use laravel::db;

fn sample_to_summary(s: &Sample) -> ProbeSampleSummary {
    ProbeSampleSummary {
        layer: s.layer.to_owned(),
        outcome: s.outcome.to_owned(),
        destination: s.destination().to_owned(),
        duration_ms: s.duration_ms,
        finished_ms: s.finished_ms,
        http_status: s.http_status,
        answer_count: s.answer_count,
        out_segments: s.out_segments,
        retransmitted_segments: s.retransmitted_segments,
    }
}

async fn ensure_owned_proxy(owner: i64, proxy_id: i64) -> laravel::Result<()> {
    if proxy_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid proxy identifier."));
    }
    let exists =
        db::query!("SELECT EXISTS(SELECT 1 FROM telegram_proxies WHERE id = {proxy_id} AND user_id = {owner})")
            .scalar::<bool>()
            .await?;
    if exists != Some(true) {
        return Err(laravel::abort(404));
    }
    Ok(())
}

async fn load_proxy_summary(owner: i64, proxy_id: i64) -> laravel::Result<ProxySummary> {
    let row = db::query!(
        "SELECT p.id, p.name, p.enabled, p.scheduled, p.revision, p.encrypted_route,
            (SELECT h.outcome FROM telegram_proxy_probes h
             WHERE h.proxy_id = p.id AND h.revision = p.revision AND h.layer = 'dc2'
             ORDER BY h.id DESC LIMIT 1) AS latest,
            (SELECT h.outcome FROM telegram_proxy_probes h
             WHERE h.proxy_id = p.id AND h.revision = p.revision AND h.layer = 'mtproto'
             ORDER BY h.id DESC LIMIT 1) AS mtproto,
            (SELECT count(*)::bigint FROM telegram_sessions s
             WHERE s.proxy_id = p.id AND s.user_id = p.user_id AND s.state <> 'invalidated') AS assigned_session_count
         FROM telegram_proxies p
         WHERE p.id = {proxy_id} AND p.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    map_proxy_summary(owner, &row).await
}

async fn map_proxy_summary(owner: i64, row: &laravel::db::Row) -> laravel::Result<ProxySummary> {
    let id: i64 = row.try_get("id")?;
    let revision: i64 = row.try_get("revision")?;
    let encrypted: String = row.try_get("encrypted_route")?;
    let (scheme, host, port, has_auth) = match proxy_registry::decode_row(owner, id, revision, encrypted) {
        Ok(snapshot) => {
            let (scheme, host, port, has_auth) = snapshot.route.redacted_endpoint();
            let scheme_str = match scheme {
                crate::domains::networking::proxy::ProxyScheme::Socks5 => "socks5",
                crate::domains::networking::proxy::ProxyScheme::HttpConnect => "http",
            };
            (scheme_str.to_owned(), host, port, has_auth)
        }
        Err(_) => ("unknown".to_owned(), "redacted".to_owned(), 0, false),
    };
    let availability_pct = proxy_probe::availability(owner, id)
        .await
        .ok()
        .and_then(|avail| avail.percent());

    Ok(ProxySummary {
        id: id.to_string(),
        name: row.try_get("name")?,
        scheme,
        host,
        port,
        has_auth,
        enabled: row.try_get("enabled")?,
        scheduled: row.try_get("scheduled")?,
        revision,
        latest: row.try_get("latest")?,
        mtproto: row.try_get("mtproto")?,
        availability_pct,
        assigned_session_count: row.try_get("assigned_session_count")?,
    })
}

pub async fn list_proxies(user: &User) -> laravel::Result<Vec<ProxySummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT p.id, p.name, p.enabled, p.scheduled, p.revision, p.encrypted_route,
            (SELECT h.outcome FROM telegram_proxy_probes h
             WHERE h.proxy_id = p.id AND h.revision = p.revision AND h.layer = 'dc2'
             ORDER BY h.id DESC LIMIT 1) AS latest,
            (SELECT h.outcome FROM telegram_proxy_probes h
             WHERE h.proxy_id = p.id AND h.revision = p.revision AND h.layer = 'mtproto'
             ORDER BY h.id DESC LIMIT 1) AS mtproto,
            (SELECT count(*)::bigint FROM telegram_sessions s
             WHERE s.proxy_id = p.id AND s.user_id = p.user_id AND s.state <> 'invalidated') AS assigned_session_count
         FROM telegram_proxies p
         WHERE p.user_id = {owner}
         ORDER BY p.id DESC
         LIMIT 100"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(map_proxy_summary(owner, row).await?);
    }
    Ok(out)
}

pub async fn create_proxy(user: &User, dto: CreateProxyDto) -> laravel::Result<ProxySummary> {
    let owner = identity::owner(user)?;
    let name = dto.name.trim();
    let route = ProxyRoute::parse(dto.url.trim())
        .map_err(|_| laravel::abort_with(422, "Invalid proxy URL (use socks5:// or http:// with valid port)."))?;
    let id = proxy_registry::create(owner, name, &route).await.map_err(|_| {
        laravel::abort_with(
            422,
            "Invalid proxy name (letters, digits, spaces, _ or - up to 64 chars).",
        )
    })?;
    load_proxy_summary(owner, id).await
}

pub async fn update_proxy(user: &User, proxy_id: i64, dto: UpdateProxyDto) -> laravel::Result<ProxySummary> {
    let owner = identity::owner(user)?;
    ensure_owned_proxy(owner, proxy_id).await?;
    let current = proxy_registry::route_any_state(owner, proxy_id).await?;
    let current_name = db::query!("SELECT name FROM telegram_proxies WHERE id = {proxy_id} AND user_id = {owner}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let next_name = dto
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&current_name);
    let next_route = match dto.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => ProxyRoute::parse(raw)
            .map_err(|_| laravel::abort_with(422, "Invalid proxy URL (use socks5:// or http:// with valid port)."))?,
        None => current.route,
    };
    proxy_registry::update(owner, proxy_id, next_name, &next_route)
        .await
        .map_err(|_| laravel::abort_with(422, "Invalid proxy name or revision update refused."))?;
    load_proxy_summary(owner, proxy_id).await
}

pub async fn configure_proxy(
    user: &User,
    proxy_id: i64,
    enabled: bool,
    scheduled: bool,
) -> laravel::Result<ProxySummary> {
    let owner = identity::owner(user)?;
    ensure_owned_proxy(owner, proxy_id).await?;
    proxy_registry::configure(owner, proxy_id, enabled, scheduled).await?;
    load_proxy_summary(owner, proxy_id).await
}

pub async fn delete_proxy(user: &User, proxy_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    ensure_owned_proxy(owner, proxy_id).await?;
    proxy_registry::delete(owner, proxy_id).await.map_err(|_| {
        laravel::abort_with(
            409,
            "Unassign this proxy from all Telegram connections and wait for running probes before deleting.",
        )
    })
}

pub async fn assign_proxy_to_session(
    user: &User,
    session_id: i64,
    proxy_id: Option<i64>,
) -> laravel::Result<Option<String>> {
    let owner = identity::owner(user)?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram connection identifier."));
    }
    let session_exists = db::query!(
        "SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE id = {session_id} AND user_id = {owner} AND state <> 'invalidated')"
    )
    .scalar::<bool>()
    .await?;
    if session_exists != Some(true) {
        return Err(laravel::abort(404));
    }
    if let Some(pid) = proxy_id {
        ensure_owned_proxy(owner, pid).await?;
        let enabled = db::query!("SELECT enabled FROM telegram_proxies WHERE id = {pid} AND user_id = {owner}")
            .scalar::<bool>()
            .await?;
        if enabled != Some(true) {
            return Err(laravel::abort_with(
                409,
                "Enable the selected proxy before assigning it.",
            ));
        }
    }
    proxy_registry::assign(owner, session_id, proxy_id).await?;
    Ok(proxy_id.map(|id| id.to_string()))
}

pub async fn get_proxy_diagnostics(user: &User, proxy_id: i64) -> laravel::Result<ProxyDetailResponse> {
    let owner = identity::owner(user)?;
    ensure_owned_proxy(owner, proxy_id).await?;
    build_diagnostics_detail(owner, proxy_id).await
}

async fn build_diagnostics_detail(owner: i64, proxy_id: i64) -> laravel::Result<ProxyDetailResponse> {
    let proxy = load_proxy_summary(owner, proxy_id).await?;
    let avail = proxy_probe::availability(owner, proxy_id).await?;
    let percent = avail.percent();
    let availability = ProxyAvailabilitySummary {
        revision: avail.revision,
        enabled: avail.enabled,
        scheduled: avail.scheduled,
        next_due_ms: avail.next_due_ms,
        reachable: avail.reachable,
        unreachable: avail.unreachable,
        unknown: avail.unknown,
        running: avail.running,
        latest_ms: avail.latest_ms,
        percent,
    };
    let runs = proxy_probe::run_history(owner, proxy_id)
        .await?
        .into_iter()
        .map(|r| ProxyProbeRunSummary {
            token: r.token,
            revision: r.revision,
            source: r.source,
            mode: r.mode,
            state: r.state,
            result: r.result,
            failure_layer: r.failure_layer,
            failure_code: r.failure_code,
            started_ms: r.started_ms,
            finished_ms: r.finished_ms,
            duration_ms: r.duration_ms,
        })
        .collect();
    let samples = proxy_probe::history(owner, proxy_id)
        .await?
        .iter()
        .map(sample_to_summary)
        .collect();
    Ok(ProxyDetailResponse {
        proxy,
        availability,
        runs,
        samples,
    })
}

pub async fn run_manual_probe(user: &User, proxy_id: i64, extended: bool) -> laravel::Result<RunProbeResponse> {
    let owner = identity::owner(user)?;
    ensure_owned_proxy(owner, proxy_id).await?;
    let enabled = db::query!("SELECT enabled FROM telegram_proxies WHERE id = {proxy_id} AND user_id = {owner}")
        .scalar::<bool>()
        .await?;
    if enabled != Some(true) {
        return Err(laravel::abort_with(409, "Enable the proxy before running diagnostics."));
    }
    let samples = if extended {
        proxy_probe::run_extended(owner, proxy_id).await?
    } else {
        proxy_probe::run(owner, proxy_id).await?
    };
    let cooldown_or_busy = samples.is_empty();
    let mapped_samples = samples.iter().map(sample_to_summary).collect();
    let diagnostics = build_diagnostics_detail(owner, proxy_id).await?;
    Ok(RunProbeResponse {
        cooldown_or_busy,
        samples: mapped_samples,
        diagnostics,
    })
}

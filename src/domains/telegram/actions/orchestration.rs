//! Durable work discovery for the single-host transfer supervisor.
use super::provider;
use crate::domains::transfers::qos::DispatchOrder;
use laravel::db;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionCandidate {
    pub user_id: i64,
    pub session_id: i64,
    pub dc_id: i32,
}

/// Scan a bounded keyset page; only registered, unowned, explicitly routed
/// personal sessions with durable work are candidates. No secrets are read.
pub async fn candidates(after: i64) -> laravel::Result<Vec<SessionCandidate>> {
    candidates_with_owned(after, &[]).await
}

pub(crate) async fn candidates_with_owned(after: i64, shared: &[i64]) -> laravel::Result<Vec<SessionCandidate>> {
    let allow_direct = laravel::config()
        .section::<crate::config::TelegramSystemMessaging>()
        .allow_direct;
    let shared_json = serde_json::to_string(shared)?;
    let rows = db::query!("SELECT s.id,s.user_id,s.verified_home_dc
        FROM telegram_sessions s
        WHERE (
            EXISTS(SELECT 1 FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id)
            OR (
                {allow_direct}
                AND s.proxy_id IS NULL
                AND NOT EXISTS(SELECT 1 FROM telegram_session_proxy_fallbacks f WHERE f.session_id=s.id AND f.user_id=s.user_id)
            )
        )
        AND s.id>{after} AND s.state='authorized' AND s.kind IN ('personal','bot')
        AND (s.owner_token IS NULL OR s.id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({shared_json} AS jsonb))))
        AND s.verified_home_dc IS NOT NULL
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL AND (s.flood_until IS NULL OR s.flood_until<=clock_timestamp())
        AND (
            (s.circuit_state='closed' AND (s.cooldown_until IS NULL OR s.cooldown_until<=clock_timestamp()))
            OR (s.circuit_state='open' AND s.cooldown_until<=clock_timestamp())
            OR (s.circuit_state='half_open' AND s.circuit_probe_expires_at<=clock_timestamp())
        )
        AND EXISTS(SELECT 1 FROM telegram_transfer_routes b
            JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
            LEFT JOIN download_cache c ON c.object_id=t.id AND c.user_id=t.user_id
            WHERE b.session_id=s.id AND b.service_owner_id=s.user_id AND b.available AND b.account_id=s.telegram_account_id
            AND b.dc_id=s.verified_home_dc
            AND b.destination IN ('saved_messages','channel','group','private_chat','bot_chat','direct_user')
            AND (s.kind='personal' OR b.destination IN ('channel','group'))
            AND ((t.protected_header IS NULL AND t.lease_owner IS NULL AND (t.state IN ('queued','transferring','ready_to_publish')
                    OR (t.state='retry_waiting' AND t.retry_at<=clock_timestamp())))
                OR (t.lease_owner IS NOT NULL AND t.lease_expires_at<=clock_timestamp()
                    AND t.state IN ('transferring','ready_to_publish','publishing','verifying','needs_review'))
                OR (NOT c.removal_requested AND (c.state='queued' OR (c.state='retry_waiting' AND c.retry_at<=clock_timestamp())))))
        ORDER BY s.id LIMIT 32").select().await?;
    rows.into_iter()
        .map(|row| {
            Ok(SessionCandidate {
                user_id: row.try_get("user_id")?,
                session_id: row.try_get("id")?,
                dc_id: row.try_get("verified_home_dc")?,
            })
        })
        .collect()
}

/// Reuse the exact dispatch predicates, including flood waits, backpressure
/// and uncertain-publication gates, before opening an MTProto connection.
pub async fn is_ready(candidate: SessionCandidate, download: bool) -> laravel::Result<bool> {
    is_ready_with_owner(candidate, download, false).await
}

pub(crate) async fn is_ready_with_owner(
    candidate: SessionCandidate,
    download: bool,
    shared: bool,
) -> laravel::Result<bool> {
    let SessionCandidate {
        user_id,
        session_id,
        dc_id,
    } = candidate;
    // Discovery is only a snapshot. Recheck ownership, route and all
    // session-wide gates before spending a connection slot.
    let allow_direct = laravel::config()
        .section::<crate::config::TelegramSystemMessaging>()
        .allow_direct;
    if db::query!(
        "SELECT EXISTS(SELECT 1 FROM telegram_sessions s
        WHERE (
            EXISTS(SELECT 1 FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id)
            OR (
                {allow_direct}
                AND s.proxy_id IS NULL
                AND NOT EXISTS(SELECT 1 FROM telegram_session_proxy_fallbacks f WHERE f.session_id=s.id AND f.user_id=s.user_id)
            )
        )
        AND s.id={session_id} AND s.user_id={user_id} AND s.verified_home_dc={dc_id}
        AND s.state='authorized' AND s.kind IN ('personal','bot')
        AND (s.kind='personal' OR (s.destination_kind IN ('channel','group') AND s.destination_chat_id IS NOT NULL))
        AND (s.owner_token IS NULL OR {shared})
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
        AND s.dc_migration_required_at IS NULL AND (s.flood_until IS NULL OR s.flood_until<=clock_timestamp())
        AND (
            (s.circuit_state='closed' AND (s.cooldown_until IS NULL OR s.cooldown_until<=clock_timestamp()))
            OR (s.circuit_state='open' AND s.cooldown_until<=clock_timestamp())
            OR (s.circuit_state='half_open' AND s.circuit_probe_expires_at<=clock_timestamp())
        ))"
    )
    .scalar::<bool>()
    .await?
        != Some(true)
    {
        return Ok(false);
    }
    if provider::next_scheduled(
        user_id,
        session_id,
        dc_id,
        &DispatchOrder::default(),
        download,
        true,
        true,
    )
    .await?
    .is_some()
    {
        return Ok(true);
    }
    // A verified runtime must also classify expired transfer leases even
    // when the normal dispatch gate intentionally rejects them.
    Ok(db::query!(
        "SELECT EXISTS(SELECT 1 FROM upload_transfers t
        JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id
        WHERE b.service_owner_id={user_id} AND b.available AND b.session_id={session_id} AND b.dc_id={dc_id}
        AND s.state='authorized' AND s.kind IN ('personal','bot')
        AND b.destination IN ('saved_messages','channel','group','private_chat','bot_chat','direct_user')
        AND (s.kind='personal' OR b.destination IN ('channel','group'))
        AND s.verified_home_dc=b.dc_id
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL AND (s.flood_until IS NULL OR s.flood_until<=clock_timestamp())
        AND (
            (s.circuit_state='closed' AND (s.cooldown_until IS NULL OR s.cooldown_until<=clock_timestamp()))
            OR (s.circuit_state='open' AND s.cooldown_until<=clock_timestamp())
            OR (s.circuit_state='half_open' AND s.circuit_probe_expires_at<=clock_timestamp())
        )
        AND t.state IN ('transferring','ready_to_publish','publishing','verifying','needs_review')
        AND t.lease_owner IS NOT NULL AND t.lease_expires_at<=clock_timestamp()
        AND t.spool_state='retained' AND t.spool_key IS NOT NULL)"
    )
    .scalar::<bool>()
    .await?
        == Some(true))
}

//! Native PostgreSQL-backed per-session circuit breaker and durable cooldown
//! (ROXI-04C.09 / ROXI-05F.22). Laravel Fuse is a PHP package and cannot honor
//! PostgreSQL session fences or Telegram FloodWait precedence.
use super::{provider::ProviderError, publication::RemoteReadError, rpc};
use crate::domains::telegram::registry::SessionError;
use laravel::db;
use serde_json::json;

pub const FAILURE_THRESHOLD: i32 = 3;
pub const SINGLE_FAILURE_COOLDOWN_SECONDS: i64 = 30;
pub const OPEN_COOLDOWN_BASE_SECONDS: i64 = 60;
pub const OPEN_COOLDOWN_MAX_SECONDS: i64 = 900;
pub const HALF_OPEN_PROBE_TTL_SECONDS: i64 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

impl CircuitState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
            Self::HalfOpen => "half_open",
        }
    }

    pub fn parse(value: &str) -> laravel::Result<Self> {
        match value {
            "closed" => Ok(Self::Closed),
            "open" => Ok(Self::Open),
            "half_open" => Ok(Self::HalfOpen),
            _ => Err(SessionError::Corrupt.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CircuitFailureReason {
    ProxyUnavailable,
    ReconnectBudget,
    TransportError,
    RemoteUnavailable,
}

impl CircuitFailureReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProxyUnavailable => "proxy_unavailable",
            Self::ReconnectBudget => "reconnect_budget",
            Self::TransportError => "transport_error",
            Self::RemoteUnavailable => "remote_unavailable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CircuitStatus {
    pub state: CircuitState,
    pub failure_count: i32,
    pub cooldown_remaining_ms: i64,
    pub flood_remaining_ms: i64,
    pub cooldown_reason: Option<String>,
    pub transitions_total: i64,
    pub probe_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CircuitAdmission {
    Allowed { probe_token: Option<String> },
    Deferred { state: CircuitState, remaining_ms: i64 },
}

/// Only classify recoverable transport/route failures for the circuit breaker.
/// Provider FloodWait, invalid-session, auth-required and DC-migration gates
/// retain strict precedence in their own durable state columns.
pub fn classify_failure(error: &laravel::Error) -> Option<CircuitFailureReason> {
    if error.downcast_ref::<RemoteReadError>().is_some()
        || error.downcast_ref::<rpc::InvalidSession>().is_some()
        || error.downcast_ref::<rpc::AuthenticationRequired>().is_some()
        || error.downcast_ref::<rpc::DcMigrationRequired>().is_some()
    {
        return None;
    }
    match error.downcast_ref::<SessionError>() {
        Some(SessionError::ProxyBeforeDispatch) => Some(CircuitFailureReason::ProxyUnavailable),
        Some(SessionError::ReconnectBudget) => Some(CircuitFailureReason::ReconnectBudget),
        Some(SessionError::Remote) => Some(CircuitFailureReason::RemoteUnavailable),
        _ => Some(CircuitFailureReason::TransportError),
    }
}

pub fn open_cooldown_seconds(failure_count: i32) -> i64 {
    let exp = u32::try_from((failure_count - FAILURE_THRESHOLD).max(0))
        .unwrap_or(0)
        .min(4);
    (OPEN_COOLDOWN_BASE_SECONDS * (1_i64 << exp)).min(OPEN_COOLDOWN_MAX_SECONDS)
}

fn map_status_row(row: &laravel::db::Row) -> laravel::Result<CircuitStatus> {
    Ok(CircuitStatus {
        state: CircuitState::parse(&row.try_get::<String>("circuit_state")?)?,
        failure_count: row.try_get("circuit_failure_count")?,
        cooldown_remaining_ms: row.try_get("cooldown_remaining_ms")?,
        flood_remaining_ms: row.try_get("flood_remaining_ms")?,
        cooldown_reason: row.try_get("cooldown_reason")?,
        transitions_total: row.try_get("circuit_transitions_total")?,
        probe_active: row.try_get("probe_active")?,
    })
}

async fn query_status(user_id: i64, session_id: i64) -> laravel::Result<(CircuitStatus, bool)> {
    let row = db::query!(
        "SELECT circuit_state,
                circuit_failure_count,
                CASE WHEN cooldown_until IS NOT NULL AND cooldown_until > clock_timestamp()
                     THEN GREATEST(1, CEIL(EXTRACT(EPOCH FROM (cooldown_until - clock_timestamp())) * 1000))::bigint
                     ELSE 0::bigint END AS cooldown_remaining_ms,
                CASE WHEN flood_until IS NOT NULL AND flood_until > clock_timestamp()
                     THEN GREATEST(1, CEIL(EXTRACT(EPOCH FROM (flood_until - clock_timestamp())) * 1000))::bigint
                     ELSE 0::bigint END AS flood_remaining_ms,
                cooldown_reason,
                circuit_transitions_total,
                (circuit_probe_token IS NOT NULL AND circuit_probe_expires_at > clock_timestamp()) AS probe_active,
                (state = 'authorized'
                 AND invalid_session_at IS NULL
                 AND authentication_required_at IS NULL
                 AND dc_migration_required_at IS NULL) AS admissible
         FROM telegram_sessions
         WHERE id = {session_id} AND user_id = {user_id}"
    )
    .select_one()
    .await?
    .ok_or(ProviderError::Unavailable)?;

    let admissible: bool = row.try_get("admissible")?;
    Ok((map_status_row(&row)?, admissible))
}

pub async fn inspect(user_id: i64, session_id: i64) -> laravel::Result<CircuitStatus> {
    Ok(query_status(user_id, session_id).await?.0)
}

pub async fn try_admit(user_id: i64, session_id: i64) -> laravel::Result<CircuitAdmission> {
    let probe_row = db::query!(
        "UPDATE telegram_sessions
         SET circuit_state = 'half_open',
             circuit_probe_token = gen_random_uuid(),
             circuit_probe_expires_at = clock_timestamp() + make_interval(secs => CAST({HALF_OPEN_PROBE_TTL_SECONDS} AS double precision)),
             circuit_transitions_total = circuit_transitions_total + 1,
             updated_at = clock_timestamp()
         WHERE id = {session_id}
           AND user_id = {user_id}
           AND state = 'authorized'
           AND invalid_session_at IS NULL
           AND authentication_required_at IS NULL
           AND dc_migration_required_at IS NULL
           AND (flood_until IS NULL OR flood_until <= clock_timestamp())
           AND (
               (circuit_state = 'open' AND cooldown_until <= clock_timestamp())
               OR (circuit_state = 'half_open' AND circuit_probe_expires_at <= clock_timestamp())
           )
         RETURNING circuit_probe_token::text AS token"
    )
    .update_returning()
    .await?;

    if let Some(row) = probe_row {
        return Ok(CircuitAdmission::Allowed {
            probe_token: Some(row.try_get("token")?),
        });
    }

    let (status, admissible) = query_status(user_id, session_id).await?;
    if admissible
        && status.state == CircuitState::Closed
        && status.cooldown_remaining_ms == 0
        && status.flood_remaining_ms == 0
    {
        return Ok(CircuitAdmission::Allowed { probe_token: None });
    }

    let wait_ms = status.cooldown_remaining_ms.max(status.flood_remaining_ms);
    let remaining_ms = if status.state == CircuitState::HalfOpen && wait_ms == 0 {
        1_000
    } else if !admissible && wait_ms == 0 {
        30_000
    } else {
        wait_ms
    };
    Ok(CircuitAdmission::Deferred {
        state: status.state,
        remaining_ms,
    })
}

pub async fn record_success(user_id: i64, session_id: i64, probe_token: Option<&str>) -> laravel::Result<()> {
    match probe_token {
        Some(token) => {
            db::query!(
                "UPDATE telegram_sessions
                 SET circuit_state = 'closed',
                     circuit_failure_count = 0,
                     circuit_opened_at = NULL,
                     cooldown_until = NULL,
                     cooldown_reason = NULL,
                     circuit_probe_token = NULL,
                     circuit_probe_expires_at = NULL,
                     circuit_transitions_total = circuit_transitions_total + 1,
                     updated_at = clock_timestamp()
                 WHERE id = {session_id}
                   AND user_id = {user_id}
                   AND circuit_state = 'half_open'
                   AND circuit_probe_token::text = {token}"
            )
            .update()
            .await?;
        }
        None => {
            db::query!(
                "UPDATE telegram_sessions
                 SET circuit_failure_count = 0,
                     cooldown_until = NULL,
                     cooldown_reason = NULL,
                     updated_at = clock_timestamp()
                 WHERE id = {session_id}
                   AND user_id = {user_id}
                   AND circuit_state = 'closed'
                   AND (circuit_failure_count > 0 OR cooldown_until IS NOT NULL OR cooldown_reason IS NOT NULL)"
            )
            .update()
            .await?;
        }
    }
    Ok(())
}

pub async fn record_failure(
    user_id: i64,
    session_id: i64,
    reason: CircuitFailureReason,
    probe_token: Option<&str>,
) -> laravel::Result<CircuitStatus> {
    let reason_code = reason.as_str();
    let result = db::transaction(async |_| {
        let row = db::query!(
            "SELECT circuit_state, circuit_failure_count, circuit_probe_token::text AS probe_token
             FROM telegram_sessions
             WHERE id = {session_id} AND user_id = {user_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or(ProviderError::Unavailable)?;

        let current_state: String = row.try_get("circuit_state")?;
        let current_failures: i32 = row.try_get("circuit_failure_count")?;
        let active_probe: Option<String> = row.try_get("probe_token")?;

        if current_state == "half_open" {
            let token_matches = match (probe_token, active_probe.as_deref()) {
                (Some(supplied), Some(expected)) => supplied == expected,
                (None, _) => false,
                _ => false,
            };
            if !token_matches {
                return Ok((query_status(user_id, session_id).await?.0, false, false));
            }
        }

        let next_failures = current_failures.saturating_add(1);
        let opens = current_state == "half_open" || current_state == "open" || next_failures >= FAILURE_THRESHOLD;

        if opens {
            let cooldown_secs = open_cooldown_seconds(next_failures);
            let transition_inc = if current_state == "open" { 0_i64 } else { 1_i64 };
            db::query!(
                "UPDATE telegram_sessions
                 SET circuit_state = 'open',
                     circuit_failure_count = {next_failures},
                     circuit_opened_at = COALESCE(circuit_opened_at, clock_timestamp()),
                     cooldown_until = GREATEST(
                         COALESCE(cooldown_until, clock_timestamp()),
                         clock_timestamp() + make_interval(secs => CAST({cooldown_secs} AS double precision))
                     ),
                     cooldown_reason = {reason_code},
                     circuit_probe_token = NULL,
                     circuit_probe_expires_at = NULL,
                     circuit_transitions_total = circuit_transitions_total + {transition_inc},
                     updated_at = clock_timestamp()
                 WHERE id = {session_id} AND user_id = {user_id}"
            )
            .update()
            .await?;
        } else {
            db::query!(
                "UPDATE telegram_sessions
                 SET circuit_failure_count = {next_failures},
                     cooldown_until = GREATEST(
                         COALESCE(cooldown_until, clock_timestamp()),
                         clock_timestamp() + make_interval(secs => CAST({SINGLE_FAILURE_COOLDOWN_SECONDS} AS double precision))
                     ),
                     cooldown_reason = {reason_code},
                     updated_at = clock_timestamp()
                 WHERE id = {session_id} AND user_id = {user_id}"
            )
            .update()
            .await?;
        }

        let status = query_status(user_id, session_id).await?.0;
        Ok((status, opens, current_state != "open"))
    })
    .await?;
    if result.1 && result.2 {
        crate::domains::telegram::actions::events::record(
            user_id,
            session_id,
            "circuit_opened",
            "warning",
            Some(reason_code),
            "Connection temporarily paused after repeated errors.",
            json!({ "failure_count": result.0.failure_count }),
        )
        .await;
    }
    Ok(result.0)
}

pub async fn release_probe(user_id: i64, session_id: i64, probe_token: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE telegram_sessions
         SET circuit_state = 'open',
             circuit_opened_at = COALESCE(circuit_opened_at, clock_timestamp()),
             cooldown_until = COALESCE(cooldown_until, clock_timestamp()),
             circuit_probe_token = NULL,
             circuit_probe_expires_at = NULL,
             circuit_transitions_total = circuit_transitions_total + 1,
             updated_at = clock_timestamp()
         WHERE id = {session_id}
           AND user_id = {user_id}
           AND circuit_state = 'half_open'
           AND circuit_probe_token::text = {probe_token}"
    )
    .update()
    .await?;
    Ok(())
}

/// Explicitly reset a session's circuit breaker without bypassing FloodWait,
/// invalid-session, auth-required, DC-migration or lease ownership fences.
pub async fn manual_reset(
    owner_id: i64,
    session_id: i64,
    actor_user_id: i64,
    note: Option<&str>,
) -> laravel::Result<CircuitStatus> {
    let clean_note: Option<String> = note
        .map(|s| {
            s.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty());

    let result = db::transaction(async |_| {
        let prev = db::query!(
            "SELECT circuit_state, circuit_failure_count
             FROM telegram_sessions
             WHERE id = {session_id} AND user_id = {owner_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or(ProviderError::Unavailable)?;

        let prev_state: String = prev.try_get("circuit_state")?;
        let prev_failures: i32 = prev.try_get("circuit_failure_count")?;
        let transition_inc = if prev_state == "closed" { 0_i64 } else { 1_i64 };

        db::query!(
            "UPDATE telegram_sessions
             SET circuit_state = 'closed',
                 circuit_failure_count = 0,
                 circuit_opened_at = NULL,
                 cooldown_until = NULL,
                 cooldown_reason = NULL,
                 circuit_probe_token = NULL,
                 circuit_probe_expires_at = NULL,
                 circuit_transitions_total = circuit_transitions_total + {transition_inc},
                 updated_at = clock_timestamp()
             WHERE id = {session_id} AND user_id = {owner_id}"
        )
        .update()
        .await?;

        let meta_json = json!({
            "session_id": session_id.to_string(),
            "previous_state": prev_state,
            "previous_failures": prev_failures,
            "note": clean_note,
        })
        .to_string();

        db::query!(
            "INSERT INTO account_security_audit_logs (actor_user_id, target_user_id, event_type, summary, metadata)
             VALUES ({actor_user_id}, {owner_id}, 'telegram.circuit.reset', 'Telegram session circuit breaker reset', CAST({meta_json} AS jsonb))"
        )
        .insert()
        .await?;

        let next_status = query_status(owner_id, session_id).await?.0;
        Ok((next_status, prev_state, prev_failures))
    })
    .await?;
    crate::domains::telegram::actions::events::record(
        owner_id,
        session_id,
        "circuit_reset",
        "info",
        Some("manual_reset"),
        "Connection cooldown was manually reset.",
        json!({ "previous_state": result.1, "previous_failures": result.2 }),
    )
    .await;
    Ok(result.0)
}

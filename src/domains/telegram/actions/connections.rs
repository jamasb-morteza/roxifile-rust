use crate::domains::{
    identity,
    networking::{proxy::ProxyRoute, proxy_registry},
    telegram::{
        actions::{
            drives::{self, UpsertDriveParams},
            registry::{self, ConnectionKind},
        },
        dto::connections::{
            BrowserAuthStep, ConnectionRoute, CreateInviteDto, CreateTelegramConnectionDto,
            CreateTelegramDestinationDto, CreateTelegramDestinationResult, CreatedTelegramDestination,
            CreatedTelegramInvite, DisconnectTelegramConnectionResult, PhoneLoginIntent, RemoteSignOutOutcome,
            SharedTelegramConnectionItem, TelegramConnectionGrantItem, TelegramConnectionInviteItem,
            TelegramConnectionItem, TelegramConnectionsPayload, UpdateTelegramConnectionDto,
        },
        services::{
            browser_auth,
            discovery::{LiveDestinationCreator, TelegramDestinationCreator},
            privacy,
            rpc::DcMigrationRequired,
        },
    },
};
use crate::models::User;
use laravel::{db, hash::Password};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::events;

const INVITE_TTL_DAYS: i32 = 7;

pub(crate) async fn count_user_channel_drives(owner: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT (
            (SELECT count(*)::bigint FROM telegram_drives WHERE user_id={owner} AND destination_kind='channel')
            + (SELECT count(*)::bigint FROM managed_telegram_drives WHERE user_id={owner} AND destination_kind='channel' AND state IN ('active','permission_lost'))
        ) AS total"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

fn random_invite_token() -> laravel::Result<String> {
    let mut bytes = [0u8; 24];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::abort_with(500, "Failed to generate invite token."))?;
    let mut token = String::with_capacity(5 + bytes.len() * 2);
    token.push_str("rxtg_");
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut token, "{b:02x}");
    }
    Ok(token)
}

fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub(crate) fn validate_label(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > 120 {
        return Err(laravel::abort_with(
            422,
            "Connection label must be at most 120 characters.",
        ));
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn validate_positive_opt(value: Option<i64>, label: &str) -> laravel::Result<Option<i64>> {
    if let Some(v) = value
        && v <= 0
    {
        return Err(laravel::abort_with(422, format!("{label} must be positive.")));
    }
    Ok(value)
}

pub(crate) fn validate_destination(
    kind: &str,
    dest_kind: &str,
    chat_id: Option<i64>,
    title: Option<&str>,
) -> laravel::Result<(String, Option<i64>, Option<String>)> {
    let clean_kind = dest_kind.trim();
    if !matches!(clean_kind, "saved_messages" | "channel" | "group") {
        return Err(laravel::abort_with(
            422,
            "Destination kind must be saved_messages, channel, or group.",
        ));
    }
    if kind == "bot" && clean_kind == "saved_messages" {
        return Err(laravel::abort_with(
            422,
            "Bot connections must target a channel or group chat ID instead of Saved Messages.",
        ));
    }
    if clean_kind == "saved_messages" {
        if chat_id.is_some() {
            return Err(laravel::abort_with(
                422,
                "Saved Messages destination must not specify a chat ID.",
            ));
        }
        return Ok(("saved_messages".to_owned(), None, None));
    }
    let id = chat_id
        .filter(|id| *id != 0)
        .ok_or_else(|| laravel::abort_with(422, "Channel or group destination requires a non-zero chat ID."))?;
    let clean_title = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            if t.chars().count() > 200 {
                Err(laravel::abort_with(
                    422,
                    "Destination title must be at most 200 characters.",
                ))
            } else {
                Ok(t.to_owned())
            }
        })
        .transpose()?;
    Ok((clean_kind.to_owned(), Some(id), clean_title))
}

fn map_connection_row(row: &laravel::db::Row) -> laravel::Result<TelegramConnectionItem> {
    Ok(TelegramConnectionItem {
        managed: row.try_get("managed")?,
        id: row.try_get::<i64>("id")?.to_string(),
        kind: row.try_get("kind")?,
        label: row.try_get("label")?,
        state: row.try_get("state")?,
        account_id: row
            .try_get::<Option<i64>>("telegram_account_id")?
            .map(|id| id.to_string()),
        account_display_name: row.try_get("account_display_name")?,
        account_username: row.try_get("account_username")?,
        masked_phone: row.try_get("masked_phone")?,
        home_dc: row.try_get("verified_home_dc")?,
        has_verified_phone: row.try_get("has_verified_phone")?,
        first_connected_at: row.try_get("first_connected_at")?,
        last_authorized_at: row.try_get("last_authorized_at")?,
        disconnected_at: row.try_get("disconnected_at")?,
        disconnect_reason_code: row.try_get("disconnect_reason_code")?,
        disconnect_reason_detail: row.try_get("disconnect_reason_detail")?,
        in_use: row.try_get("in_use")?,
        is_default: row.try_get("is_default")?,
        destination_kind: row.try_get("destination_kind")?,
        destination_chat_id: row
            .try_get::<Option<i64>>("destination_chat_id")?
            .map(|id| id.to_string()),
        destination_title: row.try_get("destination_title")?,
        quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|b| b.to_string()),
        used_bytes: row.try_get::<i64>("used_bytes")?.to_string(),
        max_upload_bytes: row.try_get::<Option<i64>>("max_upload_bytes")?.map(|b| b.to_string()),
        shared_enabled: row.try_get("shared_enabled")?,
        proxy_id: row.try_get::<Option<i64>>("proxy_id")?.map(|id| id.to_string()),
        proxy_ids: row
            .try_get::<String>("proxy_ids")?
            .split(',')
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .collect(),
        proxy_failure_limit: row.try_get::<i16>("proxy_failure_limit")?.clamp(1, 10) as u8,
        authentication_required: row.try_get("authentication_required")?,
        dc_migration_required: row.try_get("dc_migration_required")?,
        circuit_state: row.try_get("circuit_state")?,
        circuit_failure_count: row.try_get("circuit_failure_count")?,
        cooldown_remaining_ms: row.try_get("cooldown_remaining_ms")?,
        cooldown_reason: row.try_get("cooldown_reason")?,
        flood_remaining_ms: row.try_get("flood_remaining_ms")?,
    })
}

pub(crate) async fn load_connection_item(owner: i64, session_id: i64) -> laravel::Result<TelegramConnectionItem> {
    let row = db::query!(
        "SELECT s.id, s.kind, s.label,
            EXISTS(SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id) AS managed,
            CASE WHEN s.invalid_session_at IS NOT NULL AND s.state <> 'invalidated' THEN 'invalid_session' ELSE s.state END AS state,
            s.telegram_account_id, s.account_display_name, s.account_username, s.masked_phone,
            s.verified_phone_tag IS NOT NULL AS has_verified_phone,
            s.verified_home_dc,
            to_char(s.first_connected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS first_connected_at,
            to_char(s.last_authorized_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_authorized_at,
            to_char(s.disconnected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS disconnected_at,
            s.disconnect_reason_code, s.disconnect_reason_detail,
            (s.owner_token IS NOT NULL) AS in_use,
            s.is_default, s.destination_kind, s.destination_chat_id, s.destination_title,
            s.quota_bytes, s.max_upload_bytes, s.shared_enabled, s.proxy_id, s.proxy_failure_limit,
            COALESCE((SELECT string_agg(x.proxy_id::text, ',' ORDER BY x.position)
                FROM telegram_session_proxy_routes x WHERE x.session_id=s.id AND x.user_id=s.user_id), '') AS proxy_ids,
            (s.authentication_required_at IS NOT NULL) AS authentication_required,
            (s.dc_migration_required_at IS NOT NULL) AS dc_migration_required,
            s.circuit_state,
            s.circuit_failure_count,
            CASE WHEN s.cooldown_until IS NOT NULL AND s.cooldown_until > statement_timestamp()
                 THEN GREATEST(1, CEIL(EXTRACT(EPOCH FROM (s.cooldown_until - statement_timestamp())) * 1000))::bigint
                 ELSE NULL::bigint END AS cooldown_remaining_ms,
            s.cooldown_reason,
            CASE WHEN s.flood_until IS NOT NULL AND s.flood_until > statement_timestamp()
                 THEN GREATEST(1, CEIL(EXTRACT(EPOCH FROM (s.flood_until - statement_timestamp())) * 1000))::bigint
                 ELSE NULL::bigint END AS flood_remaining_ms,
            COALESCE((
                SELECT SUM(t.total_bytes)::bigint
                FROM telegram_upload_bindings b
                JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
                WHERE b.session_id = s.id
                  AND b.user_id = s.user_id
            ), 0)::bigint AS used_bytes
         FROM telegram_sessions s
         WHERE s.id = {session_id} AND s.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    map_connection_row(&row)
}

pub(crate) async fn require_verified_owner(actor: &User) -> laravel::Result<i64> {
    let owner = identity::owner(actor)?;
    let verified = db::query!("SELECT email_verified_at IS NOT NULL FROM users WHERE id={owner}")
        .scalar::<bool>()
        .await?
        == Some(true);
    if !verified {
        return Err(laravel::abort_with(403, "Verified email address required."));
    }
    Ok(owner)
}

/// Reading the cards must never acquire a sender, decrypt a profile or probe a proxy.
pub async fn connection_routes(actor: &User) -> laravel::Result<Vec<ConnectionRoute>> {
    let owner = identity::owner(actor)?;
    let rows = db::query!(
        "SELECT s.id, s.owner_token IS NOT NULL AS in_use,
             CASE WHEN s.owner_token IS NULL OR s.state = 'invalidated' OR s.invalid_session_at IS NOT NULL THEN 'idle'
                  WHEN s.last_heartbeat_at > statement_timestamp() - interval '30 seconds' THEN COALESCE(s.route_mode, 'unknown')
                  ELSE 'unknown' END AS mode,
             COALESCE((SELECT json_agg(json_build_object('id',p.id::text,'name',p.name) ORDER BY p.id)::text
                       FROM telegram_proxies p WHERE p.user_id=s.user_id AND p.id=ANY(s.active_proxy_ids)), '[]') AS proxies
         FROM telegram_sessions s WHERE s.user_id={owner} ORDER BY s.id"
    ).select().await?;
    rows.into_iter()
        .map(|row| {
            let mut mode: String = row.try_get("mode")?;
            let active_proxies: Vec<_> = if mode == "proxy" {
                serde_json::from_str(&row.try_get::<String>("proxies")?)?
            } else {
                Vec::new()
            };
            if mode == "proxy" && active_proxies.is_empty() {
                mode = "unknown".to_string();
            }
            Ok(ConnectionRoute {
                id: row.try_get::<i64>("id")?.to_string(),
                in_use: row.try_get("in_use")?,
                mode,
                active_proxies,
            })
        })
        .collect()
}

pub async fn list_connections(actor: &User) -> laravel::Result<TelegramConnectionsPayload> {
    let owner = identity::owner(actor)?;
    let is_admin = identity::is_administrator(actor).await?;

    let rows = db::query!(
        "SELECT s.id, s.kind, s.label,
            EXISTS(SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id) AS managed,
            CASE WHEN s.invalid_session_at IS NOT NULL AND s.state <> 'invalidated' THEN 'invalid_session' ELSE s.state END AS state,
            s.telegram_account_id, s.account_display_name, s.account_username, s.masked_phone,
            s.verified_phone_tag IS NOT NULL AS has_verified_phone,
            s.verified_home_dc,
            to_char(s.first_connected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS first_connected_at,
            to_char(s.last_authorized_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_authorized_at,
            to_char(s.disconnected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS disconnected_at,
            s.disconnect_reason_code, s.disconnect_reason_detail,
            (s.owner_token IS NOT NULL) AS in_use,
            s.is_default, s.destination_kind, s.destination_chat_id, s.destination_title,
            s.quota_bytes, s.max_upload_bytes, s.shared_enabled, s.proxy_id, s.proxy_failure_limit,
            COALESCE((SELECT string_agg(x.proxy_id::text, ',' ORDER BY x.position)
                FROM telegram_session_proxy_routes x WHERE x.session_id=s.id AND x.user_id=s.user_id), '') AS proxy_ids,
            (s.authentication_required_at IS NOT NULL) AS authentication_required,
            (s.dc_migration_required_at IS NOT NULL) AS dc_migration_required,
            s.circuit_state,
            s.circuit_failure_count,
            CASE WHEN s.cooldown_until IS NOT NULL AND s.cooldown_until > statement_timestamp()
                 THEN GREATEST(1, CEIL(EXTRACT(EPOCH FROM (s.cooldown_until - statement_timestamp())) * 1000))::bigint
                 ELSE NULL::bigint END AS cooldown_remaining_ms,
            s.cooldown_reason,
            CASE WHEN s.flood_until IS NOT NULL AND s.flood_until > statement_timestamp()
                 THEN GREATEST(1, CEIL(EXTRACT(EPOCH FROM (s.flood_until - statement_timestamp())) * 1000))::bigint
                 ELSE NULL::bigint END AS flood_remaining_ms,
            COALESCE((
                SELECT SUM(t.total_bytes)::bigint
                FROM telegram_upload_bindings b
                JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
                WHERE b.session_id = s.id
                  AND b.user_id = s.user_id
            ), 0)::bigint AS used_bytes
         FROM telegram_sessions s
         WHERE s.user_id = {owner}
         ORDER BY s.is_default DESC, s.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let connections = rows
        .iter()
        .map(map_connection_row)
        .collect::<laravel::Result<Vec<_>>>()?;

    let shared_rows = db::query!(
        "SELECT g.id AS grant_id, s.id AS session_id, s.kind, s.label, u.email AS owner_email,
                g.grant_kind, s.destination_kind, s.destination_title, g.quota_bytes, s.verified_home_dc
         FROM telegram_connection_grants g
         JOIN telegram_sessions s ON s.id = g.session_id
         JOIN users u ON u.id = g.owner_user_id
         WHERE g.grantee_user_id = {owner}
           AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id)
           AND g.revoked_at IS NULL
           AND s.state = 'authorized'
           AND s.invalid_session_at IS NULL
         ORDER BY g.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let shared_with_me = shared_rows
        .iter()
        .map(|row| {
            Ok(SharedTelegramConnectionItem {
                grant_id: row.try_get::<i64>("grant_id")?.to_string(),
                session_id: row.try_get::<i64>("session_id")?.to_string(),
                kind: row.try_get("kind")?,
                label: row.try_get("label")?,
                owner_email: row.try_get("owner_email")?,
                grant_kind: row.try_get("grant_kind")?,
                destination_kind: row.try_get("destination_kind")?,
                destination_title: row.try_get("destination_title")?,
                quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|b| b.to_string()),
                home_dc: row.try_get("verified_home_dc")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let invite_rows = db::query!(
        "SELECT id, session_id, invited_email, quota_bytes,
            CASE
                WHEN revoked_at IS NOT NULL THEN 'revoked'
                WHEN accepted_at IS NOT NULL THEN 'accepted'
                WHEN expires_at <= clock_timestamp() THEN 'expired'
                ELSE 'pending'
            END AS status,
            to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at
         FROM telegram_connection_invites
         WHERE owner_user_id = {owner}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let invites = invite_rows
        .iter()
        .map(|row| {
            Ok(TelegramConnectionInviteItem {
                id: row.try_get::<i64>("id")?.to_string(),
                session_id: row.try_get::<i64>("session_id")?.to_string(),
                invited_email: row.try_get("invited_email")?,
                quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|b| b.to_string()),
                status: row.try_get("status")?,
                expires_at: row.try_get("expires_at")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let grant_rows = db::query!(
        "SELECT g.id, g.session_id, g.grantee_user_id, u.email AS grantee_email, g.grant_kind, g.quota_bytes,
            to_char(g.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at
         FROM telegram_connection_grants g
         JOIN users u ON u.id = g.grantee_user_id
         WHERE g.owner_user_id = {owner} AND g.revoked_at IS NULL
         ORDER BY g.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let grants = grant_rows
        .iter()
        .map(|row| {
            Ok(TelegramConnectionGrantItem {
                id: row.try_get::<i64>("id")?.to_string(),
                session_id: row.try_get::<i64>("session_id")?.to_string(),
                grantee_user_id: row.try_get::<i64>("grantee_user_id")?.to_string(),
                grantee_email: row.try_get("grantee_email")?,
                grant_kind: row.try_get("grant_kind")?,
                quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|b| b.to_string()),
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let drives = drives::list_owner_drives(owner).await?;
    let limits = identity::user_limits_and_usage(actor).await?;

    Ok(TelegramConnectionsPayload {
        live_auth_enabled: browser_auth::is_live_engine_enabled(),
        direct_login_allowed: laravel::config()
            .section::<crate::config::TelegramSystemMessaging>()
            .allow_direct,
        telegram_session_name: privacy::TELEGRAM_CLIENT_DEVICE_MODEL,
        is_admin,
        connections,
        drives,
        shared_with_me,
        invites,
        grants,
        limits: Some(limits),
    })
}

pub async fn create_connection(
    actor: &User,
    dto: CreateTelegramConnectionDto,
) -> laravel::Result<TelegramConnectionItem> {
    let owner = require_verified_owner(actor).await?;
    let kind_str = dto.kind.trim();
    let kind = match kind_str {
        "personal" => ConnectionKind::Personal,
        "bot" => ConnectionKind::Bot,
        _ => {
            return Err(laravel::abort_with(422, "Connection kind must be 'personal' or 'bot'."));
        }
    };
    let label = validate_label(&dto.label)?;
    let quota_bytes = validate_positive_opt(dto.quota_bytes, "Quota bytes")?;
    let max_upload_bytes = validate_positive_opt(dto.max_upload_bytes, "Max upload bytes")?;
    if let (Some(quota), Some(max_up)) = (quota_bytes, max_upload_bytes)
        && max_up > quota
    {
        return Err(laravel::abort_with(
            422,
            "Maximum upload size cannot exceed connection quota.",
        ));
    }
    let (dest_kind, dest_chat_id, dest_title) = validate_destination(
        kind_str,
        &dto.destination_kind,
        dto.destination_chat_id,
        dto.destination_title.as_deref(),
    )?;

    let session_id = db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id={owner} FOR UPDATE")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(403))?;
        let limits = identity::effective_limits(owner).await?;
        let count =
            db::query!("SELECT count(*) FROM telegram_sessions WHERE user_id={owner} AND state <> 'invalidated'")
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
        if count >= i64::from(limits.max_telegram_connections) {
            return Err(laravel::abort_with(409, "Connection limit reached for your plan."));
        }
        if kind == ConnectionKind::Bot {
            let bot_count = db::query!(
                "SELECT count(*) FROM telegram_sessions WHERE user_id={owner} AND kind='bot' AND state <> 'invalidated'"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            if bot_count >= i64::from(limits.max_bot_connections) {
                return Err(laravel::abort_with(409, "Bot connection limit reached for your plan."));
            }
        }
        if dest_kind == "channel" && count_user_channel_drives(owner).await? >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                409,
                "Dedicated channel limit reached for your plan.",
            ));
        }
        let id = registry::create(owner, kind).await?;
        if let Some(proxies) = &dto.proxy_ids {
            proxy_registry::assign_many(owner, id, proxies, dto.proxy_failure_limit).await?;
        }
        if dto.is_default {
            db::query!("UPDATE telegram_sessions SET is_default=FALSE WHERE user_id={owner} AND is_default")
                .update()
                .await?;
        }
        let is_default = dto.is_default;
        db::query!(
            "UPDATE telegram_sessions
             SET label={label}, is_default={is_default}, destination_kind={dest_kind},
                 destination_chat_id={dest_chat_id}, destination_title={dest_title},
                 quota_bytes={quota_bytes}, max_upload_bytes={max_upload_bytes}, updated_at=clock_timestamp()
             WHERE id={id} AND user_id={owner}"
        )
        .update()
        .await?;

        let drive_label = if !label.is_empty() {
            label.clone()
        } else if let Some(title) = dest_title.as_deref().filter(|t| !t.is_empty()) {
            title.to_owned()
        } else if dest_kind == "channel" {
            "Telegram Channel".to_owned()
        } else if dest_kind == "group" {
            "Telegram Group".to_owned()
        } else {
            "Saved Messages".to_owned()
        };
        drives::upsert_drive_in_tx(
            owner,
            UpsertDriveParams {
                session_id: id,
                label: drive_label,
                dest_kind: dest_kind.clone(),
                dest_chat_id,
                dest_title: dest_title.clone(),
                quota_bytes,
                max_upload_bytes,
                make_default: is_default,
            },
        )
        .await?;

        if dto.proxy_ids.is_none() && laravel::config().app.env.is_local() {
            let app_config = laravel::config();
            let config = app_config.section::<crate::config::TelegramLogin>();
            let route = ProxyRoute::parse(&config.proxy_url)?;
            let proxy = proxy_registry::create(owner, "Local storage route", &route).await?;
            proxy_registry::assign(owner, id, Some(proxy)).await?;
        }

        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_created",
            "Telegram storage connection created",
            json!({
                "session_id": id,
                "kind": kind_str,
                "destination_kind": dest_kind,
            }),
        )
        .await?;
        events::record(
            owner,
            id,
            "connection_created",
            "info",
            None,
            "Telegram storage connection created.",
            json!({ "kind": kind_str, "destination_kind": dest_kind }),
        )
        .await;
        Ok(id)
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_connection_item(owner, session_id).await
}

pub async fn update_connection(
    actor: &User,
    session_id: i64,
    dto: UpdateTelegramConnectionDto,
) -> laravel::Result<TelegramConnectionItem> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let is_admin = identity::is_administrator(actor).await?;

    db::transaction(async |_| {
        let row = db::query!(
                "SELECT kind, state, label, is_default, destination_kind, destination_chat_id, destination_title,
                    quota_bytes, max_upload_bytes, shared_enabled, proxy_failure_limit,
                    EXISTS(SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=telegram_sessions.id) AS managed
             FROM telegram_sessions
             WHERE id={session_id} AND user_id={owner}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        let state: String = row.try_get("state")?;
        if row.try_get::<bool>("managed")? && dto.shared_enabled == Some(true) {
            return Err(laravel::abort_with(409, "Managed Telegram sessions cannot be shared as personal storage."));
        }
        if state == "invalidated" {
            return Err(laravel::abort_with(
                409,
                "Cannot modify an invalidated Telegram connection.",
            ));
        }
        let kind: String = row.try_get("kind")?;
        let old_label: String = row.try_get("label")?;
        let label = match dto.label {
            Some(ref raw) => validate_label(raw)?,
            None => old_label.clone(),
        };
        let next_quota = match dto.quota_bytes {
            Some(opt) => validate_positive_opt(opt, "Quota bytes")?,
            None => row.try_get("quota_bytes")?,
        };
        let next_max_upload = match dto.max_upload_bytes {
            Some(opt) => validate_positive_opt(opt, "Max upload bytes")?,
            None => row.try_get("max_upload_bytes")?,
        };
        if let (Some(quota), Some(max_up)) = (next_quota, next_max_upload)
            && max_up > quota
        {
            return Err(laravel::abort_with(
                422,
                "Maximum upload size cannot exceed connection quota.",
            ));
        }

        let current_dest_kind: String = row.try_get("destination_kind")?;
        let current_dest_chat_id: Option<i64> = row.try_get("destination_chat_id")?;
        let current_dest_title: Option<String> = row.try_get("destination_title")?;
        let (dest_kind, dest_chat_id, dest_title) = if dto.destination_kind.is_some()
            || dto.destination_chat_id.is_some()
            || dto.destination_title.is_some()
        {
            let dk = dto.destination_kind.as_deref().unwrap_or(&current_dest_kind);
            let dc = if dk == "saved_messages" {
                None
            } else {
                dto.destination_chat_id.or(current_dest_chat_id)
            };
            let dt = if dto.destination_title.is_some() {
                dto.destination_title.as_deref()
            } else {
                current_dest_title.as_deref()
            };
            validate_destination(&kind, dk, dc, dt)?
        } else {
            (current_dest_kind, current_dest_chat_id, current_dest_title)
        };

        let next_shared = match dto.shared_enabled {
            Some(true) => {
                if !is_admin {
                    return Err(laravel::abort_with(
                        403,
                        "Only administrators may enable shared Roxi storage connections.",
                    ));
                }
                true
            }
            Some(false) => false,
            None => row.try_get("shared_enabled")?,
        };
        if next_shared {
            let conflict = db::query!(
                "SELECT EXISTS (
                   SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id}
                   UNION ALL
                   SELECT 1 FROM app_telegram_messaging_settings WHERE admin_telegram_session_id={session_id}
                 )"
            )
            .scalar::<bool>()
            .await?;
            if conflict == Some(true) {
                return Err(laravel::abort_with(409, "This Telegram session is reserved for another service."));
            }
        }

        if let Some(proxies) = &dto.proxy_ids {
            let limit = dto.proxy_failure_limit.unwrap_or(u8::try_from(row.try_get::<i16>("proxy_failure_limit")?)?);
            proxy_registry::assign_many(owner, session_id, proxies, limit).await?;
        } else if dto.proxy_failure_limit.is_some() {
            return Err(laravel::abort_with(422, "Include the proxy list when changing the attempt limit."));
        }

        let next_default = dto.is_default.unwrap_or(row.try_get("is_default")?);
        if next_default {
            db::query!(
                "UPDATE telegram_sessions SET is_default=FALSE WHERE user_id={owner} AND id <> {session_id} AND is_default"
            )
            .update()
            .await?;
        }

        db::query!(
            "UPDATE telegram_sessions
             SET label={label}, is_default={next_default}, destination_kind={dest_kind},
                 destination_chat_id={dest_chat_id}, destination_title={dest_title},
                 quota_bytes={next_quota}, max_upload_bytes={next_max_upload},
                 shared_enabled={next_shared}, updated_at=clock_timestamp()
             WHERE id={session_id} AND user_id={owner}"
        )
        .update()
        .await?;

        if label != old_label {
            events::record(
                owner,
                session_id,
                "connection_renamed",
                "info",
                None,
                "Connection renamed.",
                json!({}),
            )
            .await;
        }

        Ok(())
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_connection_item(owner, session_id).await
}

async fn retire_shared_sender(owner: i64, session_id: i64) -> laravel::Result<()> {
    #[cfg(feature = "grammers-client")]
    {
        use super::super::services::session_broker::{self, Command};
        session_broker::request::<()>(owner, Command::Retire { session: session_id }).await?;
    }
    #[cfg(not(feature = "grammers-client"))]
    let _ = (owner, session_id);
    Ok(())
}

async fn reclaim_stale_session_lock(owner: i64, session_id: i64) -> laravel::Result<bool> {
    #[cfg(feature = "grammers-client")]
    if super::super::services::session_manager::try_recover_stale_local_lock(owner, session_id).await? {
        return Ok(true);
    }
    let changed = db::query!(
        "UPDATE telegram_sessions
         SET state=CASE WHEN invalid_session_at IS NOT NULL THEN 'invalidated' ELSE state END,
             encrypted_snapshot=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE encrypted_snapshot END,
             verified_home_dc=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE verified_home_dc END,
             owner_token=NULL, route_mode=NULL, active_proxy_ids=NULL,
             owner_guard_identity=NULL,
             acquired_at=NULL,
             last_heartbeat_at=NULL,
             fence=fence+1,
             updated_at=clock_timestamp()
         WHERE id={session_id}
           AND user_id={owner}
           AND owner_token IS NOT NULL AND owner_guard_identity IS NULL
           AND (
               COALESCE(last_heartbeat_at, acquired_at) IS NULL
               OR COALESCE(last_heartbeat_at, acquired_at) < clock_timestamp() - interval '2 minutes'
           )"
    )
    .update()
    .await?;
    Ok(changed > 0)
}

pub async fn disconnect_connection(
    actor: &User,
    session_id: i64,
    password: &Password,
) -> laravel::Result<DisconnectTelegramConnectionResult> {
    disconnect_connection_with_remote_logout(actor, session_id, password, browser_auth::logout_session).await
}

pub async fn disconnect_connection_with_remote_logout<F, Fut>(
    actor: &User,
    session_id: i64,
    password: &Password,
    remote_logout: F,
) -> laravel::Result<DisconnectTelegramConnectionResult>
where
    F: FnOnce(i64, i64) -> Fut,
    Fut: std::future::Future<Output = laravel::Result<bool>>,
{
    let owner = identity::owner(actor)?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    if !laravel::hash::check(password, &actor.password).await {
        return Err(laravel::abort_with(403, "Current password required."));
    }

    retire_shared_sender(owner, session_id).await?;

    let state = db::transaction(async |_| {
        let acct_pw = db::query!("SELECT password FROM users WHERE id={owner} AND suspended_at IS NULL FOR SHARE")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(403))?;
        if acct_pw != actor.password.as_str() {
            return Err(laravel::abort_with(403, "Password changed; try again."));
        }
        let row = db::query!(
            "SELECT state, owner_token IS NOT NULL AS in_use
             FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let state: String = row.try_get("state")?;
        let in_use: bool = row.try_get("in_use")?;
        if state == "invalidated" {
            return Err(laravel::abort_with(409, "Connection is already disconnected."));
        }
        if in_use && !reclaim_stale_session_lock(owner, session_id).await? {
            return Err(laravel::abort_with(
                409,
                "Connection is currently in use. Wait for transfers to finish before disconnecting.",
            ));
        }
        Ok(state)
    })
    .await?;

    let outcome = if state == "authorized" {
        match remote_logout(owner, session_id).await {
            Ok(true) => RemoteSignOutOutcome::Confirmed,
            Ok(false) => RemoteSignOutOutcome::Unconfirmed,
            Err(error) => {
                tracing::warn!(
                    status = error.status().as_u16(),
                    detail = %privacy::redact_log_text(&error.to_string()),
                    "Best-effort remote Telegram sign_out unconfirmed during disconnect"
                );
                RemoteSignOutOutcome::Unconfirmed
            }
        }
    } else {
        let _ = browser_auth::cancel_session_challenges(owner, session_id).await;
        RemoteSignOutOutcome::NotApplicable
    };

    let reason_code = outcome.reason_code();
    let reason_detail = outcome.reason_detail();
    let severity = if outcome == RemoteSignOutOutcome::Unconfirmed {
        "warning"
    } else {
        "info"
    };
    let status_str = outcome.as_str();

    db::transaction(async |_| {
        db::query!(
            "UPDATE telegram_sessions
             SET state='invalidated', encrypted_snapshot=NULL, verified_home_dc=NULL,
                 authentication_required_at=NULL, dc_migration_required_at=NULL, migration_target_dc=NULL,
                 is_default=FALSE, shared_enabled=FALSE, owner_token=NULL, route_mode=NULL, active_proxy_ids=NULL,
                 owner_guard_identity=NULL, acquired_at=NULL, last_heartbeat_at=NULL,
                 disconnected_at=clock_timestamp(),
                 disconnect_reason_code={reason_code},
                 disconnect_reason_detail={reason_detail},
                 fence=fence+1, updated_at=clock_timestamp()
             WHERE id={session_id} AND user_id={owner}"
        )
        .update()
        .await?;
        db::query!("UPDATE telegram_drives SET is_default=FALSE, updated_at=clock_timestamp() WHERE session_id={session_id} AND user_id={owner} AND is_default")
            .update()
            .await?;
        db::query!(
            "UPDATE telegram_connection_invites
             SET revoked_at=clock_timestamp()
             WHERE session_id={session_id} AND owner_user_id={owner} AND revoked_at IS NULL AND accepted_at IS NULL"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE telegram_connection_grants
             SET revoked_at=clock_timestamp()
             WHERE session_id={session_id} AND owner_user_id={owner} AND revoked_at IS NULL"
        )
        .update()
        .await?;
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_disconnected",
            "Telegram storage connection disconnected",
            json!({
                "session_id": session_id,
                "remote_sign_out_status": status_str,
                "local_snapshot_cleared": true,
            }),
        )
        .await?;
        events::record(
            owner,
            session_id,
            "disconnected",
            severity,
            Some(reason_code),
            reason_detail,
            json!({
                "remote_sign_out_status": status_str,
                "local_snapshot_cleared": true,
            }),
        )
        .await;
        Ok(())
    })
    .await?;
    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(DisconnectTelegramConnectionResult {
        disconnected: true,
        remote_sign_out_status: status_str,
        disconnect_reason_code: reason_code,
        disconnect_reason_detail: reason_detail,
        local_snapshot_cleared: true,
        telegram_session_name: privacy::TELEGRAM_CLIENT_DEVICE_MODEL,
    })
}

pub async fn reconnect_connection(actor: &User, session_id: i64) -> laravel::Result<TelegramConnectionItem> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }

    let precheck = db::query!(
        "SELECT state, (authentication_required_at IS NOT NULL OR invalid_session_at IS NOT NULL) AS needs_reauth
         FROM telegram_sessions WHERE id={session_id} AND user_id={owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let pre_state: String = precheck.try_get("state")?;
    let pre_needs_reauth: bool = precheck.try_get("needs_reauth")?;
    if pre_needs_reauth && pre_state != "invalidated" {
        retire_shared_sender(owner, session_id).await?;
    }

    db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id={owner} FOR UPDATE")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(403))?;
        let row = db::query!(
            "SELECT kind, state, (authentication_required_at IS NOT NULL OR invalid_session_at IS NOT NULL) AS needs_reauth,
                    owner_token IS NOT NULL AS in_use
             FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let kind: String = row.try_get("kind")?;
        let state: String = row.try_get("state")?;
        let needs_reauth: bool = row.try_get("needs_reauth")?;
        let in_use: bool = row.try_get("in_use")?;
        if state != "invalidated" && !needs_reauth {
            return Err(laravel::abort_with(
                409,
                "Only disconnected Telegram connections can be reconnected.",
            ));
        }
        if state == "invalidated" {
            let limits = identity::effective_limits(owner).await?;
            let active_count =
                db::query!("SELECT count(*) FROM telegram_sessions WHERE user_id={owner} AND state <> 'invalidated'")
                    .scalar::<i64>()
                    .await?
                    .unwrap_or(0);
            if active_count >= i64::from(limits.max_telegram_connections) {
                return Err(laravel::abort_with(409, "Connection limit reached for your plan."));
            }
            if kind == "bot" {
                let bot_count = db::query!(
                    "SELECT count(*) FROM telegram_sessions WHERE user_id={owner} AND kind='bot' AND state <> 'invalidated'"
                )
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
                if bot_count >= i64::from(limits.max_bot_connections) {
                    return Err(laravel::abort_with(409, "Bot connection limit reached for your plan."));
                }
            }
        }
        if in_use && !reclaim_stale_session_lock(owner, session_id).await? {
            return Err(laravel::abort_with(
                409,
                "Telegram connection is currently busy in another process.",
            ));
        }

        db::query!(
            "UPDATE telegram_sessions
             SET state='pending', encrypted_snapshot=NULL, verified_home_dc=NULL,
                 authentication_required_at=NULL, invalid_session_at=NULL,
                 dc_migration_required_at=NULL, migration_target_dc=NULL,
                 circuit_state='closed', circuit_failure_count=0,
                 cooldown_until=NULL, cooldown_reason=NULL, circuit_probe_token=NULL,
                 flood_until=NULL, owner_token=NULL, owner_guard_identity=NULL, route_mode=NULL, active_proxy_ids=NULL,
                 acquired_at=NULL, last_heartbeat_at=NULL,
                 disconnect_reason_code='reset_for_reconnect',
                 disconnect_reason_detail='Connection reset for re-authentication.',
                 fence=fence+1, updated_at=clock_timestamp()
             WHERE id={session_id} AND user_id={owner}"
        )
        .update()
        .await?;
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_reconnected",
            "Telegram storage connection reset for reconnection",
            json!({ "session_id": session_id }),
        )
        .await?;
        events::record(
            owner,
            session_id,
            "reconnect_started",
            "info",
            Some("reset_for_reconnect"),
            "Connection reset for re-authentication.",
            json!({}),
        )
        .await;
        Ok(())
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_connection_item(owner, session_id).await
}

pub async fn create_destination(
    actor: &User,
    session_id: i64,
    dto: CreateTelegramDestinationDto,
) -> laravel::Result<CreateTelegramDestinationResult> {
    create_destination_with_creator(actor, session_id, dto, &LiveDestinationCreator).await
}

pub async fn create_destination_with_creator<C: TelegramDestinationCreator>(
    actor: &User,
    session_id: i64,
    dto: CreateTelegramDestinationDto,
    creator: &C,
) -> laravel::Result<CreateTelegramDestinationResult> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let clean_kind = dto.destination_kind.trim();
    if !matches!(clean_kind, "channel" | "group") {
        return Err(laravel::abort_with(422, "Destination kind must be channel or group."));
    }
    let clean_title = dto.title.trim();
    if clean_title.is_empty() || clean_title.chars().count() > 128 {
        return Err(laravel::abort_with(
            422,
            "Channel or group title must be between 1 and 128 characters.",
        ));
    }
    let clean_about = dto.about.trim();
    if clean_about.chars().count() > 255 {
        return Err(laravel::abort_with(422, "Description must be at most 255 characters."));
    }

    let row = db::query!(
        "SELECT kind, state, owner_token IS NOT NULL AS in_use, invalid_session_at IS NOT NULL AS invalid
         FROM telegram_sessions WHERE id={session_id} AND user_id={owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let kind: String = row.try_get("kind")?;
    let state: String = row.try_get("state")?;
    let invalid: bool = row.try_get("invalid")?;
    if kind != "personal" {
        return Err(laravel::abort_with(
            422,
            "Only personal Telegram accounts can create channels or groups automatically.",
        ));
    }
    if state != "authorized" || invalid {
        return Err(laravel::abort_with(
            409,
            "Authorize this Telegram connection before creating a channel or group.",
        ));
    }
    if clean_kind == "channel" {
        let limits = identity::effective_limits(owner).await?;
        if count_user_channel_drives(owner).await? >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                409,
                "Dedicated channel limit reached for your plan.",
            ));
        }
    }
    if row.try_get::<bool>("in_use")? {
        #[cfg(feature = "grammers-client")]
        let shared = super::super::services::session_manager::is_shared(owner, session_id).await?;
        #[cfg(not(feature = "grammers-client"))]
        let shared = false;
        if !shared && !reclaim_stale_session_lock(owner, session_id).await? {
            return Err(laravel::abort_with(
                409,
                "Telegram connection is currently busy in another process.",
            ));
        }
    }
    let created = creator
        .create_destination(owner, session_id, clean_kind, clean_title, clean_about)
        .await
        .map_err(|err| {
            let mapped = map_auth_error(err);
            if let Some(session_err) = mapped.downcast_ref::<registry::SessionError>() {
                match session_err {
                    registry::SessionError::Unavailable => {
                        return laravel::abort_with(409, "Telegram connection is currently busy in another process.");
                    }
                    registry::SessionError::Corrupt => {
                        return laravel::abort_with(409, "Telegram session data is invalid; please reconnect.");
                    }
                    _ => {}
                }
            }
            mapped
        })?;

    let dest_kind = created.destination_kind.clone();
    let chat_id = created.chat_id;
    let dest_title = created.title.clone();
    let bind = dto.bind_as_destination;

    let drive_id = db::transaction(async |_| {
        if dest_kind == "channel" {
            let limits = identity::effective_limits(owner).await?;
            if count_user_channel_drives(owner).await? >= i64::from(limits.max_channel_drives) {
                return Err(laravel::abort_with(
                    409,
                    "Dedicated channel limit reached for your plan.",
                ));
            }
        }
        if bind {
            let updated = db::query!(
                "UPDATE telegram_sessions
                 SET destination_kind={dest_kind}, destination_chat_id={chat_id},
                     destination_title={dest_title}, updated_at=clock_timestamp()
                 WHERE id={session_id} AND user_id={owner} AND state='authorized' AND invalid_session_at IS NULL"
            )
            .update()
            .await?;
            if updated != 1 {
                return Err(laravel::abort_with(
                    409,
                    "Telegram connection is no longer authorized to bind the destination.",
                ));
            }
        }
        let drive_id = drives::upsert_drive_in_tx(
            owner,
            UpsertDriveParams {
                session_id,
                label: dest_title.clone(),
                dest_kind: dest_kind.clone(),
                dest_chat_id: Some(chat_id),
                dest_title: Some(dest_title.clone()),
                quota_bytes: None,
                max_upload_bytes: None,
                make_default: bind,
            },
        )
        .await?;
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_destination_created",
            "Telegram storage channel or group created automatically",
            json!({
                "session_id": session_id,
                "drive_id": drive_id,
                "destination_kind": created.destination_kind,
                "destination_chat_id": created.chat_id,
                "bound": bind,
            }),
        )
        .await?;
        Ok(drive_id)
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    let connection = load_connection_item(owner, session_id).await?;
    let drive = drives::load_drive_item(owner, drive_id).await.ok();
    Ok(CreateTelegramDestinationResult {
        destination: CreatedTelegramDestination {
            destination_kind: created.destination_kind,
            chat_id: created.chat_id.to_string(),
            bare_id: created.bare_id.to_string(),
            title: created.title,
            bound: bind,
        },
        connection,
        drive,
    })
}

pub async fn delete_connection(actor: &User, session_id: i64) -> laravel::Result<()> {
    delete_connection_with_options(actor, session_id, false).await
}

pub async fn delete_connection_with_options(
    actor: &User,
    session_id: i64,
    purge_synced_index: bool,
) -> laravel::Result<()> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT state, owner_token IS NOT NULL AS in_use
             FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let state: String = row.try_get("state")?;
        let in_use: bool = row.try_get("in_use")?;
        if state != "invalidated" {
            return Err(laravel::abort_with(
                409,
                "Disconnect this Telegram connection before deleting it.",
            ));
        }
        if in_use && !reclaim_stale_session_lock(owner, session_id).await? {
            return Err(laravel::abort_with(
                409,
                "Telegram connection is currently busy in another process.",
            ));
        }

        let has_managed = db::query!(
            "SELECT EXISTS(
                SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id}
                UNION ALL
                SELECT 1 FROM managed_telegram_drives WHERE service_session_id={session_id}
                UNION ALL
                SELECT 1 FROM managed_telegram_uploads WHERE session_id={session_id}
            )"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if has_managed {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a Telegram connection registered for Managed Telegram storage.",
            ));
        }

        let has_bindings =
            db::query!("SELECT EXISTS(SELECT 1 FROM telegram_upload_bindings WHERE session_id={session_id})")
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
        if has_bindings {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a disconnected connection that still has uploaded file bindings. Reconnect it instead.",
            ));
        }

        let has_receipts =
            db::query!("SELECT EXISTS(SELECT 1 FROM telegram_session_recovery_receipts WHERE session_id={session_id})")
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
        if has_receipts {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a disconnected connection with crash-recovery audit receipts. Reconnect it instead.",
            ));
        }

        let has_vault = db::query!(
            "SELECT EXISTS(SELECT 1 FROM protection_vault_envelopes WHERE connection_id={session_id} AND user_id={owner})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if has_vault {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a connection that still has protected vault envelopes. Transfer its data first.",
            ));
        }

        let has_docs = db::query!(
            "SELECT EXISTS(SELECT 1 FROM telegram_chat_documents WHERE session_id={session_id} AND user_id={owner})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if has_docs && !purge_synced_index {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a connection that still has indexed Telegram files. Transfer its data to your active connection first.",
            ));
        }

        let has_media_chats = db::query!(
            "SELECT EXISTS(SELECT 1 FROM media_chats WHERE session_id={session_id} AND user_id={owner})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if has_media_chats && !purge_synced_index {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a connection linked to music chats. Transfer its data to your active connection first.",
            ));
        }

        let service_id = laravel::config()
            .section::<crate::config::TelegramSystemMessaging>()
            .admin_session_id;
        let has_system_messaging = service_id == session_id
            || db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM app_telegram_messaging_settings WHERE admin_telegram_session_id={session_id}
                    UNION ALL SELECT 1 FROM telegram_system_messages WHERE admin_telegram_session_id={session_id}
                )"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if has_system_messaging {
            return Err(laravel::abort_with(
                409,
                "Cannot delete a connection used for system messaging.",
            ));
        }

        db::query!("DELETE FROM telegram_sessions WHERE id={session_id} AND user_id={owner}")
            .delete()
            .await?;
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_deleted",
            "Disconnected Telegram storage connection deleted",
            json!({ "session_id": session_id, "purge_synced_index": purge_synced_index }),
        )
        .await?;
        Ok(())
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(())
}

// Losing the in-memory challenge alone is not proof that its process stopped.
// The original kernel lock must be free and still match this pending lease.
#[cfg(feature = "grammers-client")]
async fn interrupted_login_wait(owner: i64, session_id: i64) -> Option<i32> {
    let spool = laravel::config().section::<crate::config::SpoolStorage>().open().ok()?;
    spool.retirement_root_matches().await.ok()?;
    let guard = spool.lock_session(owner, session_id, false).ok()?;
    let identity = guard.identity.as_str();
    db::query!(
        "SELECT LEAST(90,GREATEST(1,CEIL(EXTRACT(EPOCH FROM
            (last_heartbeat_at + interval '90 seconds' - clock_timestamp())))))::integer
         FROM telegram_sessions WHERE user_id={owner} AND id={session_id}
           AND state='pending' AND owner_token IS NOT NULL AND owner_guard_identity={identity}
           AND last_heartbeat_at > clock_timestamp() - interval '90 seconds'"
    )
    .scalar::<i32>()
    .await
    .ok()
    .flatten()
}

async fn require_pending_auth_session(
    owner: i64,
    session_id: i64,
    expected_kind: &str,
    active_challenge_id: Option<&str>,
) -> laravel::Result<()> {
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let row = db::query!(
        "SELECT kind, state, owner_token IS NOT NULL AS in_use, invalid_session_at IS NOT NULL AS invalid
         FROM telegram_sessions WHERE id={session_id} AND user_id={owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let kind: String = row.try_get("kind")?;
    let state: String = row.try_get("state")?;
    let in_use: bool = row.try_get("in_use")?;
    let invalid: bool = row.try_get("invalid")?;
    if kind != expected_kind {
        return Err(laravel::abort_with(
            422,
            format!("This connection requires a {kind} authorization flow."),
        ));
    }
    if state != "pending" || invalid {
        return Err(laravel::abort_with(
            409,
            "Only pending Telegram connections can be authorized.",
        ));
    }
    let held_by_current_challenge =
        active_challenge_id.is_some_and(|cid| browser_auth::has_active_challenge(owner, session_id, cid));
    if in_use && !held_by_current_challenge && !reclaim_stale_session_lock(owner, session_id).await? {
        #[cfg(feature = "grammers-client")]
        if let Some(seconds) = interrupted_login_wait(owner, session_id).await {
            return Err(laravel::abort_with(
                if active_challenge_id.is_some() { 410 } else { 409 },
                "Telegram sign-in was interrupted. Restart sign-in on this connection after the recovery wait.",
            )
            .with_header("Retry-After", seconds.to_string())
            .with_header("X-Roxi-Telegram-Login", "interrupted")
            .with_header("Cache-Control", "private, no-store"));
        }
        return Err(laravel::abort_with(
            409,
            "Telegram connection is currently busy in another process.",
        ));
    }
    Ok(())
}

async fn record_auth_outcome(owner: i64, session_id: i64, step: &BrowserAuthStep) -> laravel::Result<()> {
    if step.status == "authorized" {
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_authorized",
            "Telegram storage connection authorized via browser",
            json!({ "session_id": session_id, "account_id": step.account_id }),
        )
        .await?;
        events::record(
            owner,
            session_id,
            "auth_succeeded",
            "info",
            None,
            "Telegram account signed in successfully.",
            json!({}),
        )
        .await;
        crate::observability::cache::invalidate_storage_capabilities(owner).await;
    }
    Ok(())
}

fn format_telegram_actor(account_id: i64, name: Option<&str>, username: Option<&str>) -> String {
    match (name.filter(|s| !s.is_empty()), username.filter(|s| !s.is_empty())) {
        (Some(n), Some(u)) => format!("{n} (@{u}, ID {account_id})"),
        (Some(n), None) => format!("{n} (ID {account_id})"),
        (None, Some(u)) => format!("@{u} (ID {account_id})"),
        (None, None) => format!("ID {account_id}"),
    }
}

async fn record_auth_failure(owner: i64, session_id: i64, method: &str, err: &laravel::Error) {
    let mut metadata = json!({ "method": method });
    let (reason_code, summary) = if err.downcast_ref::<DcMigrationRequired>().is_some()
        || matches!(
            err.downcast_ref::<registry::SessionError>(),
            Some(registry::SessionError::DcMigration)
        ) {
        (
            "dc_migration",
            "Sign-in requires a Telegram data center change.".to_owned(),
        )
    } else if let Some(session_err) = err.downcast_ref::<registry::SessionError>() {
        match session_err {
            registry::SessionError::Identity => (
                "identity_mismatch",
                "Sign-in rejected because the Telegram account did not match.".to_owned(),
            ),
            registry::SessionError::IdentityMismatch {
                expected_id, actual_id, ..
            } => {
                metadata = json!({
                    "method": method,
                    "expected_account_id": expected_id.to_string(),
                    "actual_account_id": actual_id.to_string(),
                });
                (
                    "identity_mismatch",
                    format!("Sign-in rejected: authenticated Telegram ID {actual_id}, expected {expected_id}."),
                )
            }
            registry::SessionError::AccountAlreadyLinked => (
                "account_already_linked",
                "Sign-in rejected because this Telegram account is already linked elsewhere.".to_owned(),
            ),
            registry::SessionError::AccountAlreadyLinkedTo {
                account_id,
                own_connection,
                ..
            } => {
                let scope = if own_connection.is_some() {
                    "own_connection"
                } else {
                    "unknown"
                };
                metadata = json!({
                    "method": method,
                    "actual_account_id": account_id.to_string(),
                    "conflict_scope": scope,
                });
                (
                    "account_already_linked",
                    "Sign-in rejected because this Telegram account is already linked elsewhere.".to_owned(),
                )
            }
            registry::SessionError::ProxyBeforeDispatch => (
                "proxy_failed",
                "Could not reach Telegram through the assigned proxy route.".to_owned(),
            ),
            registry::SessionError::Remote => (
                "remote_timeout",
                "Telegram did not respond in time during sign-in.".to_owned(),
            ),
            _ => ("auth_failed", "Telegram sign-in failed.".to_owned()),
        }
    } else {
        match err.status().as_u16() {
            409 => (
                "conflict",
                "Telegram sign-in was blocked by a connection conflict.".to_owned(),
            ),
            502 => (
                "proxy_failed",
                "Could not reach Telegram through the assigned proxy route.".to_owned(),
            ),
            504 => (
                "remote_timeout",
                "Telegram did not respond in time during sign-in.".to_owned(),
            ),
            _ => ("auth_failed", "Telegram sign-in failed.".to_owned()),
        }
    };
    events::record(
        owner,
        session_id,
        "auth_failed",
        "error",
        Some(reason_code),
        &summary,
        metadata,
    )
    .await;
}

fn map_auth_error(err: laravel::Error) -> laravel::Error {
    if err.downcast_ref::<DcMigrationRequired>().is_some()
        || matches!(
            err.downcast_ref::<registry::SessionError>(),
            Some(registry::SessionError::DcMigration)
        )
    {
        return laravel::abort_with(
            409,
            "Telegram sign-in needs a data center change. Retry sign-in on this connection. If it happens again, contact the administrator.",
        );
    }
    if let Some(session_err) = err.downcast_ref::<registry::SessionError>() {
        match session_err {
            registry::SessionError::Identity => {
                return laravel::abort_with(
                    409,
                    "This connection belongs to a different Telegram account. Sign in with the original account or choose Change account.",
                );
            }
            registry::SessionError::IdentityMismatch {
                expected_id,
                actual_id,
                actual_name,
                actual_username,
            } => {
                let actor = format_telegram_actor(*actual_id, actual_name.as_deref(), actual_username.as_deref());
                return laravel::abort_with(
                    409,
                    format!(
                        "You signed in with Telegram account {actor}, but this connection belongs to Telegram ID {expected_id}. Sign in with ID {expected_id} or create a separate connection."
                    ),
                );
            }
            registry::SessionError::AccountAlreadyLinked => {
                return laravel::abort_with(
                    409,
                    "This Telegram account is already linked to another active connection on your account. Disconnect the other connection first.",
                );
            }
            registry::SessionError::AccountAlreadyLinkedTo {
                account_id,
                actual_name,
                actual_username,
                own_connection: Some((other_id, other_label)),
            } => {
                let actor = format_telegram_actor(*account_id, actual_name.as_deref(), actual_username.as_deref());
                return laravel::abort_with(
                    409,
                    format!(
                        "Telegram account {actor} is already active on your connection \"{other_label}\" (#{other_id}). Use that connection or disconnect it first."
                    ),
                );
            }
            registry::SessionError::AccountAlreadyLinkedTo {
                account_id,
                actual_name,
                actual_username,
                own_connection: None,
            } => {
                let actor = format_telegram_actor(*account_id, actual_name.as_deref(), actual_username.as_deref());
                return laravel::abort_with(
                    409,
                    format!(
                        "Telegram account {actor} is already linked to another active connection on your account. Disconnect the other connection first."
                    ),
                );
            }
            registry::SessionError::ProxyBeforeDispatch => {
                return laravel::abort_with(
                    502,
                    "Could not connect to Telegram through the assigned proxy route. Check proxy diagnostics and try again.",
                );
            }
            registry::SessionError::Remote => {
                return laravel::abort_with(
                    504,
                    "Telegram did not respond in time over the assigned route. Check proxy diagnostics and try again.",
                );
            }
            _ => {}
        }
    }
    err
}

pub async fn start_phone_auth(
    actor: &User,
    session_id: i64,
    phone: String,
    confirmed: Option<i64>,
) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "personal", None).await?;
    let intent = confirmed.map_or(PhoneLoginIntent::SignIn, PhoneLoginIntent::ConfirmOriginal);
    let step = match browser_auth::start_phone_login(owner, session_id, phone, intent).await {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, "phone", &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn submit_phone_code(
    actor: &User,
    session_id: i64,
    challenge_id: String,
    code: String,
) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "personal", Some(&challenge_id)).await?;
    let step = match browser_auth::submit_code(owner, session_id, &challenge_id, code).await {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, "code", &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn submit_2fa_password(
    actor: &User,
    session_id: i64,
    challenge_id: String,
    password: Vec<u8>,
) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "personal", Some(&challenge_id)).await?;
    let step = match browser_auth::submit_password(owner, session_id, &challenge_id, password).await {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, "password", &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn start_qr_auth(actor: &User, session_id: i64) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "personal", None).await?;
    let step = match browser_auth::start_qr_login(owner, session_id, None).await {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, "qr", &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn start_account_change(
    actor: &User,
    session_id: i64,
    previous: i64,
    phone: Option<String>,
) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "personal", None).await?;
    let method = if phone.is_some() { "change_phone" } else { "change_qr" };
    let res = match phone {
        Some(phone) => {
            browser_auth::start_phone_login(owner, session_id, phone, PhoneLoginIntent::ChangeAccount(previous)).await
        }
        None => {
            super::account_login::require_replaceable(owner, session_id, previous).await?;
            browser_auth::start_qr_login(owner, session_id, Some(previous)).await
        }
    };
    let step = match res {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, method, &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn poll_qr_auth(actor: &User, session_id: i64, challenge_id: String) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "personal", Some(&challenge_id)).await?;
    let step = match browser_auth::poll_qr_login(owner, session_id, &challenge_id).await {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, "qr_poll", &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn sign_in_bot(actor: &User, session_id: i64, bot_token: String) -> laravel::Result<BrowserAuthStep> {
    let owner = require_verified_owner(actor).await?;
    require_pending_auth_session(owner, session_id, "bot", None).await?;
    let step = match browser_auth::sign_in_bot(owner, session_id, bot_token).await {
        Ok(step) => step,
        Err(err) => {
            record_auth_failure(owner, session_id, "bot", &err).await;
            return Err(map_auth_error(err));
        }
    };
    record_auth_outcome(owner, session_id, &step).await?;
    Ok(step)
}

pub async fn cancel_auth(actor: &User, session_id: i64, challenge_id: String) -> laravel::Result<()> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    browser_auth::cancel_challenge(owner, session_id, &challenge_id).await
}

pub async fn create_invite(
    actor: &User,
    session_id: i64,
    dto: CreateInviteDto,
) -> laravel::Result<CreatedTelegramInvite> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let email = dto.invited_email.trim().to_ascii_lowercase();
    if email.len() < 3 || email.len() > 255 || !email.contains('@') {
        return Err(laravel::abort_with(422, "Valid recipient email address is required."));
    }
    if email == actor.email.to_ascii_lowercase() {
        return Err(laravel::abort_with(
            422,
            "Cannot invite yourself to your own connection.",
        ));
    }
    let quota_bytes = validate_positive_opt(dto.quota_bytes, "Invite quota bytes")?;
    let token = random_invite_token()?;
    let token_hash = sha256_hex(&token);

    let invite = db::transaction(async |_| {
        let state =
            db::query!("SELECT state FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE")
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
        if state != "authorized" {
            return Err(laravel::abort_with(
                409,
                "Only authorized Telegram connections can issue invites.",
            ));
        }
        let conflict =
            db::query!("SELECT EXISTS(SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id})")
                .scalar::<bool>()
                .await?;
        if conflict == Some(true) {
            return Err(laravel::abort_with(409, "Managed storage sessions cannot be shared."));
        }

        let row = db::query!(
            "INSERT INTO telegram_connection_invites
             (session_id, owner_user_id, invited_email, token_hash, quota_bytes, expires_at)
             VALUES ({session_id}, {owner}, {email}, {token_hash}, {quota_bytes},
                     clock_timestamp() + make_interval(days => {INVITE_TTL_DAYS}))
             RETURNING id,
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_invite_created",
            "Telegram storage invite issued",
            json!({ "session_id": session_id, "invited_email": email }),
        )
        .await?;

        Ok(TelegramConnectionInviteItem {
            id: row.try_get::<i64>("id")?.to_string(),
            session_id: session_id.to_string(),
            invited_email: email,
            quota_bytes: quota_bytes.map(|b| b.to_string()),
            status: "pending".to_owned(),
            expires_at: row.try_get("expires_at")?,
            created_at: row.try_get("created_at")?,
        })
    })
    .await?;

    Ok(CreatedTelegramInvite {
        invite,
        invite_token: token,
    })
}

pub async fn accept_invite(actor: &User, token: &str) -> laravel::Result<SharedTelegramConnectionItem> {
    let grantee = require_verified_owner(actor).await?;
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(laravel::abort_with(422, "Invite token is required."));
    }
    let token_hash = sha256_hex(trimmed);

    db::transaction(async |_| {
        let inv = db::query!(
            "SELECT i.id, i.session_id, i.owner_user_id, i.invited_email, i.quota_bytes,
                    (i.accepted_at IS NOT NULL) AS is_accepted,
                    (i.revoked_at IS NOT NULL) AS is_revoked,
                    (i.expires_at <= clock_timestamp()) AS expired,
                    s.kind, s.label, s.state, s.destination_kind, s.destination_title, s.verified_home_dc,
                    u.email AS owner_email
             FROM telegram_connection_invites i
             JOIN telegram_sessions s ON s.id = i.session_id
             JOIN users u ON u.id = i.owner_user_id
             WHERE i.token_hash = {token_hash}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Telegram connection invite not found."))?;

        if inv.try_get::<bool>("is_revoked")? || inv.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(409, "Telegram connection invite has expired or been revoked."));
        }
        if inv.try_get::<bool>("is_accepted")? {
            return Err(laravel::abort_with(409, "Telegram connection invite was already used."));
        }
        let invite_id: i64 = inv.try_get("id")?;
        let session_id: i64 = inv.try_get("session_id")?;
        let owner_user_id: i64 = inv.try_get("owner_user_id")?;
        if owner_user_id == grantee {
            return Err(laravel::abort_with(422, "Cannot accept your own connection invite."));
        }
        let invited_email: String = inv.try_get("invited_email")?;
        if !invited_email.eq_ignore_ascii_case(&actor.email) {
            return Err(laravel::abort_with(
                403,
                "Invite email does not match the signed-in verified account.",
            ));
        }
        let state: String = inv.try_get("state")?;
        if state != "authorized" {
            return Err(laravel::abort_with(
                409,
                "Target Telegram connection is no longer authorized.",
            ));
        }
        let _locked_session = db::query!("SELECT id FROM telegram_sessions WHERE id={session_id} FOR UPDATE")
            .select_one().await?.ok_or_else(|| laravel::abort(404))?;
        let managed = db::query!("SELECT EXISTS(SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id})")
            .scalar::<bool>().await?;
        if managed == Some(true) { return Err(laravel::abort_with(409, "Managed storage sessions cannot be shared.")); }
        let quota_bytes: Option<i64> = inv.try_get("quota_bytes")?;

        db::query!(
            "UPDATE telegram_connection_invites
             SET accepted_by_user_id = {grantee}, accepted_at = clock_timestamp()
             WHERE id = {invite_id}"
        )
        .update()
        .await?;

        let grant_id = db::query!(
            "INSERT INTO telegram_connection_grants (session_id, owner_user_id, grantee_user_id, grant_kind, quota_bytes, revoked_at)
             VALUES ({session_id}, {owner_user_id}, {grantee}, 'invite', {quota_bytes}, NULL)
             ON CONFLICT (session_id, grantee_user_id)
             DO UPDATE SET grant_kind = 'invite', quota_bytes = COALESCE(EXCLUDED.quota_bytes, telegram_connection_grants.quota_bytes), revoked_at = NULL
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

        identity::record_audit_event(
            Some(grantee),
            Some(owner_user_id),
            "telegram_connection_invite_accepted",
            "Telegram storage invite accepted",
            json!({ "session_id": session_id, "grant_id": grant_id }),
        )
        .await?;

        Ok(SharedTelegramConnectionItem {
            grant_id: grant_id.to_string(),
            session_id: session_id.to_string(),
            kind: inv.try_get("kind")?,
            label: inv.try_get("label")?,
            owner_email: inv.try_get("owner_email")?,
            grant_kind: "invite".to_owned(),
            destination_kind: inv.try_get("destination_kind")?,
            destination_title: inv.try_get("destination_title")?,
            quota_bytes: quota_bytes.map(|b| b.to_string()),
            home_dc: inv.try_get("verified_home_dc")?,
        })
    })
    .await
}

pub async fn revoke_invite(actor: &User, invite_id: i64) -> laravel::Result<()> {
    let owner = require_verified_owner(actor).await?;
    if invite_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid invite identifier."));
    }
    let changed = db::query!(
        "UPDATE telegram_connection_invites
         SET revoked_at = clock_timestamp()
         WHERE id = {invite_id} AND owner_user_id = {owner} AND revoked_at IS NULL AND accepted_at IS NULL"
    )
    .update()
    .await?;
    if changed != 1 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub async fn grant_shared_access(
    actor: &User,
    session_id: i64,
    grantee_email: &str,
    quota_bytes: Option<i64>,
) -> laravel::Result<TelegramConnectionGrantItem> {
    let owner = require_verified_owner(actor).await?;
    if !identity::is_administrator(actor).await? {
        return Err(laravel::abort_with(
            403,
            "Only administrators may grant shared Roxi storage access.",
        ));
    }
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let email = grantee_email.trim().to_ascii_lowercase();
    if email.len() < 3 || email.len() > 255 || !email.contains('@') {
        return Err(laravel::abort_with(422, "Valid recipient email address is required."));
    }
    let quota_bytes = validate_positive_opt(quota_bytes, "Grant quota bytes")?;

    db::transaction(async |_| {
        let sess = db::query!(
            "SELECT state, shared_enabled FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let state: String = sess.try_get("state")?;
        let shared_enabled: bool = sess.try_get("shared_enabled")?;
        let managed = db::query!("SELECT EXISTS(SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id})")
            .scalar::<bool>().await?;
        if managed == Some(true) { return Err(laravel::abort_with(409, "Managed storage sessions cannot be shared.")); }
        if state != "authorized" || !shared_enabled {
            return Err(laravel::abort_with(
                409,
                "Enable shared storage on this authorized connection first.",
            ));
        }

        let target = db::query!(
            "SELECT id, email, email_verified_at IS NOT NULL AS verified
             FROM users WHERE lower(email) = {email} AND suspended_at IS NULL LIMIT 1"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Target user not found."))?;
        let grantee_id: i64 = target.try_get("id")?;
        let verified: bool = target.try_get("verified")?;
        if !verified {
            return Err(laravel::abort_with(422, "Recipient user must have a verified email."));
        }
        if grantee_id == owner {
            return Err(laravel::abort_with(422, "Cannot share a connection with yourself."));
        }
        let target_email: String = target.try_get("email")?;

        let row = db::query!(
            "INSERT INTO telegram_connection_grants (session_id, owner_user_id, grantee_user_id, grant_kind, quota_bytes, revoked_at)
             VALUES ({session_id}, {owner}, {grantee_id}, 'shared', {quota_bytes}, NULL)
             ON CONFLICT (session_id, grantee_user_id)
             DO UPDATE SET grant_kind = 'shared', quota_bytes = EXCLUDED.quota_bytes, revoked_at = NULL
             RETURNING id, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

        let grant_id: i64 = row.try_get("id")?;
        identity::record_audit_event(
            Some(owner),
            Some(grantee_id),
            "telegram_connection_shared_granted",
            "Shared Telegram storage access granted",
            json!({ "session_id": session_id, "grant_id": grant_id }),
        )
        .await?;

        Ok(TelegramConnectionGrantItem {
            id: grant_id.to_string(),
            session_id: session_id.to_string(),
            grantee_user_id: grantee_id.to_string(),
            grantee_email: target_email,
            grant_kind: "shared".to_owned(),
            quota_bytes: quota_bytes.map(|b| b.to_string()),
            created_at: row.try_get("created_at")?,
        })
    })
    .await
}

pub async fn revoke_grant(actor: &User, grant_id: i64) -> laravel::Result<()> {
    let owner = require_verified_owner(actor).await?;
    if grant_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid grant identifier."));
    }
    let changed = db::query!(
        "UPDATE telegram_connection_grants
         SET revoked_at = clock_timestamp()
         WHERE id = {grant_id} AND (owner_user_id = {owner} OR grantee_user_id = {owner}) AND revoked_at IS NULL"
    )
    .update()
    .await?;
    if changed != 1 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub async fn reset_circuit(actor: &User, session_id: i64) -> laravel::Result<TelegramConnectionItem> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    if let Err(err) =
        crate::domains::telegram::circuit::manual_reset(owner, session_id, owner, Some("account_settings")).await
    {
        if err
            .downcast_ref::<crate::domains::telegram::provider::ProviderError>()
            .is_some()
        {
            return Err(laravel::abort(404));
        }
        return Err(err);
    }
    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_connection_item(owner, session_id).await
}

pub async fn release_session_lock(actor: &User, session_id: i64) -> laravel::Result<TelegramConnectionItem> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    retire_shared_sender(owner, session_id).await?;
    browser_auth::cancel_session_challenges(owner, session_id).await?;

    db::transaction(async |_| {
        let state = db::query!(
            "SELECT state, owner_token IS NOT NULL AND owner_guard_identity IS NOT NULL AS guarded
             FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        if state.try_get::<String>("state")? == "authorized" && state.try_get::<bool>("guarded")? {
            if !reclaim_stale_session_lock(owner, session_id).await? {
                return Err(laravel::abort_with(
                    409,
                    "Telegram connection is currently busy in another process.",
                ));
            }
        } else {
            db::query!(
                "UPDATE telegram_sessions
                 SET state=CASE WHEN invalid_session_at IS NOT NULL THEN 'invalidated' ELSE state END,
                     encrypted_snapshot=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE encrypted_snapshot END,
                     verified_home_dc=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE verified_home_dc END,
                     owner_token=NULL, owner_guard_identity=NULL, route_mode=NULL, active_proxy_ids=NULL, acquired_at=NULL, last_heartbeat_at=NULL,
                     fence=fence+1, updated_at=clock_timestamp()
                 WHERE id={session_id} AND user_id={owner}"
            )
            .update()
            .await?;
        }
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_session_lock_released",
            "Telegram session lock manually released",
            json!({ "session_id": session_id }),
        )
        .await?;
        events::record(
            owner,
            session_id,
            "lock_released",
            "warning",
            Some("manual_release"),
            "Session lock was manually released.",
            json!({}),
        )
        .await;
        Ok(())
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_connection_item(owner, session_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::testing::prelude::*;

    #[test]
    fn login_redirect_errors_explain_recovery_without_exposing_internal_state() {
        for error in [
            DcMigrationRequired { target: Some(4) }.into(),
            DcMigrationRequired { target: None }.into(),
            registry::SessionError::DcMigration.into(),
        ] {
            let mapped = map_auth_error(error);
            assert_eq!(mapped.status().as_u16(), 409);
            assert!(mapped.to_string().contains("Retry sign-in on this connection"));
            assert!(!mapped.to_string().contains("Some("));
        }
    }

    fn test_app() -> laravel::Application {
        // An in-use fixture must never query the development Telegram supervisor.
        use std::os::unix::fs::PermissionsExt;
        let spool = tempfile::tempdir().expect("isolated connection test spool");
        std::fs::set_permissions(spool.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        crate::testing::configure()
            .with_env("ROXIFILE_SPOOL_PATH", spool.path().to_str().unwrap())
            .with_config(move |config, _| {
                config.set(spool);
            })
            .create()
    }

    #[cfg(feature = "grammers-client")]
    #[laravel::test(app = test_app)]
    async fn interrupted_sign_in_preserves_the_connection_until_guarded_recovery(
        app: Application,
    ) -> laravel::Result<()> {
        use crate::domains::telegram::session::PostgresSession;
        let user = User::factory().create().await?;
        let owner = i64::try_from(user.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let held = PostgresSession::open_guarded(owner, id, &spool).await?;
        let path = format!("/account/telegram-connections/{id}/auth/code");
        let payload = json!({"challenge_id":"rxtg_auth_abandoned", "code":"12345"});
        let busy = app.post(&path).acting_as(&user).json(payload.clone()).await;
        busy.assert_status(409);
        assert!(busy.header("x-roxi-telegram-login").is_none());
        let before = registry::info(owner, id).await?;
        drop(held);
        let lost = app.post(&path).acting_as(&user).json(payload.clone()).await;
        lost.assert_status(410)
            .assert_header("x-roxi-telegram-login", "interrupted");
        assert!((1..=90).contains(&lost.header("retry-after").unwrap().parse::<u32>()?));
        assert_eq!(registry::info(owner, id).await?, before);
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        app.post(&path).acting_as(&user).json(payload).await.assert_status(410);
        let recovered = registry::info(owner, id).await?;
        assert!(!recovered.owned);
        assert_eq!(recovered.state, registry::SessionState::Pending);
        assert_eq!(recovered.fence, before.fence + 1);
        require_pending_auth_session(owner, id, "personal", None).await?;
        PostgresSession::open_guarded(owner, id, &spool).await?.close().await?;
        Ok(())
    }

    #[laravel::test(app = test_app)]
    async fn active_challenge_allows_in_use_session_for_code_password_and_qr_poll(
        _app: Application,
    ) -> laravel::Result<()> {
        let user = User::factory().create().await?;
        let owner = i64::try_from(user.id)?;
        let item = create_connection(
            &user,
            CreateTelegramConnectionDto {
                kind: "personal".to_owned(),
                label: "Phone Auth".to_owned(),
                destination_kind: "saved_messages".to_owned(),
                destination_chat_id: None,
                destination_title: None,
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: true,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let session_id: i64 = item.id.parse().unwrap();

        db::query!(
            "UPDATE telegram_sessions
             SET owner_token=gen_random_uuid(), fence=fence+1, acquired_at=clock_timestamp()
             WHERE id={session_id} AND user_id={owner}"
        )
        .update()
        .await?;

        // Starting a brand-new flow or using an unknown challenge ID while in_use is still blocked with 409.
        let err = start_phone_auth(&user, session_id, "+989121234567".to_owned(), None)
            .await
            .unwrap_err();
        assert_eq!(err.status().as_u16(), 409);

        let err = submit_phone_code(&user, session_id, "rxtg_auth_other".to_owned(), "12345".to_owned())
            .await
            .unwrap_err();
        assert_eq!(err.status().as_u16(), 409);

        #[cfg(feature = "grammers-client")]
        {
            use crate::domains::telegram::services::runtime::{AuthOutcome, QrLoginOutcome};
            use tokio::sync::mpsc;

            let cid = "rxtg_auth_test_active_1";
            let (tx, mut rx) = mpsc::channel(4);
            browser_auth::insert_test_challenge(owner, session_id, cid, tx);

            let worker = tokio::spawn(async move {
                while let Some(cmd) = rx.recv().await {
                    match cmd {
                        browser_auth::AuthCommand::SubmitCode { reply, .. } => {
                            let _ = reply.send(Ok(AuthOutcome::PasswordRequired));
                        }
                        browser_auth::AuthCommand::SubmitPassword { reply, .. } => {
                            let _ = reply.send(Ok(AuthOutcome::Authorized(991122)));
                        }
                        browser_auth::AuthCommand::PollQr { reply } => {
                            let _ = reply.send(Ok(QrLoginOutcome::PasswordRequired));
                        }
                        browser_auth::AuthCommand::Cancel { reply } => {
                            let _ = reply.send(());
                            break;
                        }
                    }
                }
            });

            let code_step = submit_phone_code(&user, session_id, cid.to_owned(), "12345".to_owned()).await?;
            assert_eq!(code_step.status, "password_required");

            let qr_step = poll_qr_auth(&user, session_id, cid.to_owned()).await?;
            assert_eq!(qr_step.status, "password_required");

            let pw_step = submit_2fa_password(&user, session_id, cid.to_owned(), b"secret".to_vec()).await?;
            assert_eq!(pw_step.status, "authorized");
            assert_eq!(pw_step.account_id.as_deref(), Some("991122"));

            browser_auth::remove_test_challenge(cid);
            drop(worker);
        }

        Ok(())
    }

    struct FakeDestinationCreator {
        destination_kind: &'static str,
        chat_id: i64,
        bare_id: i64,
    }

    impl TelegramDestinationCreator for FakeDestinationCreator {
        async fn create_destination(
            &self,
            _owner: i64,
            _session_id: i64,
            destination_kind: &str,
            title: &str,
            _about: &str,
        ) -> Result<crate::domains::telegram::services::discovery::CreatedRemoteDestination, laravel::Error> {
            assert_eq!(destination_kind, self.destination_kind);
            Ok(
                crate::domains::telegram::services::discovery::CreatedRemoteDestination {
                    destination_kind: destination_kind.to_owned(),
                    chat_id: self.chat_id,
                    bare_id: self.bare_id,
                    title: title.to_owned(),
                },
            )
        }
    }

    #[laravel::test(app = test_app)]
    async fn create_destination_validates_state_binds_destination_and_records_audit(
        _app: Application,
    ) -> laravel::Result<()> {
        let user = User::factory().create().await?;
        let owner = i64::try_from(user.id)?;

        let personal = create_connection(
            &user,
            CreateTelegramConnectionDto {
                kind: "personal".to_owned(),
                label: "Personal Drive".to_owned(),
                destination_kind: "saved_messages".to_owned(),
                destination_chat_id: None,
                destination_title: None,
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: true,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let personal_id: i64 = personal.id.parse().unwrap();

        let bot = create_connection(
            &user,
            CreateTelegramConnectionDto {
                kind: "bot".to_owned(),
                label: "Bot Drive".to_owned(),
                destination_kind: "channel".to_owned(),
                destination_chat_id: Some(-100111222333),
                destination_title: Some("Existing".to_owned()),
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: false,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let bot_id: i64 = bot.id.parse().unwrap();

        let channel_creator = FakeDestinationCreator {
            destination_kind: "channel",
            chat_id: -100777888999,
            bare_id: 777888999,
        };

        // Pending personal session -> 409.
        let err = create_destination_with_creator(
            &user,
            personal_id,
            CreateTelegramDestinationDto {
                destination_kind: "channel".to_owned(),
                title: "My Cloud".to_owned(),
                about: "".to_owned(),
                bind_as_destination: true,
            },
            &channel_creator,
        )
        .await
        .unwrap_err();
        assert_eq!(err.status().as_u16(), 409);

        // Authorize both sessions synthetically with distinct Telegram account IDs.
        db::query!(
            "UPDATE telegram_sessions
             SET state='authorized', telegram_account_id=123456, verified_home_dc=2, encrypted_snapshot='fixture'
             WHERE id={personal_id} AND user_id={owner}"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE telegram_sessions
             SET state='authorized', telegram_account_id=123457, verified_home_dc=2, encrypted_snapshot='fixture'
             WHERE id={bot_id} AND user_id={owner}"
        )
        .update()
        .await?;

        // Bot connection cannot auto-create channel/group -> 422.
        let err = create_destination_with_creator(
            &user,
            bot_id,
            CreateTelegramDestinationDto {
                destination_kind: "channel".to_owned(),
                title: "Bot Cloud".to_owned(),
                about: "".to_owned(),
                bind_as_destination: true,
            },
            &channel_creator,
        )
        .await
        .unwrap_err();
        assert_eq!(err.status().as_u16(), 422);

        // In-use session -> 409.
        db::query!(
            "UPDATE telegram_sessions SET owner_token=gen_random_uuid(), fence=fence+1, acquired_at=clock_timestamp() WHERE id={personal_id}"
        )
        .update()
        .await?;
        let err = create_destination_with_creator(
            &user,
            personal_id,
            CreateTelegramDestinationDto {
                destination_kind: "channel".to_owned(),
                title: "Busy Cloud".to_owned(),
                about: "".to_owned(),
                bind_as_destination: true,
            },
            &channel_creator,
        )
        .await
        .unwrap_err();
        assert_eq!(err.status().as_u16(), 409);
        db::query!("UPDATE telegram_sessions SET owner_token=NULL, acquired_at=NULL WHERE id={personal_id}")
            .update()
            .await?;

        // Auto-create and bind channel.
        let res = create_destination_with_creator(
            &user,
            personal_id,
            CreateTelegramDestinationDto {
                destination_kind: "channel".to_owned(),
                title: "My Cloud Archive".to_owned(),
                about: "Private RoxiFile storage".to_owned(),
                bind_as_destination: true,
            },
            &channel_creator,
        )
        .await?;
        assert_eq!(res.destination.destination_kind, "channel");
        assert_eq!(res.destination.chat_id, "-100777888999");
        assert_eq!(res.destination.bare_id, "777888999");
        assert_eq!(res.destination.title, "My Cloud Archive");
        assert!(res.destination.bound);
        assert_eq!(res.connection.destination_kind, "channel");
        assert_eq!(res.connection.destination_chat_id.as_deref(), Some("-100777888999"));
        assert_eq!(res.connection.destination_title.as_deref(), Some("My Cloud Archive"));

        // Auto-create group without rebinding preserves the existing channel binding.
        let group_creator = FakeDestinationCreator {
            destination_kind: "group",
            chat_id: -100444555666,
            bare_id: 444555666,
        };
        let res2 = create_destination_with_creator(
            &user,
            personal_id,
            CreateTelegramDestinationDto {
                destination_kind: "group".to_owned(),
                title: "Extra Group".to_owned(),
                about: "".to_owned(),
                bind_as_destination: false,
            },
            &group_creator,
        )
        .await?;
        assert!(!res2.destination.bound);
        assert_eq!(res2.destination.chat_id, "-100444555666");
        assert_eq!(res2.connection.destination_kind, "channel");
        assert_eq!(res2.connection.destination_chat_id.as_deref(), Some("-100777888999"));

        let audits = db::query!(
            "SELECT count(*) FROM account_security_audit_logs
             WHERE target_user_id={owner} AND event_type='telegram_destination_created'"
        )
        .scalar::<i64>()
        .await?;
        assert_eq!(audits, Some(2));

        Ok(())
    }

    #[laravel::test(app = test_app)]
    async fn duplicate_telegram_account_authorization_maps_to_conflict(_app: Application) -> laravel::Result<()> {
        let first_owner = User::factory().create().await?;
        let second_owner = User::factory().create().await?;
        let first_id = i64::try_from(first_owner.id)?;
        let second_id = i64::try_from(second_owner.id)?;

        let existing = create_connection(
            &first_owner,
            CreateTelegramConnectionDto {
                kind: "personal".to_owned(),
                label: "First".to_owned(),
                destination_kind: "saved_messages".to_owned(),
                destination_chat_id: None,
                destination_title: None,
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: true,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let existing_id: i64 = existing.id.parse().unwrap();
        db::query!(
            "UPDATE telegram_sessions
             SET state='authorized', telegram_account_id=99112233, verified_home_dc=2, encrypted_snapshot='fixture'
             WHERE id={existing_id} AND user_id={first_id}"
        )
        .update()
        .await?;

        let challenger = create_connection(
            &second_owner,
            CreateTelegramConnectionDto {
                kind: "personal".to_owned(),
                label: "Second".to_owned(),
                destination_kind: "saved_messages".to_owned(),
                destination_chat_id: None,
                destination_title: None,
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: true,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let challenger_id: i64 = challenger.id.parse().unwrap();

        let lease = registry::acquire(second_id, challenger_id).await?;
        registry::save(&lease, &"snap".to_owned()).await?;
        // A different Roxi user can independently authorize the same Telegram account.
        registry::authorize(&lease, 99112233, false, 2).await?;
        registry::release(&lease).await?;

        // Same owner attempting a second active session with the same Telegram account must fail.
        let own_duplicate = create_connection(
            &first_owner,
            CreateTelegramConnectionDto {
                kind: "personal".to_owned(),
                label: "Duplicate".to_owned(),
                destination_kind: "saved_messages".to_owned(),
                destination_chat_id: None,
                destination_title: None,
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: false,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let own_dup_id: i64 = own_duplicate.id.parse().unwrap();
        let dup_lease = registry::acquire(first_id, own_dup_id).await?;
        registry::save(&dup_lease, &"snap".to_owned()).await?;
        let err = registry::authorize_verified_with_profile(
            &dup_lease,
            99112233,
            false,
            2,
            registry::VerifiedAccountProfile {
                display_name: Some("Morteza"),
                username: Some("m_jamasb"),
                phone: None,
            },
            None,
        )
        .await
        .expect_err("same-owner duplicate telegram account must fail");
        registry::release(&dup_lease).await?;

        assert!(err.downcast_ref::<registry::SessionError>().is_some_and(|e| matches!(
            e,
            registry::SessionError::AccountAlreadyLinkedTo {
                own_connection: Some((id, label)),
                ..
            } if *id == existing_id && label == "First"
        )));
        let mapped = map_auth_error(err);
        assert_eq!(mapped.status().as_u16(), 409);
        let message = mapped.to_string();
        assert!(
            message.contains(&format!("\"First\" (#{existing_id})")),
            "got: {message}"
        );
        assert!(message.contains("Morteza (@m_jamasb, ID 99112233)"), "got: {message}");

        Ok(())
    }

    #[laravel::test(app = test_app)]
    async fn identity_mismatch_reports_exact_actual_and_expected_accounts(_app: Application) -> laravel::Result<()> {
        let owner = User::factory().create().await?;
        let owner_id = i64::try_from(owner.id)?;

        let pending = create_connection(
            &owner,
            CreateTelegramConnectionDto {
                kind: "personal".to_owned(),
                label: "Main 8977".to_owned(),
                destination_kind: "saved_messages".to_owned(),
                destination_chat_id: None,
                destination_title: None,
                quota_bytes: None,
                max_upload_bytes: None,
                is_default: false,
                proxy_ids: None,
                proxy_failure_limit: 3,
            },
        )
        .await?;
        let pending_id: i64 = pending.id.parse().unwrap();
        db::query!(
            "UPDATE telegram_sessions SET telegram_account_id=258696319 WHERE id={pending_id} AND user_id={owner_id}"
        )
        .update()
        .await?;

        let lease = registry::acquire(owner_id, pending_id).await?;
        registry::save(&lease, &"snap".to_owned()).await?;
        let mismatch = registry::authorize_verified_with_profile(
            &lease,
            353112509,
            false,
            4,
            registry::VerifiedAccountProfile {
                display_name: Some("Morteza"),
                username: Some("m_jamasb"),
                phone: None,
            },
            None,
        )
        .await
        .expect_err("wrong Telegram ID must fail");
        registry::release(&lease).await?;
        let mapped = map_auth_error(mismatch);
        assert_eq!(mapped.status().as_u16(), 409);
        let msg = mapped.to_string();
        assert!(msg.contains("Morteza (@m_jamasb, ID 353112509)"), "got: {msg}");
        assert!(msg.contains("258696319"), "got: {msg}");
        Ok(())
    }
}

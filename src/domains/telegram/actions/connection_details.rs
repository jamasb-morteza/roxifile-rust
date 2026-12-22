use crate::domains::{
    identity,
    networking::proxy_registry,
    telegram::{
        actions::{account_login, connections, events},
        dto::connection_details::{
            AssignedProxySummary, ConnectionDependencySummary, ConsolidationCandidate, SafeDeleteStatus,
            TelegramConnectionDetails,
        },
    },
};
use crate::models::User;
use laravel::db;

pub(crate) async fn load_dependencies(owner: i64, session_id: i64) -> laravel::Result<ConnectionDependencySummary> {
    let row = db::query!(
        "SELECT
            (SELECT count(*)::bigint FROM telegram_drives WHERE session_id={session_id} AND user_id={owner}) AS drives_count,
            (SELECT count(*)::bigint FROM telegram_drives WHERE session_id={session_id} AND user_id={owner} AND destination_kind='channel') AS channel_drives_count,
            (SELECT count(*)::bigint FROM telegram_upload_bindings WHERE session_id={session_id} AND user_id={owner}) AS uploaded_files_count,
            (SELECT count(*)::bigint FROM telegram_upload_bindings b
                JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
                WHERE b.session_id={session_id} AND b.user_id={owner}
                  AND t.state NOT IN ('completed','cancelled','failed')) AS active_uploads_count,
            (SELECT count(*)::bigint FROM telegram_chat_documents WHERE session_id={session_id} AND user_id={owner}) AS indexed_documents_count,
            (SELECT count(*)::bigint FROM media_chats WHERE session_id={session_id} AND user_id={owner}) AS media_chats_count,
            (SELECT count(*)::bigint FROM telegram_connection_grants WHERE session_id={session_id} AND owner_user_id={owner} AND revoked_at IS NULL) AS active_grants_count,
            (SELECT count(*)::bigint FROM telegram_connection_invites WHERE session_id={session_id} AND owner_user_id={owner} AND revoked_at IS NULL AND accepted_at IS NULL AND expires_at > clock_timestamp()) AS pending_invites_count,
            (SELECT count(*)::bigint FROM protection_vault_envelopes WHERE connection_id={session_id} AND user_id={owner}) AS vault_envelopes_count,
            (SELECT count(*)::bigint FROM telegram_session_recovery_receipts WHERE session_id={session_id} AND user_id={owner}) AS recovery_receipts_count,
            (SELECT count(*)::bigint FROM storage_pool_members WHERE telegram_session_id={session_id} AND user_id={owner}) AS pool_memberships_count,
            (SELECT count(*)::bigint FROM mesh_mobile_backup_policies WHERE destination_telegram_session_id={session_id} AND user_id={owner}) AS backup_policies_count,
            EXISTS(SELECT 1 FROM storage_provider_preferences WHERE default_telegram_session_id={session_id} AND user_id={owner}) AS is_default_provider_preference,
            EXISTS(
                SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id}
                UNION ALL SELECT 1 FROM managed_telegram_drives WHERE service_session_id={session_id}
                UNION ALL SELECT 1 FROM managed_telegram_pairings WHERE service_session_id={session_id}
                UNION ALL SELECT 1 FROM managed_telegram_uploads WHERE session_id={session_id}
            ) AS is_managed_service,
            EXISTS(
                SELECT 1 FROM app_telegram_messaging_settings WHERE admin_telegram_session_id={session_id}
                UNION ALL SELECT 1 FROM telegram_system_messages WHERE admin_telegram_session_id={session_id}
            ) AS is_system_messaging"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let configured_system_id = laravel::config()
        .section::<crate::config::TelegramSystemMessaging>()
        .admin_session_id;
    let is_system_messaging = row.try_get::<bool>("is_system_messaging")? || configured_system_id == session_id;

    Ok(ConnectionDependencySummary {
        drives_count: row.try_get("drives_count")?,
        channel_drives_count: row.try_get("channel_drives_count")?,
        uploaded_files_count: row.try_get("uploaded_files_count")?,
        active_uploads_count: row.try_get("active_uploads_count")?,
        indexed_documents_count: row.try_get("indexed_documents_count")?,
        media_chats_count: row.try_get("media_chats_count")?,
        active_grants_count: row.try_get("active_grants_count")?,
        pending_invites_count: row.try_get("pending_invites_count")?,
        vault_envelopes_count: row.try_get("vault_envelopes_count")?,
        recovery_receipts_count: row.try_get("recovery_receipts_count")?,
        pool_memberships_count: row.try_get("pool_memberships_count")?,
        backup_policies_count: row.try_get("backup_policies_count")?,
        is_default_provider_preference: row.try_get("is_default_provider_preference")?,
        is_managed_service: row.try_get("is_managed_service")?,
        is_system_messaging,
    })
}

pub(crate) fn evaluate_safe_delete(state: &str, in_use: bool, deps: &ConnectionDependencySummary) -> SafeDeleteStatus {
    let mut reasons = Vec::new();
    if state != "invalidated" {
        reasons.push("must_disconnect_first".to_owned());
    }
    if in_use {
        reasons.push("in_use".to_owned());
    }
    if deps.is_managed_service {
        reasons.push("managed_service".to_owned());
    }
    if deps.uploaded_files_count > 0 {
        reasons.push("has_upload_bindings".to_owned());
    }
    if deps.recovery_receipts_count > 0 {
        reasons.push("has_recovery_receipts".to_owned());
    }
    if deps.indexed_documents_count > 0 {
        reasons.push("has_indexed_documents".to_owned());
    }
    if deps.media_chats_count > 0 {
        reasons.push("has_media_chats".to_owned());
    }
    if deps.vault_envelopes_count > 0 {
        reasons.push("has_vault_envelopes".to_owned());
    }
    if deps.is_system_messaging {
        reasons.push("system_messaging".to_owned());
    }
    let purge_synced_index_allowed = !reasons.is_empty()
        && reasons
            .iter()
            .all(|r| r == "has_indexed_documents" || r == "has_media_chats");
    SafeDeleteStatus {
        allowed: reasons.is_empty(),
        reasons,
        purge_synced_index_allowed,
    }
}

async fn check_can_change_account(owner: i64, session_id: i64, account_id: Option<&str>) -> bool {
    let Some(account_raw) = account_id else {
        return false;
    };
    let Ok(previous) = account_raw.parse::<i64>() else {
        return false;
    };
    db::transaction(async |_| account_login::require_replaceable(owner, session_id, previous).await)
        .await
        .is_ok()
}

async fn load_assigned_proxies(owner: i64, session_id: i64) -> laravel::Result<Vec<AssignedProxySummary>> {
    let rows = db::query!(
        "SELECT p.id, p.name, p.enabled, p.revision, p.encrypted_route, r.position
         FROM telegram_session_proxy_routes r
         JOIN telegram_proxies p ON p.id = r.proxy_id AND p.user_id = r.user_id
         WHERE r.session_id = {session_id} AND r.user_id = {owner}
         ORDER BY r.position ASC"
    )
    .select()
    .await?;

    let mut proxies = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let revision: i64 = row.try_get("revision")?;
        let encrypted: String = row.try_get("encrypted_route")?;
        let (scheme, host, port) = match proxy_registry::decode_row(owner, id, revision, encrypted) {
            Ok(snapshot) => {
                let (scheme, host, port, _has_auth) = snapshot.route.redacted_endpoint();
                let scheme_str = match scheme {
                    crate::domains::networking::proxy::ProxyScheme::Socks5 => "socks5",
                    crate::domains::networking::proxy::ProxyScheme::HttpConnect => "http",
                };
                (scheme_str.to_owned(), host, port)
            }
            Err(_) => ("unknown".to_owned(), "redacted".to_owned(), 0),
        };
        proxies.push(AssignedProxySummary {
            id: id.to_string(),
            name: row.try_get("name")?,
            scheme,
            host,
            port,
            enabled: row.try_get("enabled")?,
            position: row.try_get("position")?,
        });
    }
    Ok(proxies)
}

async fn load_consolidation_targets(
    owner: i64,
    session_id: i64,
    kind: &str,
    account_id: Option<&str>,
) -> laravel::Result<Vec<ConsolidationCandidate>> {
    if kind != "personal" {
        return Ok(Vec::new());
    }
    let Some(acct_id) = account_id.and_then(|raw| raw.parse::<i64>().ok()) else {
        return Ok(Vec::new());
    };
    let rows = db::query!(
        "SELECT s.id, s.label, s.state, s.verified_home_dc,
                (SELECT count(*)::bigint FROM telegram_drives d WHERE d.session_id = s.id AND d.user_id = s.user_id) AS drive_count
         FROM telegram_sessions s
         WHERE s.user_id = {owner}
           AND s.id <> {session_id}
           AND s.kind = 'personal'
           AND s.state = 'authorized'
           AND s.telegram_account_id = {acct_id}
           AND s.invalid_session_at IS NULL
           AND s.authentication_required_at IS NULL
           AND s.dc_migration_required_at IS NULL
           AND s.verified_home_dc IS NOT NULL
         ORDER BY s.is_default DESC, s.id DESC"
    )
    .select()
    .await?;

    rows.into_iter()
        .map(|row| {
            Ok(ConsolidationCandidate {
                id: row.try_get::<i64>("id")?.to_string(),
                label: row.try_get("label")?,
                state: row.try_get("state")?,
                home_dc: row.try_get("verified_home_dc")?,
                drive_count: row.try_get("drive_count")?,
            })
        })
        .collect()
}

pub async fn get_connection_details(actor: &User, session_id: i64) -> laravel::Result<TelegramConnectionDetails> {
    let owner = identity::owner(actor)?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let connection = connections::load_connection_item(owner, session_id).await?;
    let created_at = db::query!(
        "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM telegram_sessions WHERE id={session_id} AND user_id={owner}"
    )
    .scalar::<String>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let proxies = load_assigned_proxies(owner, session_id).await?;
    let route = connections::connection_routes(actor)
        .await?
        .into_iter()
        .find(|item| item.id == connection.id)
        .unwrap_or(crate::domains::telegram::dto::connections::ConnectionRoute {
            id: connection.id.clone(),
            in_use: connection.in_use,
            mode: "unknown".to_owned(),
            active_proxies: Vec::new(),
        });
    let dependencies = load_dependencies(owner, session_id).await?;
    let safe_delete = evaluate_safe_delete(&connection.state, route.in_use, &dependencies);
    let can_change_account = check_can_change_account(owner, session_id, connection.account_id.as_deref()).await;
    let consolidation_targets =
        load_consolidation_targets(owner, session_id, &connection.kind, connection.account_id.as_deref()).await?;
    let recent_events = events::list_for_session(owner, session_id, 30).await?;

    Ok(TelegramConnectionDetails {
        connection,
        created_at,
        proxies,
        route,
        dependencies,
        safe_delete,
        can_change_account,
        consolidation_targets,
        events: recent_events,
    })
}

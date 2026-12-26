use super::super::dto::system_messaging::{
    AdminTelegramSessionOption, QueuedSystemMessage, SystemMessagingQueueCounts, TelegramMessagingTransport,
    TelegramSystemMessagingSettings,
};
use super::super::services::telegram_auth;
use super::administrators;
use crate::config::{TelegramAuth, TelegramSystemMessaging};
use crate::models::{
    AppTelegramMessagingSetting, ManagedTelegramAccount, TelegramSession, TelegramSessionState, TelegramSystemMessage,
    User,
};
use laravel::{
    db,
    hash::Password,
    model::{Relation, create, row, update},
};
use std::future::Future;

const MAX_SYSTEM_MESSAGE_ATTEMPTS: i32 = 5;

pub(crate) async fn effective_settings() -> laravel::Result<(TelegramMessagingTransport, Option<i64>)> {
    if let Some(setting) = AppTelegramMessagingSetting::find(1i16).await? {
        let transport =
            TelegramMessagingTransport::parse(&setting.transport).unwrap_or(TelegramMessagingTransport::Disabled);
        return Ok((transport, setting.admin_telegram_session_id));
    }

    let env_cfg = laravel::config().get::<TelegramSystemMessaging>().cloned();
    let bot_ready = telegram_bot_configured();
    let Some(cfg) = env_cfg else {
        return Ok((
            if bot_ready {
                TelegramMessagingTransport::Bot
            } else {
                TelegramMessagingTransport::Disabled
            },
            None,
        ));
    };

    let env_session = (cfg.admin_session_id > 0).then_some(cfg.admin_session_id);
    let transport = match cfg.configured_mode() {
        "disabled" => TelegramMessagingTransport::Disabled,
        "admin_account" => TelegramMessagingTransport::AdminAccount,
        "bot" => TelegramMessagingTransport::Bot,
        _ => {
            if env_session.is_some() {
                TelegramMessagingTransport::AdminAccount
            } else if bot_ready {
                TelegramMessagingTransport::Bot
            } else {
                TelegramMessagingTransport::Disabled
            }
        }
    };
    Ok((transport, env_session))
}

pub(crate) async fn is_telegram_code_delivery_ready() -> laravel::Result<bool> {
    let (transport, session_id) = effective_settings().await?;
    match transport {
        TelegramMessagingTransport::Disabled => Ok(false),
        TelegramMessagingTransport::Bot => Ok(telegram_bot_configured()),
        TelegramMessagingTransport::AdminAccount => match session_id {
            Some(sid) => is_authorized_admin_session(sid).await,
            None => Ok(false),
        },
    }
}

pub(crate) async fn dispatch_system_message(
    user_id: Option<i64>,
    recipient_telegram_user_id: Option<i64>,
    recipient_username: Option<&str>,
    purpose: &str,
    body: &str,
) -> laravel::Result<i64> {
    let (transport, session_id) = effective_settings().await?;
    let clean_username = recipient_username
        .map(|u| u.trim().trim_start_matches('@'))
        .filter(|u| !u.is_empty())
        .map(|u| u.chars().take(64).collect::<String>());
    let clean_purpose: String = purpose.trim().chars().take(32).collect();
    if clean_purpose.is_empty() || body.trim().is_empty() {
        return Err(laravel::abort_with(
            422,
            "System message purpose and body are required.",
        ));
    }

    match transport {
        TelegramMessagingTransport::Disabled => {
            Err(laravel::abort_with(503, "Telegram system messaging is not enabled."))
        }
        TelegramMessagingTransport::AdminAccount => {
            let sid = session_id
                .ok_or_else(|| laravel::abort_with(503, "No administration Telegram account session is selected."))?;
            if !is_authorized_admin_session(sid).await? {
                return Err(laravel::abort_with(
                    503,
                    "Selected administration Telegram account session is not authorized.",
                ));
            }
            if recipient_telegram_user_id.is_none() && clean_username.is_none() {
                return Err(laravel::abort_with(
                    422,
                    "Recipient Telegram ID or @username is required.",
                ));
            }
            let transport_name = TelegramMessagingTransport::AdminAccount.as_str();
            let user_uid = user_id.map(u64::try_from).transpose()?;
            let created = create!(TelegramSystemMessage {
                user_id: user_uid,
                recipient_telegram_user_id,
                recipient_username: clean_username,
                transport: transport_name,
                purpose: clean_purpose,
                body,
                status: "queued",
                admin_telegram_session_id: sid,
            })
            .await?;
            Ok(created.id)
        }
        TelegramMessagingTransport::Bot => {
            let config = telegram_auth_config()
                .filter(|cfg| cfg.configured())
                .ok_or_else(|| laravel::abort_with(503, "Telegram bot authentication is not configured."))?;
            let chat_id = recipient_telegram_user_id
                .ok_or_else(|| laravel::abort_with(422, "Bot transport requires a numeric Telegram user ID."))?;
            let transport_name = TelegramMessagingTransport::Bot.as_str();
            let user_uid = user_id.map(u64::try_from).transpose()?;
            let created = create!(TelegramSystemMessage {
                user_id: user_uid,
                recipient_telegram_user_id: chat_id,
                recipient_username: clean_username,
                transport: transport_name,
                purpose: clean_purpose,
                body,
                status: "sending",
                attempts: 1i16,
            })
            .await?;
            let msg_id = created.id;

            match telegram_auth::send_telegram_bot_message(&config.bot_api_url, &config.bot_token, chat_id, body).await
            {
                Ok(()) => {
                    mark_message_sent(msg_id).await?;
                    Ok(msg_id)
                }
                Err(error) => {
                    let msg = error.to_string();
                    mark_message_failed(msg_id, &msg, false).await?;
                    Err(error)
                }
            }
        }
    }
}

pub(in crate::domains::identity) async fn get_admin_settings(
    actor: &User,
) -> laravel::Result<TelegramSystemMessagingSettings> {
    if !administrators::is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    load_admin_settings_snapshot().await
}

pub(in crate::domains::identity) async fn update_admin_settings(
    actor: &User,
    transport_raw: &str,
    admin_session_id: Option<i64>,
    password: &Password,
) -> laravel::Result<TelegramSystemMessagingSettings> {
    let owner = i64::try_from(actor.id)?;
    if !administrators::is_administrator(actor).await? || !laravel::hash::check(password, &actor.password).await {
        return Err(laravel::abort(403));
    }

    let transport = TelegramMessagingTransport::parse(transport_raw)
        .ok_or_else(|| laravel::abort_with(422, "Invalid Telegram messaging transport."))?;

    let validated_session_id = match transport {
        TelegramMessagingTransport::Disabled => admin_session_id.filter(|id| *id > 0),
        TelegramMessagingTransport::Bot => {
            if !telegram_bot_configured() {
                return Err(laravel::abort_with(422, "Telegram bot credentials are not configured."));
            }
            admin_session_id.filter(|id| *id > 0)
        }
        TelegramMessagingTransport::AdminAccount => {
            let sid = admin_session_id
                .filter(|id| *id > 0)
                .ok_or_else(|| laravel::abort_with(422, "Select an authorized administration Telegram session."))?;
            if !is_authorized_admin_session(sid).await? {
                return Err(laravel::abort_with(
                    422,
                    "Selected session must be authorized and owned by an administrator.",
                ));
            }
            Some(sid)
        }
    };

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT u.password FROM users u JOIN account_administrators a ON a.user_id = u.id
             WHERE u.id = {owner} AND u.email_verified_at IS NOT NULL FOR SHARE OF u, a"
        )
        .select()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(403))?;
        if row.try_get::<String>("password")? != actor.password.as_str() {
            return Err(laravel::abort(403));
        }

        if let Some(session_id) = validated_session_id {
            let _session = TelegramSession::query()
                .filter(TelegramSession::id.eq(session_id) & TelegramSession::user_id.eq(actor.id))
                .lock_for_update()
                .first()
                .await?
                .ok_or_else(|| laravel::abort_with(422, "Selected Telegram session is unavailable."))?;
            let managed = ManagedTelegramAccount::query()
                .filter(ManagedTelegramAccount::session_id.eq(session_id))
                .exists()
                .await?;
            if managed {
                return Err(laravel::abort_with(
                    422,
                    "Managed storage sessions cannot send system messages.",
                ));
            }
        }

        let mode = transport.as_str();
        AppTelegramMessagingSetting::upsert(
            row!([AppTelegramMessagingSetting {
                id: 1i16,
                transport: mode,
                admin_telegram_session_id: validated_session_id,
                updated_by_user_id: Some(actor.id),
                updated_at: laravel::now(),
            }]),
            [AppTelegramMessagingSetting::id],
            (
                AppTelegramMessagingSetting::transport,
                AppTelegramMessagingSetting::admin_telegram_session_id,
                AppTelegramMessagingSetting::updated_by_user_id,
            ),
        )
        .await?;

        administrators::record_audit_event(
            Some(owner),
            None,
            "telegram_messaging_updated",
            "Administrator updated Telegram system messaging configuration",
            serde_json::json!({
                "transport": mode,
                "admin_telegram_session_id": validated_session_id.map(|id| id.to_string()),
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    tracing::info!(
        actor_id = owner,
        transport = transport.as_str(),
        event = "telegram_messaging_updated",
        "Account security event"
    );

    load_admin_settings_snapshot().await
}

pub(in crate::domains::identity) async fn send_admin_test_message(
    actor: &User,
    recipient: &str,
    message: Option<String>,
) -> laravel::Result<i64> {
    if !administrators::is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    let owner = i64::try_from(actor.id)?;
    let trimmed = recipient.trim();
    if trimmed.is_empty() || trimmed.len() > 255 {
        return Err(laravel::abort_with(
            422,
            "Recipient Telegram ID or @username is required.",
        ));
    }

    let (tg_id, username): (Option<i64>, Option<&str>) = if let Ok(parsed) = trimmed.parse::<i64>()
        && parsed > 0
    {
        (Some(parsed), None)
    } else {
        let normalized = trimmed.trim_start_matches('@');
        if normalized.is_empty() || normalized.len() > 64 {
            return Err(laravel::abort_with(422, "Invalid Telegram recipient."));
        }
        (None, Some(normalized))
    };

    let body = message
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("RoxiFile system messaging test notification.");

    dispatch_system_message(Some(owner), tg_id, username, "system_notice", body).await
}

pub async fn claim_next_admin_messages(limit: i64) -> laravel::Result<Vec<QueuedSystemMessage>> {
    let clamped = limit.clamp(1, 50);
    db::transaction(async |_| {
        let rows = db::query!(
            "WITH next_batch AS (
                 SELECT id
                 FROM telegram_system_messages
                 WHERE status = 'queued'
                   AND transport = 'admin_account'
                   AND attempts < {MAX_SYSTEM_MESSAGE_ATTEMPTS}
                   AND admin_telegram_session_id IS NOT NULL
                 ORDER BY id ASC
                 LIMIT {clamped}
                 FOR UPDATE SKIP LOCKED
             )
             UPDATE telegram_system_messages m
             SET status = 'sending',
                 attempts = m.attempts + 1
             FROM next_batch
             WHERE m.id = next_batch.id
             RETURNING m.id, m.admin_telegram_session_id, m.recipient_telegram_user_id, m.recipient_username, m.body"
        )
        .select()
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(QueuedSystemMessage {
                    id: row.try_get("id")?,
                    admin_telegram_session_id: row.try_get("admin_telegram_session_id")?,
                    recipient_telegram_user_id: row.try_get("recipient_telegram_user_id")?,
                    recipient_username: row.try_get("recipient_username")?,
                    body: row.try_get("body")?,
                })
            })
            .collect()
    })
    .await
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn deliver_claimed(owner: i64, session: i64, message: i64, direct: bool) -> laravel::Result<()> {
    use crate::domains::telegram::services::{
        session_broker::{self, Command},
        session_manager::{Route, SharedSession, Work},
    };
    if admin_session_owner(session).await? != Some(owner) {
        return Err(laravel::abort(403));
    }
    if session_broker::request::<()>(
        owner,
        Command::Notify {
            session,
            message,
            direct,
        },
    )
    .await?
    .is_some()
    {
        return Ok(());
    }
    let login = laravel::config().section::<crate::config::TelegramLogin>().clone();
    let proxy = match crate::domains::networking::proxy_registry::optional_assigned(owner, session).await? {
        Some(assigned) => Some(assigned.route),
        None if !direct && !login.proxy_url.trim().is_empty() => {
            Some(crate::domains::networking::proxy::ProxyRoute::parse(&login.proxy_url)?)
        }
        None if direct => None,
        _ => return Err(laravel::abort(422)),
    };
    let route = Route {
        api_id: login.api_id,
        direct: direct && proxy.is_none(),
        proxy,
    };
    let runtime = SharedSession::acquire(owner, session, route, Work::Notification).await?;
    let result = async {
        if admin_session_owner(session).await? != Some(owner) {
            return Err(laravel::abort(403));
        }
        let msg = TelegramSystemMessage::query()
            .filter(
                TelegramSystemMessage::id.eq(message)
                    & TelegramSystemMessage::admin_telegram_session_id.eq(Some(session))
                    & TelegramSystemMessage::transport.eq("admin_account")
                    & TelegramSystemMessage::status.eq("sending"),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        runtime
            .send_direct_message(
                msg.recipient_username.as_deref(),
                msg.recipient_telegram_user_id,
                &msg.body,
            )
            .await?;
        // Never replay a confirmed remote send if its local acknowledgement fails.
        mark_message_sent(message).await.map_err(|_| laravel::abort(504))
    }
    .await;
    let cleanup = runtime.release().await;
    if cleanup.is_err() {
        tracing::warn!("Telegram notification sender cleanup failed");
    }
    result
}

pub async fn mark_message_sent(message_id: i64) -> laravel::Result<()> {
    update!(TelegramSystemMessage::query().filter(TelegramSystemMessage::id.eq(message_id)) {
        status: "sent",
        last_error: None::<String>,
        sent_at: laravel::now(),
    })
    .await?;
    Ok(())
}

pub async fn mark_message_failed(message_id: i64, error: &str, retryable: bool) -> laravel::Result<()> {
    let truncated: String = error.trim().chars().take(255).collect();
    db::transaction(async |_| {
        if let Some(mut msg) = TelegramSystemMessage::query()
            .filter(TelegramSystemMessage::id.eq(message_id) & TelegramSystemMessage::status.eq("sending"))
            .lock_for_update()
            .first()
            .await?
        {
            let next_status = if retryable && i32::from(msg.attempts) < MAX_SYSTEM_MESSAGE_ATTEMPTS {
                "queued"
            } else {
                "failed"
            };
            update!(msg {
                status: next_status,
                last_error: truncated,
            })
            .await?;
        }
        Ok(())
    })
    .await
}

pub async fn admin_session_owner(session_id: i64) -> laravel::Result<Option<i64>> {
    TelegramSession::query()
        .filter(
            TelegramSession::id.eq(session_id)
                & TelegramSession::authorized()
                & TelegramSession::invalid_session_at.is_null(),
        )
        .doesnt_have(TelegramSession::managed_account)
        .has_where(
            TelegramSession::user,
            User::verified() & User::active() & User::administrator.exists(),
        )
        .first()
        .await?
        .map(|s| i64::try_from(s.user_id).map_err(Into::into))
        .transpose()
}

pub async fn drain_admin_messages_with<F, Fut>(limit: i64, mut sender: F) -> laravel::Result<(usize, usize)>
where
    F: FnMut(&QueuedSystemMessage) -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    let batch = claim_next_admin_messages(limit).await?;
    let mut sent = 0usize;
    let mut failed = 0usize;
    for msg in batch {
        match sender(&msg).await {
            Ok(()) => {
                mark_message_sent(msg.id).await?;
                sent += 1;
            }
            Err(err) => {
                mark_message_failed(msg.id, &err, true).await?;
                failed += 1;
            }
        }
    }
    Ok((sent, failed))
}

async fn load_admin_settings_snapshot() -> laravel::Result<TelegramSystemMessagingSettings> {
    let (transport, session_id) = effective_settings().await?;
    let effective_ready = is_telegram_code_delivery_ready().await?;
    let session_rows = TelegramSession::query()
        .has_where(TelegramSession::user, User::verified() & User::administrator.exists())
        .order_by(TelegramSession::id.desc())
        .limit(25)
        .get()
        .await?;

    let admin_sessions = session_rows
        .into_iter()
        .map(|s| {
            let state = if s.invalid_session_at.is_some() && s.state != TelegramSessionState::Invalidated {
                "invalid_session".to_owned()
            } else {
                s.state.as_str().to_owned()
            };
            AdminTelegramSessionOption {
                id: s.id.to_string(),
                user_id: s.user_id.to_string(),
                kind: s.kind.as_str().to_owned(),
                state,
                account_id: s.telegram_account_id.map(|id| id.to_string()),
            }
        })
        .collect::<Vec<_>>();

    let queue_row = db::query!(
        "SELECT COUNT(*) FILTER (WHERE status IN ('queued', 'sending'))::bigint AS queued,
                COUNT(*) FILTER (WHERE status = 'sent')::bigint AS sent,
                COUNT(*) FILTER (WHERE status = 'failed')::bigint AS failed
         FROM telegram_system_messages"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(500))?;

    Ok(TelegramSystemMessagingSettings {
        transport: transport.as_str().to_owned(),
        admin_telegram_session_id: session_id.map(|id| id.to_string()),
        bot_configured: telegram_bot_configured(),
        effective_ready,
        admin_sessions,
        queue: SystemMessagingQueueCounts {
            queued: queue_row.try_get("queued")?,
            sent: queue_row.try_get("sent")?,
            failed: queue_row.try_get("failed")?,
        },
    })
}

async fn is_authorized_admin_session(session_id: i64) -> laravel::Result<bool> {
    Ok(admin_session_owner(session_id).await?.is_some())
}

fn telegram_auth_config() -> Option<TelegramAuth> {
    laravel::config().get::<TelegramAuth>().cloned()
}

fn telegram_bot_configured() -> bool {
    telegram_auth_config().is_some_and(|cfg| cfg.configured())
}

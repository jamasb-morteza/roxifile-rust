//! Telegram Login Widget HMAC verification and Telegram Bot OTP code sign-in.
use super::super::super::actions::auth as auth_actions;
use super::super::super::dto::auth::{
    TelegramBotCodeVerifyDto, TelegramBotWebhookMessage, TelegramCodeRequestDto, TelegramCodeVerifyDto,
    TelegramLinkCodeRequestDto, TelegramLinkCodeVerifyDto, TelegramRecoveryRequestDto, TelegramRecoveryResetDto,
    TelegramWidgetAuthDto,
};
use crate::config::TelegramAuth;
use crate::models::User;
use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::prelude::*;

#[laravel::input]
#[validate(anyone)]
pub struct TelegramWidgetInput {
    #[validate(required, min_value(1))]
    id: i64,
    #[validate(required, max_length(255))]
    first_name: String,
    #[validate(max_length(255))]
    last_name: Option<String>,
    #[validate(max_length(64))]
    username: Option<String>,
    #[validate(max_length(1024))]
    photo_url: Option<String>,
    #[validate(required, min_value(1))]
    auth_date: i64,
    #[validate(required, max_length(64))]
    hash: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TelegramLinkInput {
    #[validate(required, min_value(1))]
    id: i64,
    #[validate(required, max_length(255))]
    first_name: String,
    #[validate(max_length(255))]
    last_name: Option<String>,
    #[validate(max_length(64))]
    username: Option<String>,
    #[validate(max_length(1024))]
    photo_url: Option<String>,
    #[validate(required, min_value(1))]
    auth_date: i64,
    #[validate(required, max_length(64))]
    hash: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct TelegramCodeRequestInput {
    #[validate(required, max_length(255))]
    identifier: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct TelegramCodeVerifyInput {
    #[validate(required, max_length(255))]
    identifier: String,
    #[validate(required, max_length(16))]
    code: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TelegramLinkCodeRequestInput {
    #[validate(required, max_length(64))]
    recipient: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TelegramLinkCodeVerifyInput {
    #[validate(required, max_length(64))]
    recipient: String,
    #[validate(required, max_length(16))]
    code: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct TelegramRecoveryRequestInput {
    #[validate(required, max_length(255))]
    identifier: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct TelegramRecoveryResetInput {
    #[validate(required, max_length(255))]
    identifier: String,
    #[validate(required, max_length(16))]
    code: String,
    #[validate(required, password, confirmed)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TelegramBotVerifyInput {
    #[validate(required, max_length(16))]
    code: String,
}

pub fn bot_username() -> Option<String> {
    laravel::config()
        .get::<TelegramAuth>()
        .filter(|config| config.configured())
        .and_then(|config| config.normalized_username().map(str::to_owned))
}

#[allow(dead_code)]
pub fn configured() -> bool {
    bot_username().is_some()
}

pub async fn callback(auth: Auth<User>, Valid(form): Valid<TelegramWidgetInput>) -> laravel::Result<Redirect> {
    auth_actions::authenticate_with_telegram_widget(
        auth,
        TelegramWidgetAuthDto {
            id: form.id,
            first_name: form.first_name,
            last_name: form.last_name,
            username: form.username,
            photo_url: form.photo_url,
            auth_date: form.auth_date,
            hash: form.hash,
        },
    )
    .await?;
    Ok(Redirect::to("/files"))
}

pub async fn link(user: Authenticated<User>, Valid(form): Valid<TelegramLinkInput>) -> laravel::Result<Redirect> {
    auth_actions::link_telegram_identity(
        &user,
        TelegramWidgetAuthDto {
            id: form.id,
            first_name: form.first_name,
            last_name: form.last_name,
            username: form.username,
            photo_url: form.photo_url,
            auth_date: form.auth_date,
            hash: form.hash,
        },
    )
    .await?;
    Ok(Redirect::back().with("status", "Telegram account linked."))
}

pub async fn request_code(Valid(form): Valid<TelegramCodeRequestInput>) -> laravel::Result<Redirect> {
    auth_actions::request_telegram_login_code(TelegramCodeRequestDto {
        identifier: form.identifier,
    })
    .await?;
    Ok(Redirect::back().with(
        "status",
        "If a linked Telegram account matches, a verification code has been sent.",
    ))
}

pub async fn verify_code(auth: Auth<User>, Valid(form): Valid<TelegramCodeVerifyInput>) -> laravel::Result<Redirect> {
    auth_actions::verify_telegram_login_code(
        auth,
        TelegramCodeVerifyDto {
            identifier: form.identifier,
            code: form.code,
        },
    )
    .await?;
    Ok(Redirect::to("/files"))
}

pub async fn request_link_code(
    user: Authenticated<User>,
    Valid(form): Valid<TelegramLinkCodeRequestInput>,
) -> laravel::Result<Redirect> {
    auth_actions::request_telegram_link_code(
        &user,
        TelegramLinkCodeRequestDto {
            recipient: form.recipient,
        },
    )
    .await?;
    Ok(Redirect::back().with("status", "Telegram verification code sent."))
}

pub async fn verify_link_code(
    user: Authenticated<User>,
    Valid(form): Valid<TelegramLinkCodeVerifyInput>,
) -> laravel::Result<Redirect> {
    auth_actions::verify_telegram_link_code(
        &user,
        TelegramLinkCodeVerifyDto {
            recipient: form.recipient,
            code: form.code,
        },
    )
    .await?;
    Ok(Redirect::back().with("status", "Telegram account linked."))
}

pub async fn request_recovery_code(Valid(form): Valid<TelegramRecoveryRequestInput>) -> laravel::Result<Redirect> {
    auth_actions::request_telegram_recovery_code(TelegramRecoveryRequestDto {
        identifier: form.identifier,
    })
    .await?;
    Ok(Redirect::back().with(
        "status",
        "If a linked Telegram account matches, a recovery code has been sent.",
    ))
}

pub async fn reset_recovery_password(Valid(form): Valid<TelegramRecoveryResetInput>) -> laravel::Result<Redirect> {
    auth_actions::reset_password_with_telegram_code(TelegramRecoveryResetDto {
        identifier: form.identifier,
        code: form.code,
        password: form.password,
    })
    .await?;
    Ok(Redirect::to("/login").with("status", "Your password has been reset."))
}

pub async fn refresh_verification_link(user: Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    if user.email_verified_at.is_some() {
        return Ok(Redirect::to("/files"));
    }
    let (_, nonce) = auth_actions::refresh_telegram_bot_verification_challenge(&user).await?;
    session.put("tg_bot_verify_nonce", &nonce);
    Ok(Redirect::back().with("status", "Telegram verification link refreshed."))
}

pub async fn verify_bot_code(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<TelegramBotVerifyInput>,
) -> laravel::Result<Redirect> {
    auth_actions::verify_telegram_bot_verification_code(&user, TelegramBotCodeVerifyDto { code: form.code }).await?;
    session.forget("tg_bot_verify_nonce");
    Ok(Redirect::to("/files").with("status", "Account verified via Telegram."))
}

pub async fn bot_webhook(request: Request) -> laravel::Result<Response> {
    let secret = request.header("x-telegram-bot-api-secret-token").map(str::to_owned);
    let body = request
        .content()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok());
    let message = body.as_ref().and_then(parse_webhook_message);
    auth_actions::handle_telegram_bot_webhook(secret.as_deref(), message).await?;
    Ok(Json(serde_json::json!({ "ok": true })).into_response())
}

fn parse_webhook_message(update: &serde_json::Value) -> Option<TelegramBotWebhookMessage> {
    let message = update.get("message")?;
    let chat = message.get("chat")?;
    let from = message.get("from")?;
    let text = message.get("text")?.as_str()?.to_owned();
    Some(TelegramBotWebhookMessage {
        chat_id: chat.get("id")?.as_i64()?,
        chat_type: chat.get("type")?.as_str()?.to_owned(),
        from_id: from.get("id")?.as_i64()?,
        from_is_bot: from.get("is_bot").and_then(serde_json::Value::as_bool).unwrap_or(false),
        from_username: from
            .get("username")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        from_first_name: from
            .get("first_name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned(),
        from_last_name: from
            .get("last_name")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        text,
    })
}

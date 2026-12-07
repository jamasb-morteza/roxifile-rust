//! Telegram Login Widget HMAC verification and Telegram Bot OTP code sign-in.
use super::super::super::actions::auth as auth_actions;
use super::super::super::dto::auth::{
    TelegramCodeRequestDto, TelegramCodeVerifyDto, TelegramLinkCodeRequestDto, TelegramLinkCodeVerifyDto,
    TelegramRecoveryRequestDto, TelegramRecoveryResetDto, TelegramWidgetAuthDto,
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

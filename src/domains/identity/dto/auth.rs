use laravel::hash::Password;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct TelegramBotVerificationState {
    pub bot_username: String,
    pub deep_link: String,
    pub code_sent: bool,
    pub expires_at_unix: String,
}

pub(crate) struct TelegramBotCodeVerifyDto {
    pub code: String,
}

pub(crate) struct TelegramBotWebhookMessage {
    pub chat_id: i64,
    pub chat_type: String,
    pub from_id: i64,
    pub from_is_bot: bool,
    pub from_username: Option<String>,
    pub from_first_name: String,
    pub from_last_name: Option<String>,
    pub text: String,
}

pub(crate) struct LoginDto {
    pub email: String,
    pub password: Password,
    pub remember: bool,
    pub totp_code: Option<String>,
}

pub(crate) struct RegisterUserDto {
    pub name: String,
    pub email: String,
    pub password: Password,
}

pub(crate) struct SendPasswordResetLinkDto {
    pub email: String,
}

pub(crate) struct ResetPasswordDto {
    pub email: String,
    pub token: String,
    pub password: Password,
}

pub(crate) struct TelegramWidgetAuthDto {
    pub id: i64,
    pub first_name: String,
    pub last_name: Option<String>,
    pub username: Option<String>,
    pub photo_url: Option<String>,
    pub auth_date: i64,
    pub hash: String,
}

pub(crate) struct TelegramCodeRequestDto {
    pub identifier: String,
}

pub(crate) struct TelegramCodeVerifyDto {
    pub identifier: String,
    pub code: String,
}

pub(crate) struct TelegramLinkCodeRequestDto {
    pub recipient: String,
}

pub(crate) struct TelegramLinkCodeVerifyDto {
    pub recipient: String,
    pub code: String,
}

pub(crate) struct TelegramRecoveryRequestDto {
    pub identifier: String,
}

pub(crate) struct TelegramRecoveryResetDto {
    pub identifier: String,
    pub code: String,
    pub password: Password,
}

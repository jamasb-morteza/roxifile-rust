use laravel::hash::Password;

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

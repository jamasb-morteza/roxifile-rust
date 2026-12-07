use laravel::config::Section;
use std::fmt;

/// Local operator credentials for the independent Roxi account authorization.
#[derive(Clone, Section)]
pub struct TelegramLogin {
    #[env("TELEGRAM_APP_ID", default = 0)]
    pub api_id: i32,
    #[env("TELEGRAM_API_HASH", default = "")]
    pub api_hash: String,
    #[env("TELEGRAM_ROXI_PHONE", default = "")]
    pub phone: String,
    #[env("TELEGRAM_PROXY_URL", default = "socks5://127.0.0.1:2080")]
    pub proxy_url: String,
}

/// Telegram Login Widget and Bot API authentication configuration.
#[derive(Clone, Section)]
pub struct TelegramAuth {
    #[env("TELEGRAM_LOGIN_BOT_USERNAME", default = "")]
    pub bot_username: String,
    #[env("TELEGRAM_LOGIN_BOT_TOKEN", default = "")]
    pub bot_token: String,
    #[env("TELEGRAM_BOT_API_URL", default = "https://api.telegram.org")]
    pub bot_api_url: String,
}

impl TelegramAuth {
    pub fn normalized_username(&self) -> Option<&str> {
        let trimmed = self.bot_username.trim().trim_start_matches('@');
        (!trimmed.is_empty()).then_some(trimmed)
    }

    pub fn configured(&self) -> bool {
        self.normalized_username().is_some() && !self.bot_token.trim().is_empty()
    }
}

impl fmt::Debug for TelegramAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramAuth")
            .field("bot_username", &self.bot_username)
            .field("bot_token", &"[redacted]")
            .field("bot_api_url", &self.bot_api_url)
            .finish()
    }
}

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
    #[env("TELEGRAM_LOGIN_BOT_WEBHOOK_SECRET", default = "")]
    pub webhook_secret: String,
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

    pub fn resolved_webhook_secret(&self) -> Option<String> {
        let explicit = self.webhook_secret.trim();
        if !explicit.is_empty() {
            let valid = (1..=256).contains(&explicit.len())
                && explicit
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
            return valid.then(|| explicit.to_owned());
        }
        if !self.configured() {
            return None;
        }
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(b"roxi-telegram-bot-webhook-v1:");
        hasher.update(laravel::config().app.key.as_deref().unwrap_or("").as_bytes());
        hasher.update(b":");
        hasher.update(self.bot_token.trim().as_bytes());
        let digest = hasher.finalize();
        let mut out = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
        Some(out)
    }
}

impl fmt::Debug for TelegramAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramAuth")
            .field("bot_username", &self.bot_username)
            .field("bot_token", &"[redacted]")
            .field("webhook_secret", &"[redacted]")
            .field("bot_api_url", &self.bot_api_url)
            .finish()
    }
}

/// Selectable initial transport for system notifications, OTP codes, and admin DMs.
#[derive(Debug, Clone, Section)]
pub struct TelegramSystemMessaging {
    /// "auto", "disabled", "admin_account", or "bot".
    #[env("TELEGRAM_SYSTEM_MESSAGING_TRANSPORT", default = "auto")]
    pub transport: String,
    /// Optional authorized `telegram_sessions.id` for the administration Telegram account.
    #[env("TELEGRAM_ADMIN_SESSION_ID", default = 0)]
    pub admin_session_id: i64,
    /// Allow direct MTProto connection without `TELEGRAM_PROXY_URL` for the admin messaging worker.
    #[env("TELEGRAM_ADMIN_ALLOW_DIRECT", default = false)]
    pub allow_direct: bool,
}

impl TelegramSystemMessaging {
    pub fn configured_mode(&self) -> &'static str {
        match self.transport.trim().to_ascii_lowercase().as_str() {
            "disabled" | "off" | "none" => "disabled",
            "admin_account" | "admin" | "mtproto" => "admin_account",
            "bot" | "bot_api" => "bot",
            _ => "auto",
        }
    }
}

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TelegramMessagingTransport {
    Disabled,
    AdminAccount,
    Bot,
}

impl TelegramMessagingTransport {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::AdminAccount => "admin_account",
            Self::Bot => "bot",
        }
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "disabled" | "off" | "none" => Some(Self::Disabled),
            "admin_account" => Some(Self::AdminAccount),
            "bot" => Some(Self::Bot),
            _ => None,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct AdminTelegramSessionOption {
    pub id: String,
    pub user_id: String,
    pub kind: String,
    pub state: String,
    pub account_id: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct SystemMessagingQueueCounts {
    pub queued: i64,
    pub sent: i64,
    pub failed: i64,
}

#[derive(Serialize)]
pub(crate) struct TelegramSystemMessagingSettings {
    pub transport: String,
    pub admin_telegram_session_id: Option<String>,
    pub bot_configured: bool,
    pub effective_ready: bool,
    pub admin_sessions: Vec<AdminTelegramSessionOption>,
    pub queue: SystemMessagingQueueCounts,
}

#[derive(Debug, Clone)]
pub struct QueuedSystemMessage {
    pub id: i64,
    pub admin_telegram_session_id: i64,
    pub recipient_telegram_user_id: Option<i64>,
    pub recipient_username: Option<String>,
    pub body: String,
}

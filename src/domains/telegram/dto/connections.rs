use super::drives::TelegramDriveItem;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteSignOutOutcome {
    Confirmed,
    Unconfirmed,
    NotApplicable,
}

impl RemoteSignOutOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Unconfirmed => "unconfirmed",
            Self::NotApplicable => "not_applicable",
        }
    }

    pub const fn reason_code(self) -> &'static str {
        match self {
            Self::Confirmed => "user_disconnected_remote_signed_out",
            Self::Unconfirmed => "user_disconnected_local_only",
            Self::NotApplicable => "user_disconnected",
        }
    }

    pub const fn reason_detail(self) -> &'static str {
        match self {
            Self::Confirmed => "Signed out remotely in Telegram and cleared local encrypted session snapshot.",
            Self::Unconfirmed => {
                "Disconnected locally and cleared local encrypted session snapshot; remote Telegram sign-out could not be confirmed."
            }
            Self::NotApplicable => "Disconnected locally by account owner; local session checkpoint cleared.",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DisconnectTelegramConnectionResult {
    pub disconnected: bool,
    pub remote_sign_out_status: &'static str,
    pub disconnect_reason_code: &'static str,
    pub disconnect_reason_detail: &'static str,
    pub local_snapshot_cleared: bool,
    pub telegram_session_name: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramConnectionsPayload {
    pub live_auth_enabled: bool,
    pub direct_login_allowed: bool,
    pub telegram_session_name: &'static str,
    pub is_admin: bool,
    pub connections: Vec<TelegramConnectionItem>,
    pub drives: Vec<TelegramDriveItem>,
    pub shared_with_me: Vec<SharedTelegramConnectionItem>,
    pub invites: Vec<TelegramConnectionInviteItem>,
    pub grants: Vec<TelegramConnectionGrantItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<crate::domains::identity::UserLimitsSummary>,
}

#[derive(Debug, Serialize)]
pub struct ConnectionRoute {
    pub id: String,
    pub in_use: bool,
    pub mode: String,
    pub active_proxies: Vec<ActiveProxy>,
}

#[derive(Debug, Serialize, serde::Deserialize)]
pub struct ActiveProxy {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramConnectionItem {
    pub managed: bool,
    pub id: String,
    pub kind: String,
    pub label: String,
    pub state: String,
    pub account_id: Option<String>,
    pub account_display_name: Option<String>,
    pub account_username: Option<String>,
    pub masked_phone: Option<String>,
    pub has_verified_phone: bool,
    pub home_dc: Option<i32>,
    pub first_connected_at: Option<String>,
    pub last_authorized_at: Option<String>,
    pub disconnected_at: Option<String>,
    pub disconnect_reason_code: Option<String>,
    pub disconnect_reason_detail: Option<String>,
    pub in_use: bool,
    pub is_default: bool,
    pub destination_kind: String,
    pub destination_chat_id: Option<String>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<String>,
    pub used_bytes: String,
    pub max_upload_bytes: Option<String>,
    pub shared_enabled: bool,
    pub proxy_id: Option<String>,
    pub proxy_ids: Vec<String>,
    pub proxy_failure_limit: u8,
    pub authentication_required: bool,
    pub dc_migration_required: bool,
    pub circuit_state: String,
    pub circuit_failure_count: i32,
    pub cooldown_remaining_ms: Option<i64>,
    pub cooldown_reason: Option<String>,
    pub flood_remaining_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SharedTelegramConnectionItem {
    pub grant_id: String,
    pub session_id: String,
    pub kind: String,
    pub label: String,
    pub owner_email: String,
    pub grant_kind: String,
    pub destination_kind: String,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<String>,
    pub home_dc: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramConnectionInviteItem {
    pub id: String,
    pub session_id: String,
    pub invited_email: String,
    pub quota_bytes: Option<String>,
    pub status: String,
    pub expires_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreatedTelegramInvite {
    pub invite: TelegramConnectionInviteItem,
    pub invite_token: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramConnectionGrantItem {
    pub id: String,
    pub session_id: String,
    pub grantee_user_id: String,
    pub grantee_email: String,
    pub grant_kind: String,
    pub quota_bytes: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Copy)]
pub enum PhoneLoginIntent {
    SignIn,
    ConfirmOriginal(i64),
    ChangeAccount(i64),
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowserAuthStep {
    pub status: &'static str,
    pub challenge_id: Option<String>,
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qr_login_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qr_expires_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct CreateTelegramConnectionDto {
    pub kind: String,
    pub label: String,
    pub destination_kind: String,
    pub destination_chat_id: Option<i64>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<i64>,
    pub max_upload_bytes: Option<i64>,
    pub is_default: bool,
    pub proxy_ids: Option<Vec<i64>>,
    pub proxy_failure_limit: u8,
}

#[derive(Debug, Clone)]
pub struct UpdateTelegramConnectionDto {
    pub label: Option<String>,
    pub destination_kind: Option<String>,
    pub destination_chat_id: Option<i64>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<Option<i64>>,
    pub max_upload_bytes: Option<Option<i64>>,
    pub is_default: Option<bool>,
    pub shared_enabled: Option<bool>,
    pub proxy_ids: Option<Vec<i64>>,
    pub proxy_failure_limit: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct CreateInviteDto {
    pub invited_email: String,
    pub quota_bytes: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct CreateTelegramDestinationDto {
    pub destination_kind: String,
    pub title: String,
    pub about: String,
    pub bind_as_destination: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreatedTelegramDestination {
    pub destination_kind: String,
    pub chat_id: String,
    pub bare_id: String,
    pub title: String,
    pub bound: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateTelegramDestinationResult {
    pub destination: CreatedTelegramDestination,
    pub connection: TelegramConnectionItem,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive: Option<TelegramDriveItem>,
}

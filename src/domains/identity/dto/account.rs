use crate::models::User;
use serde::{Deserialize, Serialize};

pub(crate) struct GetAccountDetailsDto<'a> {
    pub actor: &'a User,
    pub current_session_id: String,
}

pub(crate) struct UpdateProfileDto<'a> {
    pub actor: &'a mut User,
    pub name: String,
}

pub(crate) struct AccountDetails {
    pub session_inventory_supported: bool,
    pub sessions: Vec<WebSession>,
    pub telegram_connections: Vec<TelegramConnectionSummary>,
    pub telegram_identity: Option<TelegramIdentitySummary>,
}

#[derive(Serialize)]
pub(crate) struct TelegramIdentitySummary {
    pub(crate) telegram_user_id: Option<String>,
    pub(crate) username: Option<String>,
    pub(crate) first_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct WebSession {
    pub(crate) current: bool,
    pub(crate) ip_address: Option<String>,
    pub(crate) user_agent: Option<String>,
    pub(crate) last_activity_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TelegramConnectionSummary {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) state: String,
    pub(crate) account_id: Option<String>,
    pub(crate) home_dc: Option<i32>,
    pub(crate) in_use: bool,
    pub(crate) is_default: bool,
    pub(crate) destination_kind: String,
    pub(crate) destination_title: Option<String>,
    pub(crate) quota_bytes: Option<String>,
    pub(crate) shared_enabled: bool,
}

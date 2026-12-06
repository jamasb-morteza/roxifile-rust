use crate::models::User;
use serde::Serialize;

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
}

#[derive(Serialize)]
pub(crate) struct WebSession {
    pub(crate) current: bool,
    pub(crate) ip_address: Option<String>,
    pub(crate) user_agent: Option<String>,
    pub(crate) last_activity_unix: String,
}

#[derive(Serialize)]
pub(crate) struct TelegramConnectionSummary {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) state: String,
    pub(crate) account_id: Option<String>,
    pub(crate) home_dc: Option<i32>,
    pub(crate) in_use: bool,
}

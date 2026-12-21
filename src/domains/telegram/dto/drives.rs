use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct TelegramDriveItem {
    pub id: String,
    pub session_id: String,
    pub account_kind: String,
    pub account_label: String,
    pub account_state: String,
    pub label: String,
    pub destination_kind: String,
    pub destination_chat_id: Option<String>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<String>,
    pub used_bytes: String,
    pub max_upload_bytes: Option<String>,
    pub is_default: bool,
    pub created_at: String,
}

pub struct CreateTelegramDriveDto {
    pub recipient_token: Option<String>,
    pub recipient_confirmed: bool,
    pub label: String,
    pub destination_kind: String,
    pub destination_chat_id: Option<i64>,
    pub destination_title: Option<String>,
    pub quota_bytes: Option<i64>,
    pub max_upload_bytes: Option<i64>,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateTelegramDriveDto {
    pub label: Option<String>,
    pub quota_bytes: Option<Option<i64>>,
    pub max_upload_bytes: Option<Option<i64>>,
    pub is_default: Option<bool>,
}

#[derive(Serialize)]
pub struct DriveDialogs {
    #[serde(flatten)]
    pub page: super::discovery::DialogListPage,
    pub recipient_tokens: std::collections::BTreeMap<String, String>,
}

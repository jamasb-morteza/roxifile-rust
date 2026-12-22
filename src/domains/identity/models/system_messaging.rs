use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "app_telegram_messaging_settings")]
pub struct AppTelegramMessagingSetting {
    pub id: i16,
    #[default]
    pub transport: String,
    pub admin_telegram_session_id: Option<i64>,
    pub updated_by_user_id: Option<u64>,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "updated_by_user_id")]
    pub updated_by: BelongsTo<Option<User>>,
}

#[model(table = "telegram_system_messages")]
pub struct TelegramSystemMessage {
    pub id: i64,
    pub user_id: Option<u64>,
    pub recipient_telegram_user_id: Option<i64>,
    pub recipient_username: Option<String>,
    pub transport: String,
    pub purpose: String,
    #[serde(skip)]
    pub body: String,
    #[default]
    pub status: String,
    #[default]
    pub attempts: i16,
    pub last_error: Option<String>,
    pub admin_telegram_session_id: Option<i64>,
    pub created_at: Timestamp,
    pub sent_at: Option<Timestamp>,

    #[belongs_to]
    pub user: BelongsTo<Option<User>>,
}

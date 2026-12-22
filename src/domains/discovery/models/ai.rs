use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;

#[model(table = "ai_user_preferences")]
pub struct AiUserPreference {
    #[key]
    pub user_id: u64,
    #[default]
    pub enabled: bool,
    #[default]
    pub provider: String,
    #[default]
    pub base_url: String,
    #[default]
    pub embedding_model: String,
    #[default]
    pub chat_model: String,
    #[default]
    pub auto_tag_enabled: bool,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "file_ai_suggestions")]
pub struct FileAiSuggestion {
    pub id: i64,
    pub user_id: u64,
    pub file_id: i64,
    pub kind: String,
    pub suggestion_value: String,
    #[default]
    pub confidence: f64,
    #[default]
    pub status: String,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub file: BelongsTo<File>,
}

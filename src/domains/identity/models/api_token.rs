use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "api_personal_tokens")]
pub struct ApiPersonalToken {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    pub token_prefix: String,
    #[serde(skip)]
    pub token_hash: String,
    pub scopes: serde_json::Value,
    #[default]
    pub access_mode: String,
    #[default]
    pub scoped_directory_ids: serde_json::Value,
    #[default]
    pub allow_model_training: bool,
    pub max_uses: Option<i32>,
    #[default]
    pub use_count: i32,
    pub last_used_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl ApiPersonalToken {
    pub fn active() -> Condition {
        ApiPersonalToken::revoked_at.is_null()
    }
}

pub struct ApiPersonalTokenPolicy;

#[policy]
impl ApiPersonalTokenPolicy {
    pub fn view(user: &User, token: &ApiPersonalToken) -> bool {
        user.id == token.user_id
    }

    pub fn delete(user: &User, token: &ApiPersonalToken) -> bool {
        user.id == token.user_id
    }
}

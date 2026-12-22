use laravel::db::Condition;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "user_plans")]
pub struct UserPlan {
    pub id: i64,
    pub slug: String,
    pub name: String,
    #[default]
    pub description: String,
    #[default]
    pub is_default: bool,
    pub max_telegram_connections: i32,
    pub max_drives_per_connection: i32,
    pub max_channel_drives: i32,
    pub max_bot_connections: i32,
    pub max_concurrent_uploads: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many(foreign_key = "plan_id")]
    pub users: HasMany<User>,
}

impl UserPlan {
    pub fn default_plan() -> Condition {
        UserPlan::is_default.eq(true)
    }
}

#[model(table = "user_limit_overrides")]
pub struct UserLimitOverride {
    #[key]
    pub user_id: u64,
    pub max_telegram_connections: Option<i32>,
    pub max_drives_per_connection: Option<i32>,
    pub max_channel_drives: Option<i32>,
    pub max_bot_connections: Option<i32>,
    pub max_concurrent_uploads: Option<i32>,
    pub updated_by_user_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "updated_by_user_id")]
    pub updated_by: BelongsTo<Option<User>>,
}

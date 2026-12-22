use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "saved_file_searches")]
pub struct SavedFileSearch {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    pub kind: String,
    pub definition: serde_json::Value,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct SavedFileSearchPolicy;

#[policy]
impl SavedFileSearchPolicy {
    pub fn view(user: &User, search: &SavedFileSearch) -> bool {
        user.id == search.user_id
    }

    pub fn update(user: &User, search: &SavedFileSearch) -> bool {
        user.id == search.user_id
    }

    pub fn delete(user: &User, search: &SavedFileSearch) -> bool {
        user.id == search.user_id
    }
}

use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;

/// Immutable content identity; one object per independently verified transfer.
#[model]
pub struct StorageObject {
    pub id: i64,
    pub user_id: u64,
    pub original_name: String,
    pub size_bytes: i64,
    #[serde(skip)]
    pub sha256: Vec<u8>,
    pub mime_type: String,
    pub mime_source: String,
    pub verified_at: Timestamp,
    pub ordinary_catalog_eligible: Option<bool>,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "object_id")]
    pub files: HasMany<File>,
}

pub struct StorageObjectPolicy;

#[policy]
impl StorageObjectPolicy {
    pub fn view(user: &User, object: &StorageObject) -> bool {
        user.id == object.user_id
    }

    pub fn delete(user: &User, object: &StorageObject) -> bool {
        user.id == object.user_id
    }
}

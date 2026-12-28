use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "local_volume_objects")]
pub struct LocalVolumeObject {
    pub id: i64,
    pub user_id: u64,
    pub volume_key: String,
    pub object_key: String,
    pub file_id: Option<i64>,
    pub size_bytes: i64,
    pub sha256_hex: String,
    #[default]
    pub mime_type: String,
    #[default]
    pub verified_at: Timestamp,
    #[default]
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct LocalVolumeObjectPolicy;

#[policy]
impl LocalVolumeObjectPolicy {
    pub fn view(user: &User, object: &LocalVolumeObject) -> bool {
        user.id == object.user_id
    }

    pub fn delete(user: &User, object: &LocalVolumeObject) -> bool {
        user.id == object.user_id
    }
}

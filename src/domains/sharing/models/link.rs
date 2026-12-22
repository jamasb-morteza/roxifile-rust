use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::directory::Directory;
use crate::domains::identity::models::user::User;

#[model(table = "sharing_links")]
pub struct SharingLink {
    pub id: i64,
    pub owner_id: u64,
    pub target_kind: String,
    pub target_id: i64,
    pub audience: String,
    pub recipient_user_id: Option<u64>,
    #[serde(skip)]
    pub token_hash: String,
    #[serde(skip)]
    pub password_hash: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub max_downloads: Option<i32>,
    #[default]
    pub download_count: i32,
    #[default]
    pub allow_download: bool,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "owner_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_user_id")]
    pub recipient: BelongsTo<Option<User>>,
    #[has_many(foreign_key = "share_link_id")]
    pub save_requests: HasMany<SharingSaveRequest>,
}

impl SharingLink {
    pub fn active() -> Condition {
        SharingLink::revoked_at.is_null()
    }
}

pub struct SharingLinkPolicy;

#[policy]
impl SharingLinkPolicy {
    pub fn view(user: &User, link: &SharingLink) -> bool {
        user.id == link.owner_id || link.recipient_user_id == Some(user.id)
    }

    pub fn update(user: &User, link: &SharingLink) -> bool {
        user.id == link.owner_id
    }

    pub fn delete(user: &User, link: &SharingLink) -> bool {
        user.id == link.owner_id
    }
}

#[model(table = "sharing_save_requests")]
pub struct SharingSaveRequest {
    pub id: i64,
    pub share_link_id: i64,
    pub source_owner_id: u64,
    pub source_file_id: i64,
    pub recipient_user_id: u64,
    pub destination_directory_id: Option<i64>,
    pub copied_name: String,
    pub size_bytes: i64,
    pub expected_sha256: String,
    #[default]
    pub status: String,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "share_link_id")]
    pub share_link: BelongsTo<SharingLink>,
    #[belongs_to(foreign_key = "source_owner_id")]
    pub source_owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_user_id")]
    pub recipient_user: BelongsTo<User>,
    #[belongs_to(foreign_key = "destination_directory_id")]
    pub destination_directory: BelongsTo<Option<Directory>>,
}

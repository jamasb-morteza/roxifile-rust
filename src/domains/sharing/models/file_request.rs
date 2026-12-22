use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::directory::Directory;
use crate::domains::identity::models::user::User;

#[model(table = "sharing_file_requests")]
pub struct SharingFileRequest {
    pub id: i64,
    pub owner_id: u64,
    pub directory_id: Option<i64>,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    #[serde(skip)]
    pub password_hash: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub max_submissions: Option<i32>,
    #[default]
    pub submission_count: i32,
    pub max_total_bytes: Option<i64>,
    #[default]
    pub used_bytes: i64,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "owner_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to]
    pub directory: BelongsTo<Option<Directory>>,
    #[has_many(foreign_key = "request_id")]
    pub submissions: HasMany<SharingFileRequestSubmission>,
}

impl SharingFileRequest {
    pub fn active() -> Condition {
        SharingFileRequest::revoked_at.is_null()
    }
}

pub struct SharingFileRequestPolicy;

#[policy]
impl SharingFileRequestPolicy {
    pub fn view(user: &User, request: &SharingFileRequest) -> bool {
        user.id == request.owner_id
    }

    pub fn update(user: &User, request: &SharingFileRequest) -> bool {
        user.id == request.owner_id
    }

    pub fn delete(user: &User, request: &SharingFileRequest) -> bool {
        user.id == request.owner_id
    }
}

#[model(table = "sharing_file_request_submissions")]
pub struct SharingFileRequestSubmission {
    pub id: i64,
    pub request_id: i64,
    #[serde(skip)]
    pub receipt_hash: String,
    pub filename: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub submitted_by_user_id: Option<u64>,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "request_id")]
    pub request: BelongsTo<SharingFileRequest>,
    #[belongs_to(foreign_key = "submitted_by_user_id")]
    pub submitted_by: BelongsTo<Option<User>>,
}

use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;
use crate::domains::protection::models::device::ProtectionDevice;

#[model(table = "sharing_encrypted_grants")]
pub struct SharingEncryptedGrant {
    pub id: i64,
    pub owner_id: u64,
    pub file_id: i64,
    pub recipient_user_id: u64,
    pub recipient_device_id: i64,
    pub recipient_fingerprint: String,
    #[serde(skip)]
    pub header_b64: String,
    #[serde(skip)]
    pub wrapped_key_envelope: serde_json::Value,
    #[serde(skip)]
    pub replay_nonce: String,
    pub expires_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    #[default]
    pub access_count: i32,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "owner_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to]
    pub file: BelongsTo<File>,
    #[belongs_to(foreign_key = "recipient_user_id")]
    pub recipient_user: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_device_id")]
    pub recipient_device: BelongsTo<ProtectionDevice>,
}

impl SharingEncryptedGrant {
    pub fn active() -> Condition {
        SharingEncryptedGrant::revoked_at.is_null()
    }
}

pub struct SharingEncryptedGrantPolicy;

#[policy]
impl SharingEncryptedGrantPolicy {
    pub fn view(user: &User, grant: &SharingEncryptedGrant) -> bool {
        user.id == grant.owner_id || user.id == grant.recipient_user_id
    }

    pub fn consume(user: &User, grant: &SharingEncryptedGrant) -> bool {
        user.id == grant.recipient_user_id && grant.revoked_at.is_none()
    }

    pub fn delete(user: &User, grant: &SharingEncryptedGrant) -> bool {
        user.id == grant.owner_id
    }
}

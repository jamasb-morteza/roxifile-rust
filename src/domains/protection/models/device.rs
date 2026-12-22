use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::identity::models::user::User;
use crate::domains::sharing::models::encrypted_grant::SharingEncryptedGrant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProtectionDeviceStatus {
    PendingProof,
    Active,
    Rotated,
    Revoked,
}

#[model(table = "protection_devices")]
pub struct ProtectionDevice {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    pub fingerprint: String,
    #[serde(skip)]
    pub public_key_spki: String,
    #[default]
    pub algorithm: String,
    #[default]
    pub status: ProtectionDeviceStatus,
    #[serde(skip)]
    pub challenge_nonce: Option<String>,
    pub challenge_expires_at: Option<Timestamp>,
    pub verified_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub rotated_from_device_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "rotated_from_device_id")]
    pub rotated_from_device: BelongsTo<Option<ProtectionDevice>>,
    #[has_many(foreign_key = "recipient_device_id")]
    pub trusted_by: HasMany<ProtectionTrustedRecipient>,
    #[has_many(foreign_key = "recipient_device_id")]
    pub encrypted_grants: HasMany<SharingEncryptedGrant>,
}

impl ProtectionDevice {
    pub fn active() -> Condition {
        ProtectionDevice::status.eq(ProtectionDeviceStatus::Active) & ProtectionDevice::revoked_at.is_null()
    }
}

pub struct ProtectionDevicePolicy;

#[policy]
impl ProtectionDevicePolicy {
    pub fn view(user: &User, device: &ProtectionDevice) -> bool {
        user.id == device.user_id
    }

    pub fn update(user: &User, device: &ProtectionDevice) -> bool {
        user.id == device.user_id
    }

    pub fn delete(user: &User, device: &ProtectionDevice) -> bool {
        user.id == device.user_id
    }
}

#[model(table = "protection_trusted_recipients")]
pub struct ProtectionTrustedRecipient {
    pub id: i64,
    pub user_id: u64,
    pub recipient_user_id: u64,
    pub recipient_device_id: i64,
    pub verified_fingerprint: String,
    pub label: Option<String>,
    #[default]
    pub trusted_at: Timestamp,
    pub revoked_at: Option<Timestamp>,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_user_id")]
    pub recipient_user: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_device_id")]
    pub recipient_device: BelongsTo<ProtectionDevice>,
}

impl ProtectionTrustedRecipient {
    pub fn active() -> Condition {
        ProtectionTrustedRecipient::revoked_at.is_null()
    }
}

pub struct ProtectionTrustedRecipientPolicy;

#[policy]
impl ProtectionTrustedRecipientPolicy {
    pub fn view(user: &User, recipient: &ProtectionTrustedRecipient) -> bool {
        user.id == recipient.user_id
    }

    pub fn delete(user: &User, recipient: &ProtectionTrustedRecipient) -> bool {
        user.id == recipient.user_id
    }
}

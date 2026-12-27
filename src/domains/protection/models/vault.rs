use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;
use crate::domains::telegram::models::managed::ManagedTelegramDrive;

#[model(table = "managed_protection_vault_envelopes")]
pub struct ManagedProtectionVaultEnvelope {
    pub id: i64,
    pub user_id: u64,
    pub drive_id: i64,
    #[serde(skip)]
    pub envelope_json: String,
    #[default]
    pub created_at: Timestamp,
    #[default]
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "drive_id")]
    pub drive: BelongsTo<ManagedTelegramDrive>,
}

pub struct ManagedProtectionVaultEnvelopePolicy;

#[policy]
impl ManagedProtectionVaultEnvelopePolicy {
    pub fn view(user: &User, envelope: &ManagedProtectionVaultEnvelope) -> bool {
        user.id == envelope.user_id
    }

    pub fn update(user: &User, envelope: &ManagedProtectionVaultEnvelope) -> bool {
        user.id == envelope.user_id
    }

    pub fn delete(user: &User, envelope: &ManagedProtectionVaultEnvelope) -> bool {
        user.id == envelope.user_id
    }
}

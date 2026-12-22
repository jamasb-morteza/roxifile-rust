use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "account_administrators")]
pub struct AccountAdministrator {
    #[key]
    pub user_id: u64,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "account_google_identities")]
pub struct AccountGoogleIdentity {
    #[key]
    pub subject: String,
    pub user_id: u64,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "account_telegram_identities")]
pub struct AccountTelegramIdentity {
    #[key]
    pub user_id: u64,
    pub telegram_user_id: Option<i64>,
    pub username: Option<String>,
    pub first_name: String,
    pub last_name: Option<String>,
    pub photo_url: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "account_telegram_login_codes")]
pub struct AccountTelegramLoginCode {
    pub id: i64,
    pub user_id: u64,
    pub telegram_user_id: Option<i64>,
    pub purpose: String,
    #[serde(skip)]
    pub code_hash: String,
    #[default]
    pub attempts: i32,
    pub expires_at: Timestamp,
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub target_username: Option<String>,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "account_telegram_bot_verifications")]
pub struct AccountTelegramBotVerification {
    pub id: i64,
    pub user_id: u64,
    #[serde(skip)]
    pub token_hash: String,
    pub telegram_user_id: Option<i64>,
    pub telegram_chat_id: Option<i64>,
    pub telegram_username: Option<String>,
    pub telegram_first_name: Option<String>,
    pub telegram_last_name: Option<String>,
    #[serde(skip)]
    pub code_hash: Option<String>,
    pub code_issued_at: Option<Timestamp>,
    pub code_expires_at: Option<Timestamp>,
    #[default]
    pub attempts: i32,
    pub expires_at: Timestamp,
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "account_totp_factors")]
pub struct AccountTotpFactor {
    #[key]
    pub user_id: u64,
    #[serde(skip)]
    pub secret_base32: String,
    pub confirmed_at: Option<Timestamp>,
    pub last_used_step: Option<i64>,
    #[default]
    #[serde(skip)]
    pub recovery_hashes: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "account_passkeys")]
pub struct AccountPasskey {
    pub id: i64,
    pub user_id: u64,
    pub label: String,
    pub credential_id: String,
    #[serde(skip)]
    pub public_key_spki_b64: String,
    #[default]
    pub sign_count: i64,
    #[default]
    pub transports: serde_json::Value,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct AccountPasskeyPolicy;

#[policy]
impl AccountPasskeyPolicy {
    pub fn view(user: &User, passkey: &AccountPasskey) -> bool {
        user.id == passkey.user_id
    }

    pub fn delete(user: &User, passkey: &AccountPasskey) -> bool {
        user.id == passkey.user_id
    }
}

#[model(table = "account_passkey_challenges")]
pub struct AccountPasskeyChallenge {
    pub id: i64,
    pub user_id: Option<u64>,
    pub purpose: String,
    #[serde(skip)]
    pub challenge_b64: String,
    pub expires_at: Timestamp,
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<Option<User>>,
}

#[model(table = "account_security_audit_logs")]
pub struct AccountSecurityAuditLog {
    pub id: i64,
    pub actor_user_id: Option<u64>,
    pub target_user_id: Option<u64>,
    pub event_type: String,
    pub summary: String,
    #[default]
    pub metadata: serde_json::Value,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "actor_user_id")]
    pub actor: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "target_user_id")]
    pub target: BelongsTo<Option<User>>,
}

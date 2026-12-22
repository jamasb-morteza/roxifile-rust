use laravel::model::{BelongsTo, HasMany, HasOne, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;
use crate::domains::telegram::models::session::TelegramSession;
use crate::domains::transfers::models::transfer::UploadTransfer;

#[model(table = "managed_telegram_accounts")]
pub struct ManagedTelegramAccount {
    pub id: i64,
    pub session_id: i64,
    pub owner_user_id: u64,
    pub telegram_account_id: i64,
    #[default]
    pub state: String,
    #[default]
    pub label: String,
    #[default]
    pub username: String,
    pub username_verified_at: Option<Timestamp>,
    #[default]
    pub quota_mib: i64,
    #[default]
    pub max_file_mib: i64,
    #[default]
    pub max_users: i64,
    #[default]
    pub allow_channel_drives: bool,
    #[default]
    pub allow_inbox: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
    #[has_many(foreign_key = "managed_account_id")]
    pub pairings: HasMany<ManagedTelegramPairing>,
    #[has_many(foreign_key = "managed_account_id")]
    pub drives: HasMany<ManagedTelegramDrive>,
    #[has_one(foreign_key = "managed_account_id")]
    pub update_cursor: HasOne<Option<ManagedTelegramUpdateCursor>>,
}

#[model(table = "managed_telegram_pairings")]
pub struct ManagedTelegramPairing {
    pub id: i64,
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub user_id: u64,
    #[serde(skip)]
    pub code_digest: String,
    #[default]
    pub state: String,
    pub peer_id: Option<i64>,
    pub expires_at: Timestamp,
    pub observed_at: Option<Timestamp>,
    pub confirmed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "pairing_id")]
    pub drives: HasMany<ManagedTelegramDrive>,
}

#[model(table = "managed_telegram_drives")]
pub struct ManagedTelegramDrive {
    pub id: i64,
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub user_id: u64,
    pub peer_id: i64,
    pub pairing_id: i64,
    #[default]
    pub generation: i64,
    pub label: String,
    pub quota_bytes: i64,
    pub max_file_bytes: i64,
    #[default]
    pub state: String,
    #[default]
    pub destination_kind: String,
    pub destination_chat_id: Option<i64>,
    pub effective_target_id: i64,
    pub destination_title: Option<String>,
    pub rights_verified_at: Option<Timestamp>,
    pub permission_lost_at: Option<Timestamp>,
    pub permission_loss_reason: Option<String>,
    pub recovery_requested_at: Option<Timestamp>,
    #[default]
    pub inbox_enabled: bool,
    pub inbox_directory_id: Option<i64>,
    #[default]
    pub inbox_cursor_message_id: i32,
    pub inbox_last_drained_at: Option<Timestamp>,
    pub inbox_last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
    #[belongs_to(foreign_key = "pairing_id")]
    pub pairing: BelongsTo<ManagedTelegramPairing>,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "drive_id")]
    pub inbox_receipts: HasMany<ManagedTelegramInboxReceipt>,
    #[has_many(foreign_key = "drive_id")]
    pub uploads: HasMany<ManagedTelegramUpload>,
}

#[model(table = "managed_telegram_channel_challenges")]
pub struct ManagedTelegramChannelChallenge {
    pub id: i64,
    pub pairing_id: i64,
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub user_id: u64,
    pub peer_id: i64,
    pub label: String,
    #[serde(skip)]
    pub code_digest: String,
    #[default]
    pub state: String,
    pub channel_chat_id: Option<i64>,
    pub channel_title: Option<String>,
    #[default]
    pub owner_verified: bool,
    #[default]
    pub service_rights_verified: bool,
    #[default]
    pub channel_private_verified: bool,
    pub expires_at: Timestamp,
    pub observed_at: Option<Timestamp>,
    pub confirmed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "pairing_id")]
    pub pairing: BelongsTo<ManagedTelegramPairing>,
    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "managed_telegram_inbox_receipts")]
pub struct ManagedTelegramInboxReceipt {
    pub id: i64,
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub drive_id: i64,
    pub drive_generation: i64,
    pub user_id: u64,
    pub peer_kind: String,
    pub peer_id: i64,
    pub message_id: i32,
    pub document_id: Option<i64>,
    #[default]
    pub dc_id: i32,
    pub filename: String,
    #[default]
    pub mime_type: String,
    pub size_bytes: i64,
    #[default]
    pub media_kind: String,
    #[default]
    pub is_protected_payload: bool,
    #[default]
    pub state: String,
    pub transfer_id: Option<i64>,
    pub file_id: Option<i64>,
    pub failure_reason: Option<String>,
    pub message_date: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
    #[belongs_to(foreign_key = "drive_id")]
    pub drive: BelongsTo<ManagedTelegramDrive>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "managed_telegram_update_cursors")]
pub struct ManagedTelegramUpdateCursor {
    #[key]
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub pts: i32,
    #[default]
    pub qts: i32,
    pub date: i32,
    #[default]
    pub seq: i32,
    #[default]
    pub resync_required: bool,
    pub last_polled_at: Option<Timestamp>,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
}

#[model(table = "managed_telegram_uploads")]
pub struct ManagedTelegramUpload {
    #[key]
    pub transfer_id: i64,
    pub user_id: u64,
    pub drive_id: i64,
    pub generation: i64,
    pub managed_account_id: i64,
    pub session_id: i64,
    pub telegram_account_id: i64,
    pub peer_id: i64,
    pub dc_id: i32,
    #[default]
    pub destination_kind: String,
    pub destination_chat_id: Option<i64>,
    pub effective_target_id: i64,
    #[default]
    pub origin: String,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "transfer_id")]
    pub transfer: BelongsTo<UploadTransfer>,
    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
    #[belongs_to(foreign_key = "drive_id")]
    pub drive: BelongsTo<ManagedTelegramDrive>,
    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<TelegramSession>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

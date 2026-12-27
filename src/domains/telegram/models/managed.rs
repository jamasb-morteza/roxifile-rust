use laravel::db::Condition;
use laravel::model::{BelongsTo, HasMany, HasOne, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::identity::models::user::User;
use crate::domains::telegram::models::session::TelegramSession;
use crate::domains::transfers::models::transfer::UploadTransfer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramAccountState {
    Paused,
    Pairing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramPairingState {
    Issued,
    Observed,
    Paired,
    Canceled,
    Expired,
    Revoked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramDriveState {
    Active,
    PermissionLost,
    Revoked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramDestinationKind {
    DirectUser,
    Channel,
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramDeletionPolicy {
    RetainTelegram,
    DeleteTelegram,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramGroupGrantScope {
    Family,
    Workspace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramGroupGrantRole {
    Viewer,
    Uploader,
    Manager,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramGroupGrantState {
    Active,
    Revoked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramUploadOrigin {
    TusUpload,
    InboxReference,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramInboxDuplicatePolicy {
    Skip,
    KeepBoth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramInboxReceiptState {
    Pending,
    Imported,
    SourceMissing,
    QuotaExceeded,
    SkippedOversize,
    SkippedProtected,
    SkippedEcho,
    SkippedDuplicate,
    SkippedRule,
    Failed,
}

#[model(table = "managed_telegram_accounts")]
pub struct ManagedTelegramAccount {
    pub id: i64,
    pub session_id: i64,
    pub owner_user_id: u64,
    pub telegram_account_id: i64,
    #[default]
    pub state: ManagedTelegramAccountState,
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
    pub allow_group_drives: bool,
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

impl ManagedTelegramAccount {
    pub fn pairing() -> Condition {
        ManagedTelegramAccount::state.eq(ManagedTelegramAccountState::Pairing)
    }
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
    pub state: ManagedTelegramPairingState,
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
    pub state: ManagedTelegramDriveState,
    #[default]
    pub destination_kind: ManagedTelegramDestinationKind,
    #[default]
    pub deletion_policy: ManagedTelegramDeletionPolicy,
    pub workspace_id: Option<i64>,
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
    #[default]
    pub inbox_import_documents: bool,
    #[default]
    pub inbox_import_audio: bool,
    #[default]
    pub inbox_import_video: bool,
    #[default]
    pub inbox_import_photos: bool,
    #[default]
    pub inbox_project_music: bool,
    #[default]
    pub inbox_project_gallery: bool,
    #[default]
    pub inbox_duplicate_policy: ManagedTelegramInboxDuplicatePolicy,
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
    pub group_grants: HasMany<ManagedTelegramGroupGrant>,
    #[has_many(foreign_key = "drive_id")]
    pub uploads: HasMany<ManagedTelegramUpload>,
}

impl ManagedTelegramDrive {
    pub fn active() -> Condition {
        ManagedTelegramDrive::state.eq(ManagedTelegramDriveState::Active)
    }

    pub fn usable() -> Condition {
        ManagedTelegramDrive::state.is_in([
            ManagedTelegramDriveState::Active,
            ManagedTelegramDriveState::PermissionLost,
        ])
    }

    pub fn channels() -> Condition {
        ManagedTelegramDrive::destination_kind.eq(ManagedTelegramDestinationKind::Channel)
    }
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

#[model(table = "managed_telegram_group_challenges")]
pub struct ManagedTelegramGroupChallenge {
    pub id: i64,
    pub pairing_id: i64,
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub user_id: u64,
    pub peer_id: i64,
    pub label: String,
    #[default]
    pub deletion_policy: ManagedTelegramDeletionPolicy,
    pub workspace_id: Option<i64>,
    #[serde(skip)]
    pub code_digest: String,
    #[default]
    pub state: String,
    pub group_chat_id: Option<i64>,
    pub group_title: Option<String>,
    #[default]
    pub owner_verified: bool,
    #[default]
    pub service_rights_verified: bool,
    #[default]
    pub group_private_verified: bool,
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

#[model(table = "managed_telegram_group_grants")]
pub struct ManagedTelegramGroupGrant {
    pub id: i64,
    pub drive_id: i64,
    pub owner_user_id: u64,
    pub grantee_user_id: u64,
    pub scope: ManagedTelegramGroupGrantScope,
    pub workspace_id: Option<i64>,
    pub role: ManagedTelegramGroupGrantRole,
    #[default]
    pub state: ManagedTelegramGroupGrantState,
    pub granted_by_user_id: u64,
    pub revoked_by_user_id: Option<u64>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "drive_id")]
    pub drive: BelongsTo<ManagedTelegramDrive>,
    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "grantee_user_id")]
    pub grantee: BelongsTo<User>,
}

#[model(table = "managed_telegram_inbox_receipts")]
pub struct ManagedTelegramInboxReceipt {
    pub id: i64,
    pub managed_account_id: i64,
    pub service_session_id: i64,
    pub drive_id: i64,
    pub drive_generation: i64,
    pub user_id: u64,
    pub peer_kind: ManagedTelegramDestinationKind,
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
    pub audio_title: Option<String>,
    pub audio_artist: Option<String>,
    #[default]
    pub audio_duration_seconds: i32,
    #[default]
    pub state: ManagedTelegramInboxReceiptState,
    pub transfer_id: Option<i64>,
    pub file_id: Option<i64>,
    pub music_track_id: Option<i64>,
    #[default]
    pub gallery_projected: bool,
    pub duplicate_of_file_id: Option<i64>,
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
    pub destination_kind: ManagedTelegramDestinationKind,
    pub destination_chat_id: Option<i64>,
    pub effective_target_id: i64,
    #[default]
    pub origin: ManagedTelegramUploadOrigin,
    pub grant_id: Option<i64>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramOutboxEventType {
    PairingObserved,
    DriveActivated,
    AccessRevoked,
    InboxImported,
    TransferVerified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramOutboxState {
    Pending,
    Processed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramAlertSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramAlertCategory {
    Capacity,
    Health,
    Permissions,
    Reconciliation,
    Hooks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ManagedTelegramAlertState {
    Open,
    Acknowledged,
    Resolved,
}

#[model(table = "managed_telegram_outbox_events")]
pub struct ManagedTelegramOutboxEvent {
    pub id: i64,
    pub event_key: String,
    pub event_type: ManagedTelegramOutboxEventType,
    pub user_id: u64,
    pub managed_account_id: Option<i64>,
    pub drive_id: Option<i64>,
    pub resource_id: i64,
    pub payload_json: String,
    #[default]
    pub state: ManagedTelegramOutboxState,
    #[default]
    pub attempts: i16,
    #[default]
    pub available_at: Timestamp,
    pub processed_at: Option<Timestamp>,
    pub last_error: Option<String>,
    #[default]
    pub audit_done: bool,
    #[default]
    pub cache_done: bool,
    #[default]
    pub broadcast_done: bool,
    #[default]
    pub webhooks_done: bool,
    #[default]
    pub created_at: Timestamp,
    #[default]
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<Option<ManagedTelegramAccount>>,
    #[belongs_to(foreign_key = "drive_id")]
    pub drive: BelongsTo<Option<ManagedTelegramDrive>>,
}

#[model(table = "managed_telegram_reconciliation_runs")]
pub struct ManagedTelegramReconciliationRun {
    pub id: i64,
    pub triggered_by_user_id: Option<u64>,
    #[default]
    pub accounts_checked: i32,
    #[default]
    pub drives_checked: i32,
    #[default]
    pub stale_workspace_grants_revoked: i32,
    #[default]
    pub expired_challenges_swept: i32,
    #[default]
    pub permission_lost_drives: i32,
    #[default]
    pub quota_drift_accounts: i32,
    #[default]
    pub alerts_raised: i32,
    pub summary_json: String,
    #[default]
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "triggered_by_user_id")]
    pub triggered_by: BelongsTo<Option<User>>,
}

#[model(table = "managed_telegram_operational_alerts")]
pub struct ManagedTelegramOperationalAlert {
    pub id: i64,
    pub managed_account_id: i64,
    pub owner_user_id: u64,
    pub alert_key: String,
    pub severity: ManagedTelegramAlertSeverity,
    pub category: ManagedTelegramAlertCategory,
    pub message: String,
    #[default]
    pub state: ManagedTelegramAlertState,
    pub notified_at: Option<Timestamp>,
    pub acknowledged_at: Option<Timestamp>,
    pub resolved_at: Option<Timestamp>,
    #[default]
    pub created_at: Timestamp,
    #[default]
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "managed_account_id")]
    pub managed_account: BelongsTo<ManagedTelegramAccount>,
    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
}

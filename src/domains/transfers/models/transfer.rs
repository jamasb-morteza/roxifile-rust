use laravel::auth::policy;
use laravel::model::{BelongsTo, HasOne, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::domains::catalog::models::directory::Directory;
use crate::domains::identity::models::user::User;
use crate::domains::storage::models::storage_object::StorageObject;
use crate::domains::telegram::models::managed::ManagedTelegramUpload;
use crate::domains::telegram::models::session::TelegramUploadBinding;

#[model(table = "upload_transfers")]
pub struct UploadTransfer {
    pub id: i64,
    pub user_id: u64,
    pub total_bytes: i64,
    #[default]
    pub ingress_bytes: i64,
    #[default]
    pub confirmed_bytes: i64,
    pub part_size: i64,
    pub part_count: i64,
    pub window_width: i32,
    #[default]
    pub generation: i64,
    #[default]
    pub fence: i64,
    pub lease_owner: Option<String>,
    pub lease_expires_at: Option<Timestamp>,
    #[default]
    pub state: String,
    pub provider_upload_id: Option<String>,
    pub file_identifier: Option<String>,
    #[default]
    pub retry_count: i32,
    pub retry_at: Option<Timestamp>,
    pub retry_class: Option<String>,
    pub destination_verified_at: Option<Timestamp>,
    #[default]
    pub spool_state: String,
    pub publication_key: Option<String>,
    pub destination_key: Option<String>,
    #[serde(skip)]
    pub source_digest: Option<Vec<u8>>,
    #[serde(skip)]
    pub verified_digest: Option<Vec<u8>>,
    pub verified_bytes: Option<i64>,
    pub cancellation_settled_at: Option<Timestamp>,
    pub cleanup_requested_at: Option<Timestamp>,
    pub cleaned_at: Option<Timestamp>,
    pub spool_key: Option<Uuid>,
    #[default]
    pub tus_enabled: bool,
    #[default]
    pub tus_id: Uuid,
    pub tus_expires_at: Option<Timestamp>,
    #[default]
    pub tus_metadata: String,
    pub tus_terminated_at: Option<Timestamp>,
    #[default]
    pub ingress_fence: i64,
    pub ingress_lease_owner: Option<String>,
    pub ingress_lease_expires_at: Option<Timestamp>,
    pub target_directory_id: Option<i64>,
    pub telegram_message_id: Option<i32>,
    #[default]
    pub ingress_integrity: String,
    pub manual_retry_fence: Option<i64>,
    #[serde(skip)]
    pub protected_header: Option<Vec<u8>>,
    #[serde(skip)]
    pub expected_ciphertext_sha256: Option<Vec<u8>>,
    #[serde(skip)]
    pub protected_filename: Option<String>,
    #[serde(skip)]
    pub protected_metadata: Option<serde_json::Value>,
    pub protected_plaintext_mime: Option<String>,
    pub protected_size_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub protected_verified_sha256: Option<Vec<u8>>,
    pub protected_checksum_verified_at: Option<Timestamp>,
    #[default]
    pub protected_size_only_legacy: bool,
    #[serde(skip)]
    pub protected_committed_sha256: Option<Vec<u8>>,
    #[default]
    pub protected_resume_legacy: bool,
    pub ordinary_catalog_eligible: Option<bool>,
    pub concurrency_observation: Option<serde_json::Value>,
    pub concurrency_observed_at: Option<Timestamp>,
    pub concurrency_generation: Option<i64>,
    pub concurrency_fence: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "target_directory_id")]
    pub target_directory: BelongsTo<Option<Directory>>,
    #[has_one(foreign_key = "id")]
    pub storage_object: HasOne<Option<StorageObject>>,
    #[has_one(foreign_key = "transfer_id")]
    pub telegram_binding: HasOne<Option<TelegramUploadBinding>>,
    #[has_one(foreign_key = "transfer_id")]
    pub managed_upload: HasOne<Option<ManagedTelegramUpload>>,
}

pub struct UploadTransferPolicy;

#[policy]
impl UploadTransferPolicy {
    pub fn view(user: &User, transfer: &UploadTransfer) -> bool {
        user.id == transfer.user_id
    }

    pub fn update(user: &User, transfer: &UploadTransfer) -> bool {
        user.id == transfer.user_id
    }

    pub fn delete(user: &User, transfer: &UploadTransfer) -> bool {
        user.id == transfer.user_id
    }
}

#[model(table = "download_cache")]
pub struct DownloadCache {
    #[key]
    pub object_id: i64,
    pub user_id: u64,
    pub total_bytes: i64,
    #[default]
    pub confirmed_bytes: i64,
    #[default]
    pub state: String,
    #[default]
    pub fence: i64,
    #[default]
    pub failures: i32,
    pub retry_at: Option<Timestamp>,
    pub updated_at: Timestamp,
    #[default]
    pub last_access_at: Timestamp,
    #[default]
    pub removal_requested: bool,
    pub concurrency_observation: Option<serde_json::Value>,
    pub concurrency_observed_at: Option<Timestamp>,
    pub concurrency_fence: Option<i64>,

    #[belongs_to(foreign_key = "object_id")]
    pub storage_object: BelongsTo<StorageObject>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

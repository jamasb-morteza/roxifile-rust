use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::identity::models::user::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeshPlatform {
    Linux,
    Windows,
    Macos,
    Android,
    Ios,
    Nas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeshConnectionType {
    Offline,
    Lan,
    Direct,
    Relay,
    HttpsWss,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeshTransferStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeshTransferPriority {
    Low,
    Normal,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeshClipboardContentKind {
    Text,
    Link,
    EncryptedBlob,
}

#[model(table = "mesh_devices")]
pub struct MeshDevice {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    pub platform: MeshPlatform,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    #[default]
    pub connection_type: MeshConnectionType,
    #[serde(skip)]
    pub auth_token_hash: String,
    #[serde(skip)]
    pub public_key_spki: Option<String>,
    pub last_seen_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    #[default]
    pub lan_addrs: serde_json::Value,
    #[default]
    pub quic_protocol_version: i32,
    pub qos_sample: Option<serde_json::Value>,
    pub qos_sampled_at: Option<Timestamp>,
    pub qos_session: Option<String>,
    #[default]
    pub lan_protocol_version: i32,
    #[serde(skip)]
    pub lan_public_key: Option<String>,
    #[default]
    pub control_session_required: bool,
    #[serde(skip)]
    pub control_session_hash: Option<String>,
    pub control_session_expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "device_id")]
    pub shared_roots: HasMany<MeshSharedRoot>,
    #[has_many(foreign_key = "to_device_id")]
    pub signals: HasMany<MeshSignal>,
    #[has_many(foreign_key = "device_id")]
    pub indexed_entries: HasMany<MeshIndexedEntry>,
    #[has_many(foreign_key = "device_id")]
    pub mobile_backup_policies: HasMany<MeshMobileBackupPolicy>,
}

impl MeshDevice {
    pub fn active() -> Condition {
        MeshDevice::revoked_at.is_null()
    }
}

pub struct MeshDevicePolicy;

#[policy]
impl MeshDevicePolicy {
    pub fn view(user: &User, device: &MeshDevice) -> bool {
        user.id == device.user_id
    }

    pub fn update(user: &User, device: &MeshDevice) -> bool {
        user.id == device.user_id
    }

    pub fn delete(user: &User, device: &MeshDevice) -> bool {
        user.id == device.user_id
    }
}

#[factory(MeshDevice)]
pub struct MeshDeviceFactory;

impl MeshDeviceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<MeshDevice> {
        let n = fake.unique().number::<u32>(1..999_999);
        create!(MeshDevice {
            user: User::factory(),
            name: format!("Mesh Device {n}"),
            platform: MeshPlatform::Linux,
            auth_token_hash: format!("{n:064x}"),
        })
    }

    pub fn revoked(self) -> Self {
        self.state(|device, _| device.revoked_at(laravel::now()))
    }
}

#[model(table = "mesh_pairing_tokens")]
pub struct MeshPairingToken {
    pub id: i64,
    pub user_id: u64,
    pub label: String,
    pub platform: MeshPlatform,
    #[serde(skip)]
    pub code_hash: String,
    pub expires_at: Timestamp,
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "mesh_shared_roots")]
pub struct MeshSharedRoot {
    pub id: i64,
    pub device_id: i64,
    pub user_id: u64,
    pub label: String,
    #[default]
    pub root_kind: String,
    pub mount_identity: Option<String>,
    pub relative_label_path: String,
    #[default]
    pub allow_read: bool,
    #[default]
    pub allow_write: bool,
    #[default]
    pub allow_delete: bool,
    pub total_bytes: Option<i64>,
    pub free_bytes: Option<i64>,
    #[default]
    pub available: bool,
    pub last_synced_at: Option<Timestamp>,
    pub capacity_reported_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "device_id")]
    pub device: BelongsTo<MeshDevice>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl MeshSharedRoot {
    pub fn ready() -> Condition {
        MeshSharedRoot::available.eq(true)
    }
}

pub struct MeshSharedRootPolicy;

#[policy]
impl MeshSharedRootPolicy {
    pub fn view(user: &User, root: &MeshSharedRoot) -> bool {
        user.id == root.user_id
    }

    pub fn update(user: &User, root: &MeshSharedRoot) -> bool {
        user.id == root.user_id
    }

    pub fn delete(user: &User, root: &MeshSharedRoot) -> bool {
        user.id == root.user_id
    }
}

#[model(table = "mesh_transfers")]
pub struct MeshTransfer {
    pub id: i64,
    pub user_id: u64,
    pub source_device_id: i64,
    pub source_root_id: i64,
    pub source_path: String,
    pub dest_device_id: i64,
    pub dest_root_id: i64,
    pub dest_path: String,
    pub size_bytes: Option<i64>,
    #[default]
    pub transferred_bytes: i64,
    pub expected_sha256: Option<String>,
    pub verified_sha256: Option<String>,
    #[serde(skip)]
    pub ticket_secret: Option<String>,
    #[serde(skip)]
    pub ticket_hash: String,
    #[default]
    pub transport_mode: String,
    #[default]
    pub status: MeshTransferStatus,
    pub error_message: Option<String>,
    pub expires_at: Timestamp,
    pub completed_at: Option<Timestamp>,
    pub publication_authorized_at: Option<Timestamp>,
    pub reserved_bytes: Option<i64>,
    pub reserved_volume: Option<String>,
    pub reserved_root_identity: Option<String>,
    pub reserved_at: Option<Timestamp>,
    #[default]
    pub priority: MeshTransferPriority,
    #[default]
    pub lan_scoped: bool,
    #[serde(skip)]
    pub lan_source_key: Option<String>,
    #[serde(skip)]
    pub lan_dest_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "source_device_id")]
    pub source_device: BelongsTo<MeshDevice>,
    #[belongs_to(foreign_key = "dest_device_id")]
    pub destination_device: BelongsTo<MeshDevice>,
}

impl MeshTransfer {
    pub fn in_flight() -> Condition {
        MeshTransfer::status.is_in([MeshTransferStatus::Pending, MeshTransferStatus::InProgress])
    }

    pub fn completed() -> Condition {
        MeshTransfer::status.eq(MeshTransferStatus::Completed)
    }
}

#[model(table = "mesh_signals")]
pub struct MeshSignal {
    pub id: i64,
    pub user_id: u64,
    pub from_device_id: Option<i64>,
    pub to_device_id: Option<i64>,
    pub transfer_id: Option<i64>,
    pub signal_kind: String,
    pub payload: serde_json::Value,
    pub consumed_at: Option<Timestamp>,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "from_device_id")]
    pub from_device: BelongsTo<Option<MeshDevice>>,
    #[belongs_to(foreign_key = "to_device_id")]
    pub to_device: BelongsTo<Option<MeshDevice>>,
}

#[model(table = "mesh_clipboard_items")]
pub struct MeshClipboardItem {
    pub id: i64,
    pub user_id: u64,
    pub source_device_id: Option<i64>,
    pub target_device_id: Option<i64>,
    #[default]
    pub content_kind: MeshClipboardContentKind,
    #[serde(skip)]
    pub body: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "source_device_id")]
    pub source_device: BelongsTo<Option<MeshDevice>>,
}

#[model(table = "mesh_indexed_entries")]
pub struct MeshIndexedEntry {
    pub id: i64,
    pub user_id: u64,
    pub device_id: i64,
    pub root_id: i64,
    pub relative_path: String,
    pub file_name: String,
    pub mime_type: Option<String>,
    pub size_bytes: i64,
    pub sha256_hex: Option<String>,
    pub modified_at_unix: i64,
    #[default]
    pub is_directory: bool,
    #[default]
    pub indexed_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "device_id")]
    pub device: BelongsTo<MeshDevice>,
    #[belongs_to(foreign_key = "root_id")]
    pub root: BelongsTo<MeshSharedRoot>,
}

#[model(table = "mesh_mobile_backup_policies")]
pub struct MeshMobileBackupPolicy {
    pub id: i64,
    pub user_id: u64,
    pub device_id: i64,
    pub source_root_id: i64,
    #[default]
    pub enabled: bool,
    pub destination_kind: String,
    pub destination_telegram_session_id: Option<i64>,
    pub destination_s3_connection_id: Option<i64>,
    pub destination_mesh_device_id: Option<i64>,
    pub destination_mesh_root_id: Option<i64>,
    #[default]
    pub wifi_only: bool,
    #[default]
    pub charging_only: bool,
    #[default]
    pub min_battery_percent: i16,
    #[default]
    pub include_videos: bool,
    pub last_synced_at: Option<Timestamp>,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "device_id")]
    pub device: BelongsTo<MeshDevice>,
}

#[model(table = "mesh_qos_policy")]
pub struct MeshQosPolicy {
    pub id: i16,
    #[default]
    pub revision: i64,
    #[default]
    pub global_limit: i64,
    #[default]
    pub account_limit: i64,
    #[default]
    pub direction_limit: i64,
    #[default]
    pub peer_limit: i64,
    #[default]
    pub free_reserve_mib: i64,
    #[default]
    pub upload_mib: i64,
    #[default]
    pub download_mib: i64,
    #[default]
    pub adaptive_enabled: bool,
    #[default]
    pub fleet_mib: i64,
}

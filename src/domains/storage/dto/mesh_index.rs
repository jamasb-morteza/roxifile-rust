use laravel::validation::Validate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Validate)]
pub struct MeshIndexEntryInput {
    pub relative_path: String,
    pub mime_type: Option<String>,
    pub size_bytes: i64,
    pub sha256_hex: Option<String>,
    pub modified_at_unix: i64,
    #[serde(default)]
    pub is_directory: bool,
}

#[derive(Clone, Debug)]
pub struct SyncMeshIndexDto {
    pub root_id: i64,
    pub upserts: Vec<MeshIndexEntryInput>,
    pub deletes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SyncMeshIndexReport {
    pub root_id: String,
    pub upserted: usize,
    pub deleted: usize,
}

#[derive(Clone, Debug)]
pub struct MeshIndexSearchQuery {
    pub q: Option<String>,
    pub device_id: Option<i64>,
    pub root_id: Option<i64>,
    pub mime_prefix: Option<String>,
    pub only_online: bool,
    pub limit: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshIndexedEntrySummary {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub root_id: String,
    pub root_label: String,
    pub relative_path: String,
    pub file_name: String,
    pub mime_type: Option<String>,
    pub size_bytes: String,
    pub sha256_hex: Option<String>,
    pub modified_at_unix: String,
    pub is_directory: bool,
    pub indexed_at_unix: String,
    pub device_online: bool,
    pub root_available: bool,
    pub content_reachable: bool,
    pub has_verified_backup_copy: bool,
}

#[derive(Clone, Debug)]
pub struct UpsertMobileBackupPolicyDto {
    pub device_id: i64,
    pub source_root_id: i64,
    pub enabled: bool,
    pub destination_kind: String,
    pub destination_telegram_session_id: Option<i64>,
    pub destination_s3_connection_id: Option<i64>,
    pub destination_mesh_device_id: Option<i64>,
    pub destination_mesh_root_id: Option<i64>,
    pub wifi_only: bool,
    pub charging_only: bool,
    pub min_battery_percent: i16,
    pub include_videos: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct MobileBackupPolicySummary {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub source_root_id: String,
    pub source_root_label: String,
    pub enabled: bool,
    pub destination_kind: String,
    pub destination_telegram_session_id: Option<String>,
    pub destination_s3_connection_id: Option<String>,
    pub destination_mesh_device_id: Option<String>,
    pub destination_mesh_root_id: Option<String>,
    pub wifi_only: bool,
    pub charging_only: bool,
    pub min_battery_percent: i16,
    pub include_videos: bool,
    pub pending_media_count: String,
    pub last_synced_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentPhotoBackupManifest {
    pub policies: Vec<MobileBackupPolicySummary>,
    pub backed_up_sha256_hex: Vec<String>,
}

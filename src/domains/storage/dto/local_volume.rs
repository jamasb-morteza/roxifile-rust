use crate::domains::storage::services::providers::ProviderExtensionPoint;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalVolumeStatusSummary {
    pub enabled: bool,
    pub healthy: bool,
    pub readonly: bool,
    pub require_existing_marker: bool,
    pub label: String,
    pub volume_key: Option<String>,
    pub used_bytes: String,
    pub max_bytes: String,
    pub disk_total_bytes: Option<String>,
    pub disk_free_bytes: Option<String>,
    pub object_count: i64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalVolumeObjectSummary {
    pub id: String,
    pub volume_key: String,
    pub object_key: String,
    pub file_id: Option<String>,
    pub size_bytes: String,
    pub sha256_hex: String,
    pub mime_type: String,
    pub verified_at_unix: String,
    pub created_at_unix: String,
    pub download_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalVolumeOverview {
    pub volume: LocalVolumeStatusSummary,
    pub objects: Vec<LocalVolumeObjectSummary>,
    pub extension_points: Vec<ProviderExtensionPoint>,
}

#[derive(Clone, Debug)]
pub struct StoreLocalVolumeObjectInput {
    pub file_id: i64,
    pub object_key: Option<String>,
}

pub struct LocalVolumeDownload {
    pub object_key: String,
    pub mime_type: String,
    pub sha256_hex: String,
    pub total_size: u64,
    pub start: u64,
    pub end: u64,
    pub is_partial: bool,
    pub bytes: Vec<u8>,
}

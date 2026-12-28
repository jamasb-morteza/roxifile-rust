use crate::domains::storage::{
    dto::{mesh::MeshDeviceSummary, s3::S3ConnectionSummary},
    services::providers::{ProviderCapabilities, ProviderExtensionPoint},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TelegramTargetSummary {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub account_id: Option<String>,
    pub home_dc: Option<i32>,
    pub destination_kind: String,
    pub quota_bytes: Option<String>,
    pub max_upload_bytes: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderCapabilitiesOverview {
    pub capabilities: Vec<ProviderCapabilities>,
    pub extension_points: Vec<ProviderExtensionPoint>,
    pub telegram_connections: Vec<TelegramTargetSummary>,
    pub s3_connections: Vec<S3ConnectionSummary>,
    pub mesh_devices: Vec<MeshDeviceSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CrossProviderTransferSummary {
    pub id: String,
    pub request_id: String,
    pub operation: String,
    pub source_kind: String,
    pub source_ref: String,
    pub source_file_id: Option<String>,
    pub destination_kind: String,
    pub destination_ref: String,
    pub destination_object_key: Option<String>,
    pub destination_file_id: Option<String>,
    pub bytes_total: String,
    pub bytes_transferred: String,
    pub source_sha256: Option<String>,
    pub destination_sha256: Option<String>,
    pub verified: bool,
    pub status: String,
    pub error_message: Option<String>,
    pub created_at_unix: String,
    pub completed_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CrossWorkerBatchReport {
    pub processed: usize,
    pub completed: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct S3ReplicaSummary {
    pub id: String,
    pub s3_connection_id: String,
    pub file_id: Option<String>,
    pub object_key: String,
    pub size_bytes: String,
    pub sha256_hex: String,
    pub verified_at_unix: String,
}

#[derive(Clone, Debug)]
pub struct CreateCrossTransferDto {
    pub request_id: String,
    pub operation: String,
    pub source_kind: String,
    pub source_file_id: Option<i64>,
    pub source_connection_id: Option<i64>,
    pub source_object_key: Option<String>,
    pub source_device_id: Option<i64>,
    pub source_root_id: Option<i64>,
    pub destination_kind: String,
    pub destination_connection_id: Option<i64>,
    pub destination_object_key: Option<String>,
    pub destination_device_id: Option<i64>,
    pub destination_root_id: Option<i64>,
    pub destination_directory_id: Option<i64>,
    pub destination_name: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct DeviceTransfer {
    pub publish_authorized: bool,
    pub id: i64,
    pub request_id: String,
    pub root_id: i64,
    pub root_identity: String,
    pub direction: &'static str,
    pub path: String,
    pub offset: i64,
    pub size_bytes: i64,
    pub sha256: Option<String>,
}

pub(crate) struct DeviceChunk {
    pub request_id: String,
    pub root_identity: String,
    pub action: String,
    pub offset: i64,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub data: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct DeviceAck {
    pub offset: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

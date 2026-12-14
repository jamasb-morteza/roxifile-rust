use super::cross_provider::ProviderCapabilitiesOverview;
use crate::domains::storage::actions::quota::Usage;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StorageSelectionSummary {
    pub default_provider: String,
    pub default_telegram_session_id: Option<String>,
    pub default_s3_connection_id: Option<String>,
    pub default_mesh_device_id: Option<String>,
    pub default_mesh_root_id: Option<String>,
    pub updated_at_unix: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UpdateStorageSelectionDto {
    pub default_provider: String,
    pub telegram_session_id: Option<i64>,
    pub s3_connection_id: Option<i64>,
    pub mesh_device_id: Option<i64>,
    pub mesh_root_id: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TelegramConnectionQuotaSummary {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub used_bytes: String,
    pub quota_bytes: Option<String>,
    pub remaining_bytes: Option<String>,
    pub max_upload_bytes: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct S3ConnectionQuotaSummary {
    pub id: String,
    pub label: String,
    pub bucket: String,
    pub enabled: bool,
    pub replica_count: String,
    pub used_bytes: String,
    pub quota_bytes: Option<String>,
    pub remaining_bytes: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshRootQuotaSummary {
    pub device_id: String,
    pub device_name: String,
    pub root_id: String,
    pub label: String,
    pub online: bool,
    pub available: bool,
    pub total_bytes: Option<String>,
    pub free_bytes: Option<String>,
    pub used_bytes: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MultiProviderQuotaSummary {
    pub telegram_account: Usage,
    pub telegram_connections: Vec<TelegramConnectionQuotaSummary>,
    pub s3_connections: Vec<S3ConnectionQuotaSummary>,
    pub mesh_roots: Vec<MeshRootQuotaSummary>,
    pub total_s3_bytes: String,
    pub total_mesh_used_bytes: String,
    pub total_tracked_bytes: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderTargetHealth {
    pub provider_kind: &'static str,
    pub target_id: String,
    pub label: String,
    pub status: &'static str,
    pub detail: Option<String>,
    pub last_checked_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderKindHealthSummary {
    pub provider_kind: &'static str,
    pub status: &'static str,
    pub total: usize,
    pub healthy: usize,
    pub degraded: usize,
    pub unavailable: usize,
    pub targets: Vec<ProviderTargetHealth>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MultiProviderHealthReport {
    pub overall_status: &'static str,
    pub checked_at_unix: String,
    pub providers: Vec<ProviderKindHealthSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct S3ReplicaReconciliationEntry {
    pub replica_id: String,
    pub s3_connection_id: String,
    pub file_id: Option<String>,
    pub object_key: String,
    pub size_bytes: String,
    pub sha256_hex: String,
    pub findings: Vec<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TransferReconciliationEntry {
    pub transfer_id: String,
    pub request_id: String,
    pub operation: String,
    pub source_kind: String,
    pub destination_kind: String,
    pub status: String,
    pub verified: bool,
    pub findings: Vec<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MultiProviderReconciliationReport {
    pub healthy: bool,
    pub catalog_entries_scanned: usize,
    pub catalog_findings_count: usize,
    pub catalog_has_more: bool,
    pub s3_replicas_scanned: usize,
    pub s3_replica_findings: Vec<S3ReplicaReconciliationEntry>,
    pub transfers_scanned: usize,
    pub transfer_findings: Vec<TransferReconciliationEntry>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReplicaVerificationReport {
    pub replica_id: String,
    pub s3_connection_id: String,
    pub object_key: String,
    pub verified: bool,
    pub remote_exists: bool,
    pub expected_size_bytes: String,
    pub remote_size_bytes: Option<String>,
    pub expected_sha256: String,
    pub actual_sha256: Option<String>,
    pub findings: Vec<&'static str>,
    pub verified_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackupManifestReplica {
    pub replica_id: String,
    pub s3_connection_id: String,
    pub bucket: String,
    pub object_key: String,
    pub size_bytes: String,
    pub sha256_hex: String,
    pub verified_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackupManifestFile {
    pub file_id: String,
    pub name: String,
    pub directory_id: Option<String>,
    pub current_version: i32,
    pub size_bytes: String,
    pub sha256_hex: String,
    pub mime_type: Option<String>,
    pub has_telegram_binding: bool,
    pub s3_replicas: Vec<BackupManifestReplica>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackupManifest {
    pub schema_version: &'static str,
    pub generated_at_unix: String,
    pub owner_id: String,
    pub default_selection: StorageSelectionSummary,
    pub file_count: usize,
    pub replica_count: usize,
    pub manifest_sha256: String,
    pub files: Vec<BackupManifestFile>,
}

#[derive(Clone, Debug)]
pub struct RecoverReplicaDto {
    pub request_id: String,
    pub destination_telegram_session_id: Option<i64>,
    pub destination_directory_id: Option<i64>,
    pub destination_name: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MultiProviderOverview {
    pub capabilities: ProviderCapabilitiesOverview,
    pub selection: StorageSelectionSummary,
    pub quotas: MultiProviderQuotaSummary,
    pub health: MultiProviderHealthReport,
}

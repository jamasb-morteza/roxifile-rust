use super::connections::{ConnectionRoute, TelegramConnectionItem};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct TelegramConnectionEventItem {
    pub id: String,
    pub event_kind: String,
    pub severity: String,
    pub reason_code: Option<String>,
    pub summary: String,
    pub metadata: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssignedProxySummary {
    pub id: String,
    pub name: String,
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub enabled: bool,
    pub position: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionDependencySummary {
    pub drives_count: i64,
    pub channel_drives_count: i64,
    pub uploaded_files_count: i64,
    pub active_uploads_count: i64,
    pub indexed_documents_count: i64,
    pub media_chats_count: i64,
    pub active_grants_count: i64,
    pub pending_invites_count: i64,
    pub vault_envelopes_count: i64,
    pub recovery_receipts_count: i64,
    pub pool_memberships_count: i64,
    pub backup_policies_count: i64,
    pub is_default_provider_preference: bool,
    pub is_managed_service: bool,
    pub is_system_messaging: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SafeDeleteStatus {
    pub allowed: bool,
    pub reasons: Vec<String>,
    pub purge_synced_index_allowed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsolidationCandidate {
    pub id: String,
    pub label: String,
    pub state: String,
    pub home_dc: Option<i32>,
    pub drive_count: i64,
}

#[derive(Debug, Serialize)]
pub struct TelegramConnectionDetails {
    pub connection: TelegramConnectionItem,
    pub created_at: String,
    pub proxies: Vec<AssignedProxySummary>,
    pub route: ConnectionRoute,
    pub dependencies: ConnectionDependencySummary,
    pub safe_delete: SafeDeleteStatus,
    pub can_change_account: bool,
    pub consolidation_targets: Vec<ConsolidationCandidate>,
    pub events: Vec<TelegramConnectionEventItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsolidationTransferCounts {
    pub drives: i64,
    pub merged_drives: i64,
    pub upload_bindings: i64,
    pub indexed_documents: i64,
    pub deduplicated_documents: i64,
    pub media_chats: i64,
    pub storage_preferences: i64,
    pub backup_policies: i64,
    pub pool_memberships: i64,
    pub vault_envelopes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsolidationSessionRef {
    pub id: String,
    pub label: String,
    pub state: String,
    pub home_dc: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsolidationPreview {
    pub eligible: bool,
    pub blockers: Vec<String>,
    pub source: ConsolidationSessionRef,
    pub target: ConsolidationSessionRef,
    pub shared_account_id: Option<String>,
    pub will_transfer: ConsolidationTransferCounts,
    pub remaining_recovery_receipts: i64,
}

#[derive(Debug, Clone)]
pub struct TransferDependenciesDto {
    pub target_session_id: i64,
    pub expected_account_id: i64,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsolidationResult {
    pub source_session_id: String,
    pub target_session_id: String,
    pub shared_account_id: String,
    pub transferred: ConsolidationTransferCounts,
    pub remaining_recovery_receipts: i64,
    pub source_safe_delete: SafeDeleteStatus,
}

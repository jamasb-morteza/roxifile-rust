use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedHookKind {
    PairingObserved,
    DriveActivated,
    AccessRevoked,
    InboxImported,
    TransferVerified,
}

impl ManagedHookKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PairingObserved => "pairing_observed",
            Self::DriveActivated => "drive_activated",
            Self::AccessRevoked => "access_revoked",
            Self::InboxImported => "inbox_imported",
            Self::TransferVerified => "transfer_verified",
        }
    }

    pub const fn webhook_event_name(self) -> &'static str {
        match self {
            Self::PairingObserved => "managed.pairing.observed",
            Self::DriveActivated => "managed.drive.activated",
            Self::AccessRevoked => "managed.access.revoked",
            Self::InboxImported => "managed.inbox.imported",
            Self::TransferVerified => "managed.transfer.verified",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ManagedOutboxDispatchReport {
    pub claimed: usize,
    pub processed: usize,
    pub retrying: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedAccountCapacitySummary {
    pub id: String,
    pub label: String,
    pub state: String,
    pub healthy: bool,
    pub username_verified: bool,
    pub used_bytes: String,
    pub pending_bytes: String,
    pub per_user_quota_bytes: String,
    pub service_quota_bytes: Option<String>,
    pub fleet_ceiling_bytes: String,
    pub storage_utilization_percent: u32,
    pub active_beneficiaries: i64,
    pub max_users: i64,
    pub permission_lost_drives: i64,
    pub drive_quota_overages: i64,
    pub outbox_pending: i64,
    pub outbox_failed: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedOperationalAlertSummary {
    pub id: String,
    pub managed_account_id: String,
    pub alert_key: String,
    pub severity: String,
    pub category: String,
    pub message: String,
    pub state: String,
    pub created_at_unix: String,
    pub acknowledged_at_unix: Option<String>,
    pub resolved_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedReconciliationRunSummary {
    pub id: String,
    pub accounts_checked: i32,
    pub drives_checked: i32,
    pub stale_workspace_grants_revoked: i32,
    pub expired_challenges_swept: i32,
    pub permission_lost_drives: i32,
    pub quota_drift_accounts: i32,
    pub alerts_raised: i32,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackupChecklistItem {
    pub key: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedOpsOverview {
    pub accounts: Vec<ManagedAccountCapacitySummary>,
    pub alerts: Vec<ManagedOperationalAlertSummary>,
    pub recent_runs: Vec<ManagedReconciliationRunSummary>,
    pub outbox_pending: i64,
    pub outbox_failed: i64,
    pub backup_checklist: Vec<BackupChecklistItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedBackupDriveEntry {
    pub drive_id: String,
    pub label: String,
    pub destination_kind: String,
    pub state: String,
    pub deletion_policy: String,
    pub has_private_vault: bool,
    pub used_bytes: String,
    pub quota_bytes: String,
    pub file_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedBackupFileEntry {
    pub file_id: String,
    pub drive_id: String,
    pub name: String,
    pub size_bytes: String,
    pub mime_type: String,
    pub sha256_hex: Option<String>,
    pub is_protected: bool,
    pub origin: String,
    pub created_at_unix: String,
    pub download_path: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedBackupSummary {
    pub drive_count: usize,
    pub file_count: usize,
    pub total_bytes: String,
    pub protected_file_count: usize,
    pub vault_count: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedBackupExport {
    pub format: String,
    pub exported_at_unix: String,
    pub availability_notice: String,
    pub summary: ManagedBackupSummary,
    pub drives: Vec<ManagedBackupDriveEntry>,
    pub files: Vec<ManagedBackupFileEntry>,
}

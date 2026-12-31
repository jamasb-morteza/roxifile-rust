use super::account::{TelegramConnectionSummary, WebSession};
use super::billing::BillingExportSummary;
use crate::domains::storage::dto::s3::S3ConnectionSummary;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SecurityAuditItem {
    pub id: String,
    pub event_type: String,
    pub summary: String,
    pub created_at_unix: String,
    pub actor_is_self: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveShareSummary {
    pub id: String,
    pub target_kind: String,
    pub target_id: String,
    pub audience: String,
    pub allow_download: bool,
    pub download_count: i32,
    pub max_downloads: Option<i32>,
    pub expires_at_unix: Option<String>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrustedRecipientSummary {
    pub id: String,
    pub recipient_user_id: String,
    pub recipient_device_id: String,
    pub verified_fingerprint: String,
    pub label: Option<String>,
    pub trusted_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProtectionDeviceSummary {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub algorithm: String,
    pub status: String,
    pub verified_at_unix: Option<String>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountSecurityOverview {
    pub session_inventory_supported: bool,
    pub sessions: Vec<WebSession>,
    pub telegram_connections: Vec<TelegramConnectionSummary>,
    pub active_shares: Vec<ActiveShareSummary>,
    pub trusted_recipients: Vec<TrustedRecipientSummary>,
    pub protection_devices: Vec<ProtectionDeviceSummary>,
    pub audit_events: Vec<SecurityAuditItem>,
    pub deletion_blockers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportProfile {
    pub id: String,
    pub name: String,
    pub email: String,
    pub verified: bool,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportSummary {
    pub directories: usize,
    pub files: usize,
    pub protected_files: usize,
    pub playlists: usize,
    pub share_links: usize,
    pub workspaces: usize,
    pub telegram_connections: usize,
    pub s3_connections: usize,
    pub protection_devices: usize,
    pub trusted_recipients: usize,
    pub security_events: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportDirectory {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub trashed: bool,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportFile {
    pub id: String,
    pub name: String,
    pub original_name: Option<String>,
    pub directory_id: Option<String>,
    pub size_bytes: String,
    pub sha256_hex: String,
    pub mime_type: String,
    pub provider: String,
    pub protected: bool,
    pub favorite: bool,
    pub trashed: bool,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportPlaylist {
    pub id: String,
    pub name: String,
    pub visibility: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportWorkspace {
    pub id: String,
    pub name: String,
    pub role: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreatorMonetizationExportSummary {
    pub curator_handle: Option<String>,
    pub curator_verification_status: Option<String>,
    pub creator_offers_count: i64,
    pub creator_purchases_count: i64,
    pub curator_supports_sent_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountDataExport {
    pub format: String,
    pub exported_at_unix: String,
    pub profile: ExportProfile,
    pub summary: ExportSummary,
    pub directories: Vec<ExportDirectory>,
    pub files: Vec<ExportFile>,
    pub playlists: Vec<ExportPlaylist>,
    pub share_links: Vec<ActiveShareSummary>,
    pub workspaces: Vec<ExportWorkspace>,
    pub telegram_connections: Vec<TelegramConnectionSummary>,
    pub s3_connections: Vec<S3ConnectionSummary>,
    pub protection_devices: Vec<ProtectionDeviceSummary>,
    pub trusted_recipients: Vec<TrustedRecipientSummary>,
    pub recent_security_events: Vec<SecurityAuditItem>,
    pub billing: Option<BillingExportSummary>,
    pub creator_monetization: Option<CreatorMonetizationExportSummary>,
}

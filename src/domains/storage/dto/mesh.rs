use laravel::validation::Validate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const ALLOWED_PLATFORMS: [&str; 6] = ["linux", "windows", "macos", "android", "ios", "nas"];
pub const ALLOWED_ROOT_KINDS: [&str; 6] = [
    "internal_drive",
    "external_drive",
    "removable",
    "nas",
    "mobile_storage",
    "directory",
];
pub const ALLOWED_CONNECTION_TYPES: [&str; 5] = ["offline", "lan", "direct", "relay", "https_wss"];

#[derive(Clone, Debug, Serialize)]
pub struct StorageProviderDescriptor {
    pub id: String,
    pub provider_kind: String,
    pub name: String,
    pub platform: String,
    pub online: bool,
    pub connection_type: String,
    pub can_read: bool,
    pub can_write: bool,
    pub can_delete: bool,
    pub supports_range_read: bool,
    pub supports_resumable_write: bool,
    pub supports_direct_p2p: bool,
    pub total_bytes: Option<String>,
    pub free_bytes: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshPairingTokenSummary {
    pub id: String,
    pub label: String,
    pub platform: String,
    pub expires_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedMeshPairing {
    pub token: MeshPairingTokenSummary,
    pub pairing_code: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshSharedRootSummary {
    pub id: String,
    pub device_id: String,
    pub label: String,
    pub root_kind: String,
    pub mount_identity: Option<String>,
    pub relative_label_path: String,
    pub allow_read: bool,
    pub allow_write: bool,
    pub allow_delete: bool,
    pub total_bytes: Option<String>,
    pub free_bytes: Option<String>,
    pub available: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshDeviceSummary {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    pub connection_type: String,
    pub online: bool,
    pub revoked: bool,
    pub last_seen_unix: Option<String>,
    pub roots: Vec<MeshSharedRootSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompletedMeshPairing {
    pub device: MeshDeviceSummary,
    pub auth_token: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RotatedMeshDeviceToken {
    pub device_id: String,
    pub auth_token: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct StorageNetworkOverview {
    pub providers: Vec<StorageProviderDescriptor>,
    pub devices: Vec<MeshDeviceSummary>,
    pub active_pairings: Vec<MeshPairingTokenSummary>,
}

#[derive(Clone, Copy, Debug)]
pub struct AuthenticatedMeshDevice {
    pub device_id: i64,
    pub user_id: i64,
}

#[derive(Clone, Debug, Deserialize, Validate)]
pub struct MeshRootCapacityReport {
    pub root_id: i64,
    #[serde(default)]
    pub mount_identity: Option<String>,
    #[serde(default)]
    pub total_bytes: Option<i64>,
    #[serde(default)]
    pub free_bytes: Option<i64>,
    #[serde(default = "default_available")]
    pub available: bool,
}

fn default_available() -> bool {
    true
}

pub struct DeviceHeartbeatDto {
    pub connection_type: String,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    pub roots: Vec<MeshRootCapacityReport>,
}

pub struct CreateSharedRootDto {
    pub label: String,
    pub root_kind: String,
    pub relative_label_path: String,
    pub mount_identity: Option<String>,
    pub allow_read: bool,
    pub allow_write: bool,
    pub allow_delete: bool,
}

pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

pub fn validate_label(raw: &str, field: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid {field}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_platform(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_PLATFORMS.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported device platform."));
    }
    Ok(normalized)
}

pub fn validate_root_kind(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_ROOT_KINDS.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported storage root kind."));
    }
    Ok(normalized)
}

pub fn validate_connection_type(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_CONNECTION_TYPES.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported mesh connection type."));
    }
    Ok(normalized)
}

/// Validates a strictly confined shared-root path: rejects empty strings, control/NUL characters,
/// leading slashes, backslashes, Windows drive prefixes (e.g. `C:`), and `.` or `..` segments.
pub fn validate_confined_relative_path(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 255 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid confined shared path."));
    }
    if trimmed.starts_with('/') || trimmed.contains('\\') || trimmed.contains(':') {
        return Err(laravel::abort_with(
            422,
            "Shared root path must be relative without absolute prefixes or backslashes.",
        ));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(laravel::abort_with(
            422,
            "Windows drive prefixes are not permitted in confined paths.",
        ));
    }
    let normalized_segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    if normalized_segments.is_empty()
        || normalized_segments
            .iter()
            .any(|seg| *seg == "." || *seg == ".." || seg.contains('\0'))
    {
        return Err(laravel::abort_with(
            422,
            "Shared root path cannot traverse parent directories.",
        ));
    }
    Ok(normalized_segments.join("/"))
}

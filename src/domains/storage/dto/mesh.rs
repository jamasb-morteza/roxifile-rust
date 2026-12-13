use std::net::SocketAddr;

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
pub const ALLOWED_TRANSPORT_MODES: [&str; 4] = ["lan_direct", "iroh_p2p", "webrtc", "relay"];
pub const ALLOWED_TRANSFER_STATUSES: [&str; 5] = ["pending", "in_progress", "completed", "failed", "cancelled"];
pub const ALLOWED_SIGNAL_KINDS: [&str; 5] = ["webrtc_offer", "webrtc_answer", "webrtc_ice", "iroh_addr", "lan_hint"];
pub const ALLOWED_CLIPBOARD_KINDS: [&str; 3] = ["text", "link", "encrypted_blob"];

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

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshDeviceSummary {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    pub lan_addrs: Vec<String>,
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
pub struct MeshTransferSummary {
    pub priority: String,
    pub id: String,
    pub source_device_id: String,
    pub source_device_name: String,
    pub source_root_id: String,
    pub source_path: String,
    pub dest_device_id: String,
    pub dest_device_name: String,
    pub dest_root_id: String,
    pub dest_path: String,
    pub size_bytes: Option<String>,
    pub transferred_bytes: String,
    pub expected_sha256: Option<String>,
    pub verified_sha256: Option<String>,
    pub transport_mode: String,
    pub status: String,
    pub publication_authorized: bool,
    pub lan_scoped: bool,
    pub error_message: Option<String>,
    pub expires_at_unix: String,
    pub created_at_unix: String,
    pub completed_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentPendingTransfer {
    pub lan_authenticated: bool,
    pub local_lan_public_key: Option<String>,
    pub peer_lan_public_key: Option<String>,
    pub lan_scoped: bool,
    pub priority: String,
    pub id: String,
    pub role: String,
    pub source_device_id: String,
    pub source_root_id: String,
    pub source_path: String,
    pub dest_device_id: String,
    pub dest_root_id: String,
    pub dest_path: String,
    pub peer_device_id: String,
    pub peer_lan_addrs: Vec<String>,
    pub peer_iroh_node_id: Option<String>,
    pub peer_relay_url: Option<String>,
    pub size_bytes: Option<String>,
    pub transferred_bytes: String,
    pub expected_sha256: Option<String>,
    pub transport_mode: String,
    pub status: String,
    pub transfer_ticket: String,
    pub expires_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshSignalSummary {
    pub id: String,
    pub from_device_id: Option<String>,
    pub to_device_id: Option<String>,
    pub transfer_id: Option<String>,
    pub signal_kind: String,
    pub payload: serde_json::Value,
    pub expires_at_unix: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshClipboardItemSummary {
    pub id: String,
    pub source_device_id: Option<String>,
    pub source_device_name: Option<String>,
    pub target_device_id: Option<String>,
    pub content_kind: String,
    pub body: String,
    pub expires_at_unix: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct StorageNetworkOverview {
    pub providers: Vec<StorageProviderDescriptor>,
    pub devices: Vec<MeshDeviceSummary>,
    pub active_pairings: Vec<MeshPairingTokenSummary>,
    pub transfers: Vec<MeshTransferSummary>,
    pub clipboard_items: Vec<MeshClipboardItemSummary>,
    pub s3_connections: Vec<super::s3::S3ConnectionSummary>,
}

#[derive(Clone, Copy, Debug)]
pub struct AuthenticatedMeshDevice {
    pub device_id: i64,
    pub user_id: i64,
    pub credential_digest: [u8; 32],
    pub control_session_digest: Option<[u8; 32]>,
}
impl AuthenticatedMeshDevice {
    pub fn credential_hash(&self) -> String {
        self.credential_digest.iter().map(|b| format!("{b:02x}")).collect()
    }
    pub fn control_session_hash(&self) -> Option<String> {
        self.control_session_digest
            .map(|digest| digest.iter().map(|b| format!("{b:02x}")).collect())
    }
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
    pub control_session_proof: Option<String>,
    pub control_session_timestamp: Option<i64>,
    pub lan_public_key: Option<String>,
    pub lan_key_proof: Option<String>,
    pub lan_protocol_version: Option<i32>,
    pub qos_session: Option<String>,
    pub qos_sample: Option<super::mesh_qos::AgentQosSample>,
    pub quic_protocol_version: Option<i32>,
    pub connection_type: String,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    pub lan_addrs: Vec<String>,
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

pub struct CreateMeshTransferDto {
    pub priority: Option<String>,
    pub source_device_id: i64,
    pub source_root_id: i64,
    pub source_path: String,
    pub dest_device_id: i64,
    pub dest_root_id: i64,
    pub dest_path: String,
    pub size_bytes: Option<i64>,
    pub expected_sha256: Option<String>,
    pub transport_mode: Option<String>,
}

pub struct UpdateMeshTransferProgressDto {
    pub status: String,
    pub transport_mode: Option<String>,
    pub transferred_bytes: i64,
    pub size_bytes: Option<i64>,
    pub verified_sha256: Option<String>,
    pub error_message: Option<String>,
}

pub struct CreateMeshSignalDto {
    pub to_device_id: Option<i64>,
    pub transfer_id: Option<i64>,
    pub signal_kind: String,
    pub payload: serde_json::Value,
}

pub struct CreateMeshClipboardDto {
    pub target_device_id: Option<i64>,
    pub content_kind: String,
    pub body: String,
    pub ttl_seconds: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshStreamTarget {
    pub device_id: String,
    pub root_id: String,
    pub confined_path: String,
    pub online: bool,
    pub supports_webrtc: bool,
    pub lan_addrs: Vec<String>,
    pub iroh_node_id: Option<String>,
}

/// Parses an RFC 9110 `Range: bytes=<start>-[<end>]` header and rejects invalid/inverted bounds with `416`.
pub fn parse_http_byte_range(raw: Option<&str>) -> laravel::Result<Option<(u64, Option<u64>)>> {
    let Some(header) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let Some(spec) = header.strip_prefix("bytes=") else {
        return Err(laravel::abort_with(416, "Unsupported Range unit."));
    };
    if spec.contains(',') {
        return Err(laravel::abort_with(416, "Multi-range requests are not supported."));
    }
    let Some((start_s, end_s)) = spec.split_once('-') else {
        return Err(laravel::abort_with(416, "Malformed Range header."));
    };
    let start = start_s
        .trim()
        .parse::<u64>()
        .map_err(|_| laravel::abort_with(416, "Invalid Range start offset."))?;
    let end = if end_s.trim().is_empty() {
        None
    } else {
        let parsed = end_s
            .trim()
            .parse::<u64>()
            .map_err(|_| laravel::abort_with(416, "Invalid Range end offset."))?;
        if parsed < start {
            return Err(laravel::abort_with(416, "Range end precedes start offset."));
        }
        Some(parsed)
    };
    Ok(Some((start, end)))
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

fn validate_confined_path_with_limit(raw: &str, max_chars: usize, subject: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max_chars || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid confined {subject}.")));
    }
    if trimmed.starts_with('/') || trimmed.contains('\\') || trimmed.contains(':') {
        return Err(laravel::abort_with(
            422,
            format!("Confined {subject} must be relative without absolute prefixes or backslashes."),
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
            format!("Confined {subject} cannot traverse parent directories."),
        ));
    }
    Ok(normalized_segments.join("/"))
}

/// Validates a strictly confined shared-root path: rejects empty strings, control/NUL characters,
/// leading slashes, backslashes, Windows drive prefixes (e.g. `C:`), and `.` or `..` segments.
pub fn validate_confined_relative_path(raw: &str) -> laravel::Result<String> {
    validate_confined_path_with_limit(raw, 255, "shared root path")
}

pub fn validate_confined_transfer_path(raw: &str) -> laravel::Result<String> {
    validate_confined_path_with_limit(raw, 512, "transfer path")
}

pub fn validate_relay_url(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let url = url::Url::parse(raw.trim()).map_err(|_| laravel::abort_with(422, "Invalid mesh relay URL."))?;
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
        || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || url.port_or_known_default() == Some(0)
        || url.as_str().len() > 255
    {
        return Err(laravel::abort_with(
            422,
            "Relay must be an HTTPS origin (HTTP only for loopback QA).",
        ));
    }
    Ok(Some(url.to_string()))
}

pub fn validate_lan_addrs(addrs: &[String]) -> laravel::Result<Vec<String>> {
    let mut normalized = Vec::with_capacity(addrs.len().min(8));
    for raw in addrs.iter().take(8) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = trimmed
            .parse::<SocketAddr>()
            .map_err(|_| laravel::abort_with(422, "Invalid LAN socket address in heartbeat."))?;
        if parsed.port() == 0 {
            return Err(laravel::abort_with(422, "LAN socket port must be non-zero."));
        }
        let s = parsed.to_string();
        if !normalized.contains(&s) {
            normalized.push(s);
        }
    }
    Ok(normalized)
}

pub fn parse_lan_addrs_json(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw)
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.parse::<SocketAddr>().is_ok())
        .collect()
}

pub fn validate_transport_mode(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_TRANSPORT_MODES.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported mesh transport mode."));
    }
    Ok(normalized)
}

pub fn validate_transfer_status(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_TRANSFER_STATUSES.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported mesh transfer status."));
    }
    Ok(normalized)
}

pub fn validate_signal_kind(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_SIGNAL_KINDS.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported mesh signal kind."));
    }
    Ok(normalized)
}

pub fn validate_optional_sha256(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = val.to_ascii_lowercase();
    if lower.len() != 64 || !lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(laravel::abort_with(422, "Invalid SHA-256 digest."));
    }
    Ok(Some(lower))
}

pub fn validate_clipboard_kind(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !ALLOWED_CLIPBOARD_KINDS.contains(&normalized.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported clipboard content kind."));
    }
    Ok(normalized)
}

pub fn validate_clipboard_body(raw: &str) -> laravel::Result<String> {
    if raw.trim().is_empty() || raw.chars().count() > 65536 || raw.contains('\0') {
        return Err(laravel::abort_with(
            422,
            "Clipboard payload must be between 1 and 65,536 characters.",
        ));
    }
    Ok(raw.to_owned())
}

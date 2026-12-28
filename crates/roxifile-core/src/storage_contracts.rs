use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub provider_kind: String,
    pub label: String,
    pub random_access: bool,
    pub range_reads: bool,
    pub multipart_uploads: bool,
    pub resumable_uploads: bool,
    pub server_side_copy: bool,
    pub native_folders: bool,
    pub native_metadata: bool,
    pub remote_deletion: bool,
    pub max_object_size_bytes: Option<String>,
    pub integrity_verification: String,
    pub quota_discovery: bool,
}

pub fn capability_matrix() -> Vec<ProviderCapabilities> {
    vec![
        ProviderCapabilities {
            provider_kind: "telegram".to_owned(),
            label: "Telegram MTProto Storage".to_owned(),
            random_access: false,
            range_reads: true,
            multipart_uploads: true,
            resumable_uploads: true,
            server_side_copy: false,
            native_folders: false,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: Some("2147483648".to_string()),
            integrity_verification: "sha256_full_readback".to_owned(),
            quota_discovery: true,
        },
        ProviderCapabilities {
            provider_kind: "s3".to_owned(),
            label: "S3-Compatible Object Storage".to_owned(),
            random_access: true,
            range_reads: true,
            multipart_uploads: true,
            resumable_uploads: true,
            server_side_copy: false,
            native_folders: false,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: None,
            integrity_verification: "sha256_streaming_sigv4_readback".to_owned(),
            quota_discovery: false,
        },
        ProviderCapabilities {
            provider_kind: "mesh".to_owned(),
            label: "RoxiFile Storage Mesh".to_owned(),
            random_access: true,
            range_reads: true,
            multipart_uploads: false,
            resumable_uploads: true,
            server_side_copy: false,
            native_folders: true,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: None,
            integrity_verification: "sha256_quic_lan_p2p".to_owned(),
            quota_discovery: true,
        },
        ProviderCapabilities {
            provider_kind: "local".to_owned(),
            label: "Local Filesystem / Persistent Volume".to_owned(),
            random_access: true,
            range_reads: true,
            multipart_uploads: false,
            resumable_uploads: true,
            server_side_copy: true,
            native_folders: true,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: None,
            integrity_verification: "sha256_streaming_local_volume".to_owned(),
            quota_discovery: true,
        },
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderExtensionKind {
    WebDav,
    Sftp,
    RemoteDevice,
    Mesh,
    AdditionalCloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderLifecycleStatus {
    Active,
    DocumentedExtension,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderExtensionPoint {
    pub kind: ProviderExtensionKind,
    pub label: String,
    pub status: ProviderLifecycleStatus,
    pub auth_model: String,
    pub integrity_contract: String,
    pub transport_guard: String,
    pub config_contract: String,
    pub docs_anchor: String,
}

pub fn provider_extension_points() -> Vec<ProviderExtensionPoint> {
    vec![
        ProviderExtensionPoint {
            kind: ProviderExtensionKind::WebDav,
            label: "WebDAV".to_owned(),
            status: ProviderLifecycleStatus::DocumentedExtension,
            auth_model: "Encrypted-at-rest Basic or Bearer credential bound per owner".to_owned(),
            integrity_contract: "Streaming PUT + independent Range GET SHA-256 readback before completion".to_owned(),
            transport_guard: "HTTPS required, no URL userinfo, reject loopback/private/link-local hosts".to_owned(),
            config_contract: "WebDavExtensionConfig".to_owned(),
            docs_anchor: "docs/STORAGE-PROVIDERS.md#webdav-roxi-04e01".to_owned(),
        },
        ProviderExtensionPoint {
            kind: ProviderExtensionKind::Sftp,
            label: "SFTP".to_owned(),
            status: ProviderLifecycleStatus::DocumentedExtension,
            auth_model: "Owner-scoped SSH public key or secret credential with mandatory pinned host key".to_owned(),
            integrity_contract: "Temp upload + readback SHA-256 verification + atomic POSIX rename".to_owned(),
            transport_guard: "Reject loopback/private hosts and require pinned SHA256 host-key fingerprint (no TOFU)"
                .to_owned(),
            config_contract: "SftpExtensionConfig".to_owned(),
            docs_anchor: "docs/STORAGE-PROVIDERS.md#sftp-roxi-04e02".to_owned(),
        },
        ProviderExtensionPoint {
            kind: ProviderExtensionKind::RemoteDevice,
            label: "Remote Devices".to_owned(),
            status: ProviderLifecycleStatus::Active,
            auth_model: "Paired Ed25519 device identity with scoped shared root permissions".to_owned(),
            integrity_contract: "Enrolled root identity check, offset receipt, and full destination SHA-256".to_owned(),
            transport_guard: "HTTPS control plane + explicit device authorization and root confinement".to_owned(),
            config_contract: "MeshDevice / MeshSharedRoot".to_owned(),
            docs_anchor: "docs/STORAGE-PROVIDERS.md#remote-devices-and-mesh-roxi-04e03-04".to_owned(),
        },
        ProviderExtensionPoint {
            kind: ProviderExtensionKind::Mesh,
            label: "RoxiFile Mesh".to_owned(),
            status: ProviderLifecycleStatus::Active,
            auth_model: "Mutual pairing token exchange with revocable device credentials and QoS leases".to_owned(),
            integrity_contract: "Chunked P2P transfer with journaled destination SHA-256 receipt reconciliation"
                .to_owned(),
            transport_guard: "Authenticated QUIC/LAN transport with fail-closed bandwidth and root isolation"
                .to_owned(),
            config_contract: "crates/roxifile-mesh-core".to_owned(),
            docs_anchor: "docs/STORAGE-PROVIDERS.md#remote-devices-and-mesh-roxi-04e03-04".to_owned(),
        },
        ProviderExtensionPoint {
            kind: ProviderExtensionKind::AdditionalCloud,
            label: "Additional Cloud Storage".to_owned(),
            status: ProviderLifecycleStatus::DocumentedExtension,
            auth_model: "Provider-native scoped token or IAM role stored encrypted per owner".to_owned(),
            integrity_contract: "Streaming upload + independent digest readback before catalog commit".to_owned(),
            transport_guard: "HTTPS endpoint required, SSRF-guarded host checks, bounded retries".to_owned(),
            config_contract: "CloudStorageExtensionConfig".to_owned(),
            docs_anchor: "docs/STORAGE-PROVIDERS.md#additional-cloud-storage-roxi-04e05".to_owned(),
        },
    ]
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageObjectMetadata {
    pub object_key: String,
    pub size_bytes: u64,
    pub mime_type: String,
    pub sha256_hex: Option<String>,
    pub last_modified_unix: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderWriteReceipt {
    pub provider_kind: String,
    pub volume_key: Option<String>,
    pub object_key: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderQuotaSnapshot {
    pub used_bytes: u64,
    pub limit_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    pub disk_free_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderHealthSnapshot {
    pub provider_kind: String,
    pub healthy: bool,
    pub readonly: bool,
    pub volume_key: Option<String>,
    pub message: Option<String>,
}

pub fn validate_confined_object_key(raw: &str) -> Result<String, &'static str> {
    let key = raw.trim();
    if key.is_empty() || key.chars().count() > 512 {
        return Err("Invalid object key.");
    }
    if key.starts_with('/') || key.ends_with('/') || key.contains('\\') || key.contains('\0') {
        return Err("Invalid object key.");
    }
    if key.chars().any(char::is_control) {
        return Err("Invalid object key.");
    }
    for segment in key.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err("Invalid object key.");
        }
    }
    Ok(key.to_owned())
}

fn is_disallowed_remote_host(host: &str) -> bool {
    let normalized = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if normalized.is_empty()
        || normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized == "metadata.google.internal"
    {
        return true;
    }
    if let Ok(ip) = normalized.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
    }
    false
}

fn validate_https_endpoint(raw: &str) -> Result<(), &'static str> {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err("Endpoint must use HTTPS.");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("Endpoint must not include credentials or an empty host.");
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, _)) = after_open.split_once(']') else {
            return Err("Invalid IPv6 host.");
        };
        ipv6
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if is_disallowed_remote_host(host) {
        return Err("Endpoint host cannot target local or private addresses.");
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavExtensionConfig {
    pub endpoint_url: String,
    pub base_path: String,
}

impl WebDavExtensionConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_https_endpoint(&self.endpoint_url)?;
        if !self.base_path.trim().is_empty() {
            validate_confined_object_key(self.base_path.trim().trim_matches('/'))?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SftpExtensionConfig {
    pub host: String,
    pub port: u16,
    pub host_key_fingerprint_sha256: String,
    pub root_path: String,
}

impl SftpExtensionConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if is_disallowed_remote_host(&self.host) {
            return Err("SFTP host cannot target local or private addresses.");
        }
        if self.port == 0 {
            return Err("SFTP port must be between 1 and 65535.");
        }
        let fp = self.host_key_fingerprint_sha256.trim();
        let Some(digest) = fp.strip_prefix("SHA256:") else {
            return Err("SFTP requires a pinned SHA256: host-key fingerprint.");
        };
        if digest.len() < 32
            || !digest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
        {
            return Err("Invalid SFTP host-key fingerprint.");
        }
        let root = self.root_path.trim();
        if !root.starts_with('/') || root.contains('\0') || root.contains('\\') || root.chars().any(char::is_control) {
            return Err("Invalid SFTP root path.");
        }
        if root.split('/').any(|seg| seg == "..") {
            return Err("SFTP root path must not contain traversal segments.");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudStorageExtensionConfig {
    pub driver: String,
    pub endpoint_url: String,
    pub bucket: String,
    pub prefix: String,
}

impl CloudStorageExtensionConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        let driver = self.driver.trim();
        if driver.is_empty()
            || driver.len() > 32
            || !driver
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err("Invalid cloud storage driver identifier.");
        }
        validate_https_endpoint(&self.endpoint_url)?;
        let bucket = self.bucket.trim();
        if bucket.is_empty() || bucket.len() > 128 || bucket.contains('/') || bucket.chars().any(char::is_control) {
            return Err("Invalid cloud storage bucket name.");
        }
        if !self.prefix.trim().is_empty() {
            validate_confined_object_key(self.prefix.trim().trim_matches('/'))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_matrix_and_extension_points_cover_required_contracts() {
        let kinds: Vec<&str> = capability_matrix()
            .into_iter()
            .map(|c| match c.provider_kind.as_str() {
                "telegram" => "telegram",
                "s3" => "s3",
                "mesh" => "mesh",
                "local" => "local",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, vec!["telegram", "s3", "mesh", "local"]);

        let exts: Vec<ProviderExtensionKind> = provider_extension_points().into_iter().map(|e| e.kind).collect();
        assert_eq!(
            exts,
            vec![
                ProviderExtensionKind::WebDav,
                ProviderExtensionKind::Sftp,
                ProviderExtensionKind::RemoteDevice,
                ProviderExtensionKind::Mesh,
                ProviderExtensionKind::AdditionalCloud,
            ]
        );
    }

    #[test]
    fn confined_object_key_and_extension_validators_fail_closed() {
        assert_eq!(
            validate_confined_object_key("photos/2026/sunset.jpg").as_deref(),
            Ok("photos/2026/sunset.jpg")
        );
        for bad in [
            "",
            "/",
            "/abs",
            "a/../b",
            "a\\b",
            "a//b",
            "a/./b",
            "bad\0name",
            "trail/",
        ] {
            assert!(validate_confined_object_key(bad).is_err(), "expected error for {bad:?}");
        }

        assert!(
            WebDavExtensionConfig {
                endpoint_url: "https://dav.example.com/remote.php".to_owned(),
                base_path: "roxifile/archive".to_owned(),
            }
            .validate()
            .is_ok()
        );
        for bad in [
            "http://dav.example.com",
            "https://user:pass@dav.example.com",
            "https://127.0.0.1/dav",
            "https://10.0.0.5/dav",
            "https://[::1]/dav",
            "https://localhost/dav",
        ] {
            assert!(
                WebDavExtensionConfig {
                    endpoint_url: bad.to_owned(),
                    base_path: String::new(),
                }
                .validate()
                .is_err(),
                "expected WebDAV rejection for {bad}"
            );
        }

        assert!(
            SftpExtensionConfig {
                host: "files.example.com".to_owned(),
                port: 22,
                host_key_fingerprint_sha256: "SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG".to_owned(),
                root_path: "/srv/roxifile".to_owned(),
            }
            .validate()
            .is_ok()
        );
        assert!(
            SftpExtensionConfig {
                host: "files.example.com".to_owned(),
                port: 22,
                host_key_fingerprint_sha256: String::new(),
                root_path: "/srv/roxifile".to_owned(),
            }
            .validate()
            .is_err()
        );
        assert!(
            SftpExtensionConfig {
                host: "192.168.1.10".to_owned(),
                port: 22,
                host_key_fingerprint_sha256: "SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG".to_owned(),
                root_path: "/srv/roxifile".to_owned(),
            }
            .validate()
            .is_err()
        );

        assert!(
            CloudStorageExtensionConfig {
                driver: "b2_native".to_owned(),
                endpoint_url: "https://api.backblazeb2.example.com".to_owned(),
                bucket: "roxi-archive".to_owned(),
                prefix: "backups/2026".to_owned(),
            }
            .validate()
            .is_ok()
        );
        assert!(
            CloudStorageExtensionConfig {
                driver: "Bad Driver!".to_owned(),
                endpoint_url: "https://api.example.com".to_owned(),
                bucket: "roxi-archive".to_owned(),
                prefix: String::new(),
            }
            .validate()
            .is_err()
        );
    }
}

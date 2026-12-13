use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct ProviderCapabilities {
    pub provider_kind: &'static str,
    pub label: &'static str,
    pub random_access: bool,
    pub range_reads: bool,
    pub multipart_uploads: bool,
    pub resumable_uploads: bool,
    pub server_side_copy: bool,
    pub native_folders: bool,
    pub native_metadata: bool,
    pub remote_deletion: bool,
    pub max_object_size_bytes: Option<String>,
    pub integrity_verification: &'static str,
    pub quota_discovery: bool,
}

pub fn capability_matrix() -> Vec<ProviderCapabilities> {
    vec![
        ProviderCapabilities {
            provider_kind: "telegram",
            label: "Telegram MTProto Storage",
            random_access: false,
            range_reads: true,
            multipart_uploads: true,
            resumable_uploads: true,
            server_side_copy: false,
            native_folders: false,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: Some("2147483648".to_string()),
            integrity_verification: "sha256_full_readback",
            quota_discovery: true,
        },
        ProviderCapabilities {
            provider_kind: "s3",
            label: "S3-Compatible Object Storage",
            random_access: true,
            range_reads: true,
            multipart_uploads: true,
            resumable_uploads: true,
            server_side_copy: false,
            native_folders: false,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: None,
            integrity_verification: "sha256_streaming_sigv4_readback",
            quota_discovery: false,
        },
        ProviderCapabilities {
            provider_kind: "mesh",
            label: "RoxiFile Storage Mesh",
            random_access: true,
            range_reads: true,
            multipart_uploads: false,
            resumable_uploads: true,
            server_side_copy: false,
            native_folders: true,
            native_metadata: true,
            remote_deletion: true,
            max_object_size_bytes: None,
            integrity_verification: "sha256_quic_lan_p2p",
            quota_discovery: true,
        },
    ]
}

use serde::{Deserialize, Serialize};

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
    ]
}

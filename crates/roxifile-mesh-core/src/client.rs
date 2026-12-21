use std::net::IpAddr;
use std::sync::Arc;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{MeshError, MeshResult};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairRequest {
    pub pairing_code: String,
    pub device_name: Option<String>,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub public_key_spki: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreateAgentRootRequest {
    pub label: String,
    pub root_kind: String,
    pub relative_label_path: String,
    pub mount_identity: Option<String>,
    pub allow_read: bool,
    pub allow_write: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceSummary {
    #[serde(default)]
    pub qos_policy: Option<crate::qos::AgentQosPolicy>,
    #[serde(default)]
    pub qos_runtime: Option<crate::qos::RuntimeQos>,
    pub id: String,
    pub name: String,
    pub platform: String,
    pub connection_type: String,
    pub online: bool,
    #[serde(default)]
    pub lan_addrs: Vec<String>,
    #[serde(default)]
    pub roots: Vec<SharedRootManifest>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SharedRootManifest {
    pub id: String,
    pub device_id: String,
    pub label: String,
    pub root_kind: String,
    pub relative_label_path: String,
    pub allow_read: bool,
    pub allow_write: bool,
    pub allow_delete: bool,
    pub available: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairResponse {
    pub device: DeviceSummary,
    pub auth_token: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RootCapacityReport {
    pub root_id: i64,
    pub mount_identity: Option<String>,
    pub total_bytes: Option<i64>,
    pub free_bytes: Option<i64>,
    pub available: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct HeartbeatRequest {
    pub lan_public_key: Option<String>,
    pub lan_key_proof: Option<String>,
    pub lan_protocol_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qos_session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qos_sample: Option<crate::qos::QosSample>,
    pub quic_protocol_version: Option<i32>,
    pub connection_type: String,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    pub lan_addrs: Vec<String>,
    pub roots: Vec<RootCapacityReport>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PendingTransfer {
    #[serde(default)]
    pub lan_authenticated: bool,
    pub local_lan_public_key: Option<String>,
    pub peer_lan_public_key: Option<String>,
    #[serde(default)]
    pub lan_scoped: bool,
    pub id: String,
    pub role: String,
    pub source_device_id: String,
    pub source_root_id: String,
    pub source_path: String,
    pub dest_device_id: String,
    pub dest_root_id: String,
    pub dest_path: String,
    pub peer_device_id: String,
    #[serde(default)]
    pub peer_lan_addrs: Vec<String>,
    pub peer_iroh_node_id: Option<String>,
    pub peer_relay_url: Option<String>,
    pub size_bytes: Option<String>,
    pub expires_at_unix: Option<String>,
    pub expected_sha256: Option<String>,
    pub transport_mode: String,
    pub status: String,
    pub transfer_ticket: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublicationReceipt {
    pub transfer_id: i64,
    pub root_id: i64,
    pub root_identity: String,
    pub ticket_fingerprint: String,
    pub size_bytes: i64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MeshIndexEntryPayload {
    pub relative_path: String,
    pub mime_type: Option<String>,
    pub size_bytes: i64,
    pub sha256_hex: Option<String>,
    pub modified_at_unix: i64,
    #[serde(default)]
    pub is_directory: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct SyncIndexRequest {
    pub root_id: i64,
    pub upserts: Vec<MeshIndexEntryPayload>,
    pub deletes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncIndexResponse {
    pub root_id: String,
    pub upserted: usize,
    pub deleted: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MobileBackupPolicySummary {
    pub id: String,
    pub device_id: String,
    pub source_root_id: String,
    pub enabled: bool,
    pub destination_kind: String,
    pub wifi_only: bool,
    pub charging_only: bool,
    pub min_battery_percent: i16,
    pub include_videos: bool,
    pub pending_media_count: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhotoBackupManifest {
    pub policies: Vec<MobileBackupPolicySummary>,
    pub backed_up_sha256_hex: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TransferProgressUpdate {
    pub status: String,
    pub transport_mode: Option<String>,
    pub transferred_bytes: i64,
    pub size_bytes: Option<i64>,
    pub verified_sha256: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TelegramMeshTransfer {
    #[serde(default)]
    pub publish_authorized: bool,
    pub id: i64,
    pub request_id: String,
    pub direction: String,
    pub root_id: i64,
    pub root_identity: String,
    pub path: String,
    pub size_bytes: i64,
    pub sha256: Option<String>,
    pub offset: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct TelegramMeshTransferAction {
    pub request_id: String,
    pub root_identity: String,
    pub action: String,
    pub offset: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TelegramMeshTransferReply {
    pub offset: i64,
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SignalMessage {
    pub id: String,
    pub from_device_id: Option<String>,
    pub to_device_id: Option<String>,
    pub transfer_id: Option<String>,
    pub signal_kind: String,
    pub payload: serde_json::Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct SendSignalRequest {
    pub to_device_id: Option<i64>,
    pub transfer_id: Option<i64>,
    pub signal_kind: String,
    pub payload: serde_json::Value,
}

#[derive(Clone)]
pub struct MeshControlClient {
    base_url: String,
    http: Client,
    session_hash: Option<String>,
}

impl MeshControlClient {
    pub fn new(base_url: impl AsRef<str>) -> MeshResult<Self> {
        Self::build(base_url.as_ref(), None)
    }

    /// One secret per process (shared by Android's overlapping worker/service calls).
    /// Only a digest is signed; the random credential is sent as a sensitive HTTPS header.
    pub fn new_with_process_session(base_url: impl AsRef<str>) -> MeshResult<Self> {
        use ring::rand::{SecureRandom, SystemRandom};
        static SESSION: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let secret = SESSION
            .get_or_init(|| {
                let mut bytes = [0u8; 32];
                SystemRandom::new().fill(&mut bytes).ok()?;
                Some(crate::confined_fs::hex_lower(&bytes))
            })
            .as_deref()
            .ok_or_else(|| MeshError::Protocol("Session randomness unavailable".into()))?;
        Self::build(base_url.as_ref(), Some(secret))
    }

    fn build(base_url: &str, session: Option<&str>) -> MeshResult<Self> {
        let base_url = control_plane_origin(base_url)?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls_config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| MeshError::Protocol(format!("tls setup failed: {e}")))?
            .with_root_certificates(root_store)
            .with_no_client_auth();

        let mut builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(15))
            .tls_backend_preconfigured(tls_config);
        if is_direct_lan_or_loopback(&base_url) {
            builder = builder.no_proxy();
        }
        let session_hash = if let Some(secret) = session {
            use sha2::{Digest, Sha256};
            let mut value = reqwest::header::HeaderValue::from_str(secret)
                .map_err(|_| MeshError::Protocol("Invalid session credential".into()))?;
            value.set_sensitive(true);
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert("x-roxifile-session", value);
            builder = builder.default_headers(headers);
            Some(crate::confined_fs::hex_lower(&Sha256::digest(secret.as_bytes())))
        } else {
            None
        };
        Ok(Self {
            base_url,
            http: builder.build()?,
            session_hash,
        })
    }

    pub async fn pair(&self, req: &PairRequest) -> MeshResult<PairResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/mesh/pair", self.base_url))
            .header("content-type", "application/json")
            .body(serde_json::to_vec(req)?)
            .send()
            .await?;
        decode_json(resp).await
    }

    pub async fn create_root(&self, bearer: &str, req: &CreateAgentRootRequest) -> MeshResult<SharedRootManifest> {
        let resp = self
            .http
            .post(format!("{}/api/v1/mesh/roots", self.base_url))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(req)?)
            .send()
            .await?;
        decode_json(resp).await
    }

    pub async fn heartbeat(&self, bearer: &str, req: &HeartbeatRequest) -> MeshResult<DeviceSummary> {
        self.heartbeat_with_identity(bearer, req, None).await
    }

    pub async fn heartbeat_with_identity(
        &self,
        bearer: &str,
        req: &HeartbeatRequest,
        identity: Option<(&crate::lan_identity::LanIdentity, &str)>,
    ) -> MeshResult<DeviceSummary> {
        let mut body = serde_json::to_value(req)?;
        match (&self.session_hash, identity) {
            (Some(session), Some((identity, device_id))) => {
                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| MeshError::Protocol("Invalid system clock".into()))?
                    .as_secs() as i64;
                body["control_session_timestamp"] = serde_json::json!(timestamp);
                body["control_session_proof"] =
                    serde_json::json!(identity.control_session_proof(device_id, session, timestamp)?);
            }
            (None, None) => {}
            _ => {
                return Err(MeshError::Protocol(
                    "Mesh control session requires device identity".into(),
                ));
            }
        }
        #[derive(Deserialize)]
        struct Wrap {
            device: DeviceSummary,
        }
        let resp = self
            .http
            .post(format!("{}/api/v1/mesh/heartbeat", self.base_url))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&body)?)
            .send()
            .await?;
        let wrap: Wrap = decode_json(resp).await?;
        Ok(wrap.device)
    }

    pub async fn pending_transfers(&self, bearer: &str) -> MeshResult<Vec<PendingTransfer>> {
        #[derive(Deserialize)]
        struct Wrap {
            data: Vec<PendingTransfer>,
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/mesh/transfers/pending", self.base_url))
            .bearer_auth(bearer)
            .send()
            .await?;
        let wrap: Wrap = decode_json(resp).await?;
        Ok(wrap.data)
    }

    pub async fn pending_telegram_mesh_transfers(&self, bearer: &str) -> MeshResult<Vec<TelegramMeshTransfer>> {
        #[derive(Deserialize)]
        struct Wrap {
            data: Vec<TelegramMeshTransfer>,
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/mesh/telegram-transfers", self.base_url))
            .bearer_auth(bearer)
            .send()
            .await?;
        Ok(decode_json::<Wrap>(resp).await?.data)
    }

    pub async fn telegram_mesh_transfer_action(
        &self,
        bearer: &str,
        transfer_id: i64,
        action: &TelegramMeshTransferAction,
    ) -> MeshResult<TelegramMeshTransferReply> {
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/mesh/telegram-transfers/{transfer_id}",
                self.base_url
            ))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(action)?)
            .send()
            .await?;
        decode_json(resp).await
    }

    pub async fn report_transfer_progress(
        &self,
        bearer: &str,
        transfer_id: i64,
        update: &TransferProgressUpdate,
    ) -> MeshResult<()> {
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/mesh/transfers/{transfer_id}/progress",
                self.base_url
            ))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(update)?)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let msg = resp.text().await.unwrap_or_default();
            return Err(MeshError::ControlPlane {
                status: status.as_u16(),
                message: msg,
            });
        }
        Ok(())
    }

    pub async fn report_publication_receipt(&self, bearer: &str, receipt: &PublicationReceipt) -> MeshResult<()> {
        #[derive(Deserialize)]
        struct Ack {
            acknowledged: bool,
        }
        let response = self
            .http
            .post(format!(
                "{}/api/v1/mesh/transfers/{}/receipt",
                self.base_url, receipt.transfer_id
            ))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(receipt)?)
            .send()
            .await?;
        let ack: Ack = decode_json(response).await?;
        if !ack.acknowledged {
            return Err(MeshError::Protocol("publication receipt not acknowledged".into()));
        }
        Ok(())
    }

    /// Bootstrap only the device ID before obtaining a session; never expose root grants.
    pub async fn identity_id(&self, bearer: &str) -> MeshResult<String> {
        #[derive(Deserialize)]
        struct Wrap {
            device_id: String,
        }
        let response = self
            .http
            .get(format!("{}/api/v1/mesh/identity", self.base_url))
            .bearer_auth(bearer)
            .send()
            .await?;
        let wrap: Wrap = decode_json(response).await?;
        Ok(wrap.device_id)
    }

    pub async fn manifest(&self, bearer: &str) -> MeshResult<DeviceSummary> {
        #[derive(Deserialize)]
        struct Wrap {
            device: DeviceSummary,
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/mesh/manifest", self.base_url))
            .bearer_auth(bearer)
            .send()
            .await?;
        let wrap: Wrap = decode_json(resp).await?;
        Ok(wrap.device)
    }

    pub async fn send_signal(&self, bearer: &str, req: &SendSignalRequest) -> MeshResult<SignalMessage> {
        #[derive(Deserialize)]
        struct Wrap {
            data: SignalMessage,
        }
        let resp = self
            .http
            .post(format!("{}/api/v1/mesh/signals", self.base_url))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(req)?)
            .send()
            .await?;
        let wrap: Wrap = decode_json(resp).await?;
        Ok(wrap.data)
    }

    pub async fn poll_signals(&self, bearer: &str) -> MeshResult<Vec<SignalMessage>> {
        #[derive(Deserialize)]
        struct Wrap {
            data: Vec<SignalMessage>,
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/mesh/signals", self.base_url))
            .bearer_auth(bearer)
            .send()
            .await?;
        let wrap: Wrap = decode_json(resp).await?;
        Ok(wrap.data)
    }

    pub async fn sync_index(&self, bearer: &str, req: &SyncIndexRequest) -> MeshResult<SyncIndexResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/mesh/index", self.base_url))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(req)?)
            .send()
            .await?;
        decode_json(resp).await
    }

    pub async fn photo_backup_policy(&self, bearer: &str) -> MeshResult<PhotoBackupManifest> {
        let resp = self
            .http
            .get(format!("{}/api/v1/mesh/photo-backup-policy", self.base_url))
            .bearer_auth(bearer)
            .send()
            .await?;
        decode_json(resp).await
    }
}

async fn decode_json<T: serde::de::DeserializeOwned>(resp: reqwest::Response) -> MeshResult<T> {
    let status = resp.status();
    let bytes = resp.bytes().await?;
    if !status.is_success() {
        return Err(MeshError::ControlPlane {
            status: status.as_u16(),
            message: String::from_utf8_lossy(&bytes).into_owned(),
        });
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn is_direct_lan_or_loopback(base_url: &str) -> bool {
    let Ok(parsed) = Url::parse(base_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let normalized = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if normalized == "localhost" || normalized.ends_with(".local") {
        return true;
    }
    match normalized.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        Ok(IpAddr::V6(v6)) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
        Err(_) => false,
    }
}

/// Only HTTPS origins and literal loopback HTTP for local fixtures are supported.
fn control_plane_origin(raw: &str) -> MeshResult<String> {
    let bad = || {
        MeshError::Protocol(
            "Control Plane requires an HTTPS origin (literal loopback HTTP only for local development).".into(),
        )
    };
    let url = Url::parse(raw).map_err(|_| bad())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
        || url.port() == Some(0)
    {
        return Err(bad());
    }
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if url.host().is_none() || !(url.scheme() == "https" || (url.scheme() == "http" && loopback)) {
        return Err(bad());
    }
    Ok(url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::{MeshControlClient, control_plane_origin, is_direct_lan_or_loopback};

    #[test]
    fn control_plane_rejects_plaintext_nonlocal_and_ambiguous_origins() {
        for url in [
            "http://example.test",
            "http://192.168.1.1",
            "http://localhost:8000",
            "ftp://127.0.0.1",
            "https://user:pass@example.test",
            "https://example.test/path",
            "https://example.test/?q=1",
            "https://example.test/#fragment",
            "https://example.test:0",
        ] {
            assert!(MeshControlClient::new(url).is_err(), "{url}");
        }
        for url in [
            "https://example.test",
            "https://192.168.1.1:8443",
            "http://127.0.0.1:8000",
            "http://[::1]:8000",
        ] {
            assert!(MeshControlClient::new(url).is_ok(), "{url}");
        }
        assert_eq!(
            control_plane_origin("https://example.test/").unwrap(),
            "https://example.test"
        );
    }

    #[tokio::test]
    async fn control_plane_never_follows_credentialed_redirects() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let first = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", first.local_addr().unwrap());
        let target = format!("http://{}/api/v1/mesh/manifest", other.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut stream, _) = first.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).await.unwrap();
            stream.write_all(format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        });
        let client = MeshControlClient::new(url).unwrap();
        assert!(client.manifest("rxm_disposable_fixture").await.is_err());
        server.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), other.accept())
                .await
                .is_err()
        );
    }

    #[test]
    fn bypasses_proxy_for_loopback_and_private_lan_hosts() {
        assert!(is_direct_lan_or_loopback("http://127.0.0.1:8000"));
        assert!(is_direct_lan_or_loopback("http://localhost:8000"));
        assert!(is_direct_lan_or_loopback("http://192.168.50.119:8000"));
        assert!(is_direct_lan_or_loopback("http://10.0.0.5:8000"));
        assert!(is_direct_lan_or_loopback("http://172.16.4.10:8000"));
        assert!(is_direct_lan_or_loopback("http://server.local:8000"));
        assert!(!is_direct_lan_or_loopback("https://files.example.com"));
        assert!(!is_direct_lan_or_loopback("https://8.8.8.8:8443"));
    }
}

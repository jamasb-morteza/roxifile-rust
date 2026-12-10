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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceSummary {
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
    pub connection_type: String,
    pub agent_version: Option<String>,
    pub iroh_node_id: Option<String>,
    pub relay_url: Option<String>,
    pub lan_addrs: Vec<String>,
    pub roots: Vec<RootCapacityReport>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PendingTransfer {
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
    pub expected_sha256: Option<String>,
    pub transport_mode: String,
    pub status: String,
    pub transfer_ticket: String,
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
}

impl MeshControlClient {
    pub fn new(base_url: impl AsRef<str>) -> MeshResult<Self> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls_config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| MeshError::Protocol(format!("tls setup failed: {e}")))?
            .with_root_certificates(root_store)
            .with_no_client_auth();

        let base_url = base_url.as_ref().trim_end_matches('/').to_owned();
        let mut builder = Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .tls_backend_preconfigured(tls_config);
        if is_direct_lan_or_loopback(&base_url) {
            builder = builder.no_proxy();
        }
        Ok(Self {
            base_url,
            http: builder.build()?,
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

    pub async fn heartbeat(&self, bearer: &str, req: &HeartbeatRequest) -> MeshResult<DeviceSummary> {
        #[derive(Deserialize)]
        struct Wrap {
            device: DeviceSummary,
        }
        let resp = self
            .http
            .post(format!("{}/api/v1/mesh/heartbeat", self.base_url))
            .bearer_auth(bearer)
            .header("content-type", "application/json")
            .body(serde_json::to_vec(req)?)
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

#[cfg(test)]
mod tests {
    use super::is_direct_lan_or_loopback;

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

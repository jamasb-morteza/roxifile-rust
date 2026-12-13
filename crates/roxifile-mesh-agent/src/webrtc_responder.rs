use std::collections::HashMap;
use std::sync::Arc;

use roxifile_mesh_core::client::{MeshControlClient, SendSignalRequest, SharedRootManifest, SignalMessage};
use roxifile_mesh_core::confined_fs::RootRegistry;
use roxifile_mesh_core::remote_fs::{RemoteFsRequest, RootGrants, execute_remote_fs_request};
use tokio::sync::RwLock;
use webrtc::api::APIBuilder;
use webrtc::data_channel::RTCDataChannel;
use webrtc::data_channel::data_channel_message::DataChannelMessage;
use webrtc::ice_transport::ice_candidate::{RTCIceCandidate, RTCIceCandidateInit};
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;

/// Handles incoming WebRTC signaling (`webrtc_offer`, `webrtc_ice`) from authorized Control Plane
/// browser sessions and answers `roxifile-mesh-dc/1` DataChannel `RemoteFsRequest` RPCs against
/// authoritative per-root grants without sending file bytes through the Control Plane.
pub struct WebRtcResponder {
    registry: RootRegistry,
    grants: Arc<RwLock<HashMap<i64, RootGrants>>>,
    peers: Arc<RwLock<HashMap<String, Arc<RTCPeerConnection>>>>,
    qos: Option<roxifile_mesh_core::qos::LiveQos>,
}

impl WebRtcResponder {
    pub fn new(registry: RootRegistry) -> Self {
        Self {
            registry,
            grants: Arc::new(RwLock::new(HashMap::new())),
            peers: Arc::new(RwLock::new(HashMap::new())),
            qos: None,
        }
    }

    #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
    pub fn with_qos(mut self, qos: Option<roxifile_mesh_core::qos::LiveQos>) -> Self {
        self.qos = qos;
        self
    }

    pub async fn refresh_grants(&self, roots: &[SharedRootManifest]) {
        let mut next = HashMap::with_capacity(roots.len());
        for root in roots {
            if let Ok(id) = root.id.parse::<i64>() {
                next.insert(
                    id,
                    RootGrants {
                        allow_read: root.allow_read && root.available,
                        allow_write: root.allow_write && root.available,
                        allow_delete: root.allow_delete && root.available,
                    },
                );
            }
        }
        *self.grants.write().await = next;
    }

    pub async fn handle_signal(&self, client: &MeshControlClient, auth_token: &str, sig: &SignalMessage) {
        let session_key = sig
            .transfer_id
            .clone()
            .unwrap_or_else(|| sig.from_device_id.clone().unwrap_or_else(|| "browser".to_owned()));

        match sig.signal_kind.as_str() {
            "webrtc_offer" => {
                let Some(sdp) = sig.payload.get("sdp").and_then(|v| v.as_str()) else {
                    return;
                };
                if let Err(err) = self
                    .accept_offer(
                        client.clone(),
                        auth_token.to_owned(),
                        session_key,
                        sig.transfer_id.clone(),
                        sdp,
                    )
                    .await
                {
                    eprintln!("WebRTC offer handling failed: {err}");
                }
            }
            "webrtc_ice" => {
                let Some(cand_val) = sig.payload.get("candidate") else {
                    return;
                };
                let Ok(cand) = serde_json::from_value::<RTCIceCandidateInit>(cand_val.clone()) else {
                    return;
                };
                if let Some(pc) = self.peers.read().await.get(&session_key).cloned() {
                    let _ = pc.add_ice_candidate(cand).await;
                }
            }
            _ => {}
        }
    }

    async fn accept_offer(
        &self,
        client: MeshControlClient,
        auth_token: String,
        session_key: String,
        transfer_id: Option<String>,
        offer_sdp: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let api = APIBuilder::new().build();
        let config = RTCConfiguration {
            ice_servers: vec![RTCIceServer {
                urls: vec!["stun:stun.l.google.com:19302".to_owned()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let pc = Arc::new(api.new_peer_connection(config).await?);

        let transfer_num = transfer_id.as_deref().and_then(|v| v.parse::<i64>().ok());
        let ice_client = client.clone();
        let ice_token = auth_token.clone();
        pc.on_ice_candidate(Box::new(move |cand: Option<RTCIceCandidate>| {
            let ice_client = ice_client.clone();
            let ice_token = ice_token.clone();
            Box::pin(async move {
                let Some(c) = cand else { return };
                let Ok(json_cand) = c.to_json() else { return };
                let _ = ice_client
                    .send_signal(
                        &ice_token,
                        &SendSignalRequest {
                            to_device_id: None,
                            transfer_id: transfer_num,
                            signal_kind: "webrtc_ice".to_owned(),
                            payload: serde_json::json!({ "candidate": json_cand }),
                        },
                    )
                    .await;
            })
        }));

        let registry = self.registry.clone();
        let grants = self.grants.clone();
        let qos = self.qos.clone();
        pc.on_data_channel(Box::new(move |dc: Arc<RTCDataChannel>| {
            let registry = registry.clone();
            let grants = grants.clone();
            let qos = qos.clone();
            Box::pin(async move {
                if dc.label() != "roxifile-mesh-dc/1" {
                    return;
                }
                let dc_send = dc.clone();
                dc.on_message(Box::new(move |msg: DataChannelMessage| {
                    let registry = registry.clone();
                    let grants = grants.clone();
                    let dc_send = dc_send.clone();
                    let qos = qos.clone();
                    Box::pin(async move {
                        let reply =
                            dispatch_remote_fs_bytes_with_qos(&registry, &grants, &msg.data, qos.as_ref()).await;
                        let _ = dc_send.send_text(reply).await;
                    })
                }));
            })
        }));

        if let Some(prev) = self.peers.write().await.insert(session_key, pc.clone()) {
            let _ = prev.close().await;
        }

        let offer = RTCSessionDescription::offer(offer_sdp.to_owned())?;
        pc.set_remote_description(offer).await?;
        let answer = pc.create_answer(None).await?;
        pc.set_local_description(answer.clone()).await?;

        client
            .send_signal(
                &auth_token,
                &SendSignalRequest {
                    to_device_id: None,
                    transfer_id: transfer_num,
                    signal_kind: "webrtc_answer".to_owned(),
                    payload: serde_json::json!({
                        "type": "answer",
                        "sdp": answer.sdp,
                    }),
                },
            )
            .await?;

        Ok(())
    }
}

#[cfg(test)]
pub async fn dispatch_remote_fs_bytes(
    registry: &RootRegistry,
    grants_map: &RwLock<HashMap<i64, RootGrants>>,
    raw: &[u8],
) -> String {
    dispatch_remote_fs_bytes_with_qos(registry, grants_map, raw, None).await
}

async fn dispatch_remote_fs_bytes_with_qos(
    registry: &RootRegistry,
    grants_map: &RwLock<HashMap<i64, RootGrants>>,
    raw: &[u8],
    qos: Option<&roxifile_mesh_core::qos::LiveQos>,
) -> String {
    let req: RemoteFsRequest = match serde_json::from_slice(raw) {
        Ok(r) => r,
        Err(err) => return serde_json::json!({ "error": format!("invalid request: {err}") }).to_string(),
    };
    let root_id = match &req {
        RemoteFsRequest::ListDir { root_id, .. }
        | RemoteFsRequest::Stat { root_id, .. }
        | RemoteFsRequest::ReadRange { root_id, .. }
        | RemoteFsRequest::DeleteFile { root_id, .. } => *root_id,
    };
    let grants = grants_map.read().await.get(&root_id).copied().unwrap_or_default();
    match execute_remote_fs_request(registry, grants, req).await {
        Ok(res) => {
            if matches!(&res, roxifile_mesh_core::remote_fs::RemoteFsResponse::Chunk { bytes, .. } if !bytes.is_empty())
                && let Some(qos) = qos
            {
                qos.note_interactive_read();
            }
            serde_json::to_string(&res).unwrap_or_else(|e| serde_json::json!({ "error": e.to_string() }).to_string())
        }
        Err(err) => serde_json::json!({ "error": err.to_string() }).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roxifile_mesh_core::confined_fs::ConfinedRoot;

    #[tokio::test]
    async fn webrtc_rpc_dispatcher_lists_reads_and_enforces_root_grants() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hello.txt"), b"mesh-webrtc-ok").unwrap();

        let registry = RootRegistry::new();
        registry.register(ConfinedRoot::open(5, dir.path()).unwrap()).await;

        let responder = WebRtcResponder::new(registry);
        responder
            .refresh_grants(&[SharedRootManifest {
                id: "5".to_owned(),
                device_id: "1".to_owned(),
                label: "Docs".to_owned(),
                root_kind: "directory".to_owned(),
                relative_label_path: "docs".to_owned(),
                allow_read: true,
                allow_write: false,
                allow_delete: false,
                available: true,
            }])
            .await;

        let list_reply = dispatch_remote_fs_bytes(
            &responder.registry,
            &responder.grants,
            br#"{"op":"list_dir","root_id":5,"rel_path":null}"#,
        )
        .await;
        assert!(list_reply.contains("\"kind\":\"entries\""), "{list_reply}");
        assert!(list_reply.contains("hello.txt"), "{list_reply}");

        use roxifile_mesh_core::{
            protocol::TransferLimits,
            qos::{AgentQosPolicy, Direction, LiveQos},
        };
        let qos = LiveQos::new(TransferLimits::default());
        qos.apply(AgentQosPolicy {
            revision: 1,
            upload_mib: 8,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: true,
            fleet_mib: 0,
        })
        .unwrap();
        let denied = dispatch_remote_fs_bytes_with_qos(
            &responder.registry,
            &responder.grants,
            br#"{"op":"read_range","root_id":99,"rel_path":"hello.txt","offset":0,"len":9}"#,
            Some(&qos),
        )
        .await;
        assert!(denied.contains("denied"));
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 8 * 1024 * 1024);
        let chunk_reply = dispatch_remote_fs_bytes_with_qos(
            &responder.registry,
            &responder.grants,
            br#"{"op":"read_range","root_id":5,"rel_path":"hello.txt","offset":5,"len":9}"#,
            Some(&qos),
        )
        .await;
        assert!(chunk_reply.contains("\"kind\":\"chunk\""), "{chunk_reply}");

        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 4 * 1024 * 1024);
        // Delete is denied when allow_delete is false.
        let del_reply = dispatch_remote_fs_bytes(
            &responder.registry,
            &responder.grants,
            br#"{"op":"delete_file","root_id":5,"rel_path":"hello.txt"}"#,
        )
        .await;
        assert!(del_reply.contains("delete access denied"), "{del_reply}");
        assert!(dir.path().join("hello.txt").exists());
    }
}

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use roxifile_mesh_core::client::{
    HeartbeatRequest, MeshControlClient, PairRequest, SendSignalRequest, TransferProgressUpdate,
};
use roxifile_mesh_core::confined_fs::{ConfinedRoot, RootRegistry};
use roxifile_mesh_core::protocol::{ActiveTickets, LanSendRequest, send_file_over_lan, start_lan_receiver};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

#[derive(Default)]
struct MockControlState {
    laptop_lan_addrs: Vec<String>,
    phone_lan_addrs: Vec<String>,
    completed_sha256: Option<String>,
    completed_bytes: i64,
    pending_signals_for_phone: Vec<serde_json::Value>,
}

async fn spawn_mock_control_plane(
    state: Arc<Mutex<MockControlState>>,
    total_http_request_bytes: Arc<AtomicUsize>,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let state = Arc::clone(&state);
            let total_bytes = Arc::clone(&total_http_request_bytes);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32 * 1024];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                total_bytes.fetch_add(n, Ordering::Relaxed);
                let raw = String::from_utf8_lossy(&buf[..n]);
                let first_line = raw.lines().next().unwrap_or_default();
                let mut parts = first_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let body_str = raw.split("\r\n\r\n").nth(1).unwrap_or("");
                let bearer = raw
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                    .and_then(|l| l.split("Bearer ").nth(1))
                    .map(str::trim)
                    .unwrap_or("");

                let (status, json_body) = match (method, path) {
                    ("POST", "/api/v1/mesh/pair") => {
                        let req: serde_json::Value = serde_json::from_str(body_str).unwrap_or_default();
                        let code = req["pairing_code"].as_str().unwrap_or("");
                        let (dev_id, name, plat, tok) = if code == "rxp_laptop" {
                            ("101", "Laptop Linux", "linux", "rxm_laptop")
                        } else {
                            ("102", "Android Phone", "android", "rxm_phone")
                        };
                        (
                            "201 Created",
                            serde_json::json!({
                                "device": {
                                    "id": dev_id,
                                    "name": name,
                                    "platform": plat,
                                    "connection_type": "lan",
                                    "online": true,
                                    "lan_addrs": [],
                                    "roots": []
                                },
                                "auth_token": tok
                            }),
                        )
                    }
                    ("POST", "/api/v1/mesh/heartbeat") => {
                        let req: serde_json::Value = serde_json::from_str(body_str).unwrap_or_default();
                        let addrs: Vec<String> = serde_json::from_value(req["lan_addrs"].clone()).unwrap_or_default();
                        let mut guard = state.lock().await;
                        if bearer == "rxm_laptop" {
                            guard.laptop_lan_addrs = addrs.clone();
                        } else {
                            guard.phone_lan_addrs = addrs.clone();
                        }
                        (
                            "200 OK",
                            serde_json::json!({
                                "device": {
                                    "id": if bearer == "rxm_laptop" { "101" } else { "102" },
                                    "name": "Device",
                                    "platform": if bearer == "rxm_laptop" { "linux" } else { "android" },
                                    "connection_type": "lan",
                                    "online": true,
                                    "lan_addrs": addrs,
                                    "roots": []
                                }
                            }),
                        )
                    }
                    ("GET", "/api/v1/mesh/transfers/pending") => {
                        let guard = state.lock().await;
                        if guard.completed_sha256.is_some() {
                            ("200 OK", serde_json::json!({ "data": [] }))
                        } else {
                            let role = if bearer == "rxm_laptop" { "source" } else { "dest" };
                            let peer_lan_addrs = if bearer == "rxm_laptop" {
                                guard.phone_lan_addrs.clone()
                            } else {
                                guard.laptop_lan_addrs.clone()
                            };
                            (
                                "200 OK",
                                serde_json::json!({
                                    "data": [{
                                        "id": "5001",
                                        "role": role,
                                        "source_device_id": "101",
                                        "source_root_id": "11",
                                        "source_path": "clips/movie.bin",
                                        "dest_device_id": "102",
                                        "dest_root_id": "22",
                                        "dest_path": "Movies/movie.bin",
                                        "peer_device_id": if bearer == "rxm_laptop" { "102" } else { "101" },
                                        "peer_lan_addrs": peer_lan_addrs,
                                        "peer_iroh_node_id": null,
                                        "expected_sha256": null,
                                        "transport_mode": "lan_direct",
                                        "status": "pending",
                                        "transfer_ticket": "rxt_zero_server_bw_secret"
                                    }]
                                }),
                            )
                        }
                    }
                    ("POST", "/api/v1/mesh/transfers/5001/progress") => {
                        let req: serde_json::Value = serde_json::from_str(body_str).unwrap_or_default();
                        let mut guard = state.lock().await;
                        guard.completed_sha256 = req["verified_sha256"].as_str().map(str::to_owned);
                        guard.completed_bytes = req["transferred_bytes"].as_i64().unwrap_or(0);
                        (
                            "200 OK",
                            serde_json::json!({ "data": { "id": "5001", "status": "completed" } }),
                        )
                    }
                    ("POST", "/api/v1/mesh/signals") => {
                        let req: serde_json::Value = serde_json::from_str(body_str).unwrap_or_default();
                        let sig = serde_json::json!({
                            "id": "91",
                            "from_device_id": "101",
                            "to_device_id": req["to_device_id"].as_i64().map(|v| v.to_string()),
                            "transfer_id": req["transfer_id"].as_i64().map(|v| v.to_string()),
                            "signal_kind": req["signal_kind"],
                            "payload": req["payload"]
                        });
                        state.lock().await.pending_signals_for_phone.push(sig.clone());
                        ("201 Created", serde_json::json!({ "data": sig }))
                    }
                    ("GET", "/api/v1/mesh/signals") => {
                        let mut guard = state.lock().await;
                        let out = std::mem::take(&mut guard.pending_signals_for_phone);
                        ("200 OK", serde_json::json!({ "data": out }))
                    }
                    _ => ("404 Not Found", serde_json::json!({ "error": "not found" })),
                };

                let body = json_body.to_string();
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    addr
}

#[tokio::test]
async fn two_devices_transfer_192kib_over_direct_encrypted_lan_with_zero_server_payload_bytes() {
    let state = Arc::new(Mutex::new(MockControlState::default()));
    let control_bytes = Arc::new(AtomicUsize::new(0));
    let control_addr = spawn_mock_control_plane(Arc::clone(&state), Arc::clone(&control_bytes)).await;

    let control_url = format!("http://{control_addr}");
    let laptop_client = MeshControlClient::new(&control_url).unwrap();
    let phone_client = MeshControlClient::new(&control_url).unwrap();

    // 1. Both devices pair with the Control Plane.
    let laptop_pair = laptop_client
        .pair(&PairRequest {
            pairing_code: "rxp_laptop".to_owned(),
            device_name: Some("Laptop Linux".to_owned()),
            agent_version: Some("0.1.0".to_owned()),
            iroh_node_id: None,
            public_key_spki: None,
        })
        .await
        .unwrap();
    let phone_pair = phone_client
        .pair(&PairRequest {
            pairing_code: "rxp_phone".to_owned(),
            device_name: Some("Android Phone".to_owned()),
            agent_version: Some("0.1.0".to_owned()),
            iroh_node_id: None,
            public_key_spki: None,
        })
        .await
        .unwrap();

    // 2. Destination peer (Android/Linux) starts its local E2EE LAN receiver and confines its shared root.
    let laptop_dir = tempfile::tempdir().unwrap();
    let phone_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(laptop_dir.path().join("clips")).unwrap();
    let mut payload = vec![0u8; 192 * 1024 + 333];
    for (idx, b) in payload.iter_mut().enumerate() {
        *b = ((idx * 17) ^ 0xa5) as u8;
    }
    std::fs::write(laptop_dir.path().join("clips/movie.bin"), &payload).unwrap();

    let laptop_root = ConfinedRoot::open(11, laptop_dir.path()).unwrap();
    let phone_root = ConfinedRoot::open(22, phone_dir.path()).unwrap();
    let phone_registry = RootRegistry::new();
    phone_registry.register(phone_root).await;
    let phone_tickets = ActiveTickets::new();

    let mut phone_receiver = start_lan_receiver("127.0.0.1:0".parse().unwrap(), phone_registry, phone_tickets.clone())
        .await
        .unwrap();

    // 3. Phone advertises its LAN listener in heartbeat; Laptop exchanges a WebRTC/LAN signaling hint.
    phone_client
        .heartbeat(
            &phone_pair.auth_token,
            &HeartbeatRequest {
                lan_public_key: None,
                lan_key_proof: None,
                lan_protocol_version: None,
                qos_session: None,
                qos_sample: None,
                quic_protocol_version: None,
                connection_type: "lan".to_owned(),
                agent_version: Some("0.1.0".to_owned()),
                iroh_node_id: None,
                relay_url: None,
                lan_addrs: vec![phone_receiver.local_addr.to_string()],
                roots: vec![],
            },
        )
        .await
        .unwrap();

    laptop_client
        .send_signal(
            &laptop_pair.auth_token,
            &SendSignalRequest {
                to_device_id: Some(102),
                transfer_id: Some(5001),
                signal_kind: "lan_hint".to_owned(),
                payload: serde_json::json!({ "prefer": "lan_direct" }),
            },
        )
        .await
        .unwrap();

    let phone_signals = phone_client.poll_signals(&phone_pair.auth_token).await.unwrap();
    assert_eq!(phone_signals.len(), 1);
    assert_eq!(phone_signals[0].signal_kind, "lan_hint");

    // 4. Both peers poll pending transfers: Phone arms its one-time ticket; Laptop discovers Phone's LAN addr.
    let phone_pending = phone_client.pending_transfers(&phone_pair.auth_token).await.unwrap();
    assert_eq!(phone_pending[0].role, "dest");
    phone_tickets
        .insert(5001, phone_pending[0].transfer_ticket.clone())
        .await;

    let laptop_pending = laptop_client.pending_transfers(&laptop_pair.auth_token).await.unwrap();
    assert_eq!(laptop_pending[0].role, "source");
    let peer_addr: SocketAddr = laptop_pending[0].peer_lan_addrs[0].parse().unwrap();

    // 5. File bytes transfer directly over X25519 + ChaCha20-Poly1305 LAN stream (0 bytes via Control Plane).
    let outcome = send_file_over_lan(LanSendRequest {
        peer_addr,
        transfer_id: 5001,
        ticket_secret: &laptop_pending[0].transfer_ticket,
        source_root: &laptop_root,
        source_rel_path: "clips/movie.bin",
        dest_root_id: 22,
        dest_rel_path: "Movies/movie.bin",
        expected_sha256: None,
    })
    .await
    .unwrap();

    assert_eq!(outcome.bytes_transferred, payload.len() as u64);
    assert_eq!(
        std::fs::read(phone_dir.path().join("Movies/movie.bin")).unwrap(),
        payload
    );

    // 6. Laptop reports verified SHA-256 completion to Control Plane; check Control Plane saw < 4 KiB HTTP total.
    laptop_client
        .report_transfer_progress(
            &laptop_pair.auth_token,
            5001,
            &TransferProgressUpdate {
                status: "completed".to_owned(),
                transport_mode: Some("lan_direct".to_owned()),
                transferred_bytes: outcome.bytes_transferred as i64,
                size_bytes: Some(outcome.bytes_transferred as i64),
                verified_sha256: Some(outcome.verified_sha256.clone()),
                error_message: None,
            },
        )
        .await
        .unwrap();

    let total_server_bytes = control_bytes.load(Ordering::Relaxed);
    assert!(
        total_server_bytes < 4096,
        "Control Plane traffic ({total_server_bytes} bytes) must stay tiny compared to 192 KiB payload!"
    );
    let final_state = state.lock().await;
    assert_eq!(
        final_state.completed_sha256.as_deref(),
        Some(outcome.verified_sha256.as_str())
    );
    assert_eq!(final_state.completed_bytes, payload.len() as i64);

    phone_receiver.shutdown();
}

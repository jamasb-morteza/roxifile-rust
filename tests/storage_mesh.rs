use app::models::User;
use laravel::{Application, testing::prelude::*};
use serde_json::json;

#[laravel::test]
async fn storage_mesh_pairing_roots_iroh_heartbeat_rotation_and_revocation_work(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    // Unauthenticated web and agent requests fail closed.
    app.get("/storage-network").await.assert_status(401);
    app.get("/storage-network")
        .header("accept", "text/html")
        .await
        .assert_redirect();
    app.get("/api/v1/mesh/manifest").await.assert_status(401);

    // Owner generates a one-time pairing code for a Linux host.
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "Home Linux NAS", "platform": "linux" }))
        .await;
    pairing.assert_created();
    let pairing_code = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    assert!(pairing_code.starts_with("rxp_"));

    // Agent exchanges pairing code once and receives its rxm_ bearer token.
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({
            "pairing_code": pairing_code,
            "device_name": "Linux Storage Box",
            "agent_version": "0.1.0",
            "iroh_node_id": "iroh_node_demo_abc123",
        }))
        .await;
    paired.assert_created();
    let device_id = paired.json()["device"]["id"].as_str().unwrap().to_owned();
    let auth_token = paired.json()["auth_token"].as_str().unwrap().to_owned();
    assert!(auth_token.starts_with("rxm_"));
    assert_eq!(paired.json()["device"]["platform"].as_str(), Some("linux"));

    // Single-use pairing code cannot be replayed -> 403.
    app.post("/api/v1/mesh/pair")
        .json(json!({ "pairing_code": pairing_code }))
        .await
        .assert_status(403);

    // Cross-account access is denied -> 404.
    app.post(format!("/storage-network/devices/{device_id}/roots"))
        .acting_as(&stranger)
        .json(json!({
            "label": "Hijack",
            "root_kind": "directory",
            "relative_label_path": "shared",
        }))
        .await
        .assert_not_found();
    app.post(format!("/storage-network/devices/{device_id}/rotate"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("/storage-network/devices/{device_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Confined path validation rejects traversal, absolute paths, and Windows drive letters.
    for bad_path in ["../etc", "/mnt/external", "C:\\Users\\test", "sub/./folder", "a\\b"] {
        app.post(format!("/storage-network/devices/{device_id}/roots"))
            .acting_as(&owner)
            .json(json!({
                "label": "Unsafe",
                "root_kind": "external_drive",
                "relative_label_path": bad_path,
            }))
            .await
            .assert_status(422);
    }

    // Valid confined shared root succeeds.
    let created_root = app
        .post(format!("/storage-network/devices/{device_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "Backup Archive",
            "root_kind": "external_drive",
            "relative_label_path": "drives/backup-archive",
            "mount_identity": "uuid:backup-1",
            "allow_read": true,
            "allow_write": false,
            "allow_delete": false,
        }))
        .await;
    created_root.assert_created();
    let root_id: i64 = created_root.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    // Agent sends heartbeat reporting direct Iroh connection, LAN endpoints, and root capacity.
    let hb = app
        .post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(json!({
            "connection_type": "lan",
            "agent_version": "0.1.1",
            "iroh_node_id": "iroh_node_demo_abc123",
            "lan_addrs": ["192.168.1.42:41820"],
            "roots": [{
                "root_id": root_id,
                "total_bytes": 2000000000_i64,
                "free_bytes": 1250000000_i64,
                "available": true,
            }]
        }))
        .await;
    hb.assert_ok();
    assert_eq!(hb.json()["device"]["online"].as_bool(), Some(true));
    assert_eq!(hb.json()["device"]["connection_type"].as_str(), Some("lan"));
    assert_eq!(hb.json()["device"]["lan_addrs"][0].as_str(), Some("192.168.1.42:41820"));
    assert_eq!(
        hb.json()["device"]["roots"][0]["free_bytes"].as_str(),
        Some("1250000000")
    );

    // Invalid LAN socket address is rejected -> 422.
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(json!({
            "connection_type": "lan",
            "lan_addrs": ["not-a-socket-addr"]
        }))
        .await
        .assert_status(422);

    // Owner enables write permission on the shared root.
    let grant_res = app
        .patch(format!("/storage-network/devices/{device_id}/roots/{root_id}"))
        .acting_as(&owner)
        .json(json!({ "allow_read": true, "allow_write": true, "allow_delete": false }))
        .await;
    grant_res.assert_ok();
    assert_eq!(grant_res.json()["data"]["allow_write"].as_bool(), Some(true));

    // Agent manifest reflects authoritative grants.
    let manifest = app
        .get("/api/v1/mesh/manifest")
        .header("authorization", format!("Bearer {auth_token}"))
        .await;
    manifest.assert_ok();
    assert_eq!(
        manifest.json()["device"]["roots"][0]["allow_write"].as_bool(),
        Some(true)
    );

    // Storage Network Inertia page lists unified providers (Telegram + Mesh device root) with no secret leaks.
    let page = app.get("/storage-network").acting_as(&owner).await;
    page.assert_ok();
    page.assert_inertia().component("StorageNetwork/Index").satisfies(
        "network.providers",
        |providers: Vec<serde_json::Value>| {
            providers.iter().any(|p| p["provider_kind"] == "telegram")
                && providers
                    .iter()
                    .any(|p| p["provider_kind"] == "mesh_device" && p["supports_direct_p2p"] == true)
        },
    );
    assert!(!page.text().contains(&auth_token));

    // Rotating device token invalidates old bearer token immediately.
    let rotated = app
        .post(format!("/storage-network/devices/{device_id}/rotate"))
        .acting_as(&owner)
        .await;
    rotated.assert_ok();
    let new_token = rotated.json()["auth_token"].as_str().unwrap().to_owned();
    assert!(new_token.starts_with("rxm_"));
    assert_ne!(new_token, auth_token);

    app.get("/api/v1/mesh/manifest")
        .header("authorization", format!("Bearer {auth_token}"))
        .await
        .assert_status(401);
    app.get("/api/v1/mesh/manifest")
        .header("authorization", format!("Bearer {new_token}"))
        .await
        .assert_ok();

    // Removing the root and revoking the device blocks further agent access.
    app.delete(format!("/storage-network/devices/{device_id}/roots/{root_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.delete(format!("/storage-network/devices/{device_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get("/api/v1/mesh/manifest")
        .header("authorization", format!("Bearer {new_token}"))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn storage_mesh_direct_transfers_and_webrtc_signaling_work(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    // Pair two devices belonging to `owner`: Laptop (source) and Android Phone (dest).
    let laptop_code = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "Work Laptop", "platform": "linux" }))
        .await
        .json()["pairing_code"]
        .as_str()
        .unwrap()
        .to_owned();
    let laptop_pair = app
        .post("/api/v1/mesh/pair")
        .json(json!({ "pairing_code": laptop_code, "device_name": "ThinkPad Linux" }))
        .await;
    laptop_pair.assert_created();
    let laptop_id: i64 = laptop_pair.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    let laptop_token = laptop_pair.json()["auth_token"].as_str().unwrap().to_owned();

    let phone_code = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "Pixel Phone", "platform": "android" }))
        .await
        .json()["pairing_code"]
        .as_str()
        .unwrap()
        .to_owned();
    let phone_pair = app
        .post("/api/v1/mesh/pair")
        .json(json!({ "pairing_code": phone_code, "device_name": "Pixel 9" }))
        .await;
    phone_pair.assert_created();
    let phone_id: i64 = phone_pair.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    let phone_token = phone_pair.json()["auth_token"].as_str().unwrap().to_owned();

    // Both devices advertise local LAN endpoints (0 server bandwidth data plane).
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({ "connection_type": "lan", "lan_addrs": ["192.168.10.10:41820"] }))
        .await
        .assert_ok();
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(json!({ "connection_type": "lan", "lan_addrs": ["192.168.10.25:41821"] }))
        .await
        .assert_ok();

    let laptop_root: i64 = app
        .post(format!("/storage-network/devices/{laptop_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "Laptop Projects",
            "root_kind": "directory",
            "relative_label_path": "projects",
            "allow_read": true,
            "allow_write": false,
            "allow_delete": false,
        }))
        .await
        .json()["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Destination initially lacks write permission -> transfer must be denied (403).
    let phone_ro_root: i64 = app
        .post(format!("/storage-network/devices/{phone_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "Phone Inbox",
            "root_kind": "mobile_storage",
            "relative_label_path": "Download/RoxiFile",
            "allow_read": true,
            "allow_write": false,
            "allow_delete": false,
        }))
        .await
        .json()["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(json!({
            "source_device_id": laptop_id,
            "source_root_id": laptop_root,
            "source_path": "clips/demo.mp4",
            "dest_device_id": phone_id,
            "dest_root_id": phone_ro_root,
            "dest_path": "incoming/demo.mp4",
        }))
        .await
        .assert_status(403);

    // Enable write grant on Phone Inbox and create transfer.
    app.patch(format!("/storage-network/devices/{phone_id}/roots/{phone_ro_root}"))
        .acting_as(&owner)
        .json(json!({ "allow_read": true, "allow_write": true, "allow_delete": false }))
        .await
        .assert_ok();

    // Traversal in transfer path is rejected -> 422.
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(json!({
            "source_device_id": laptop_id,
            "source_root_id": laptop_root,
            "source_path": "../secret.key",
            "dest_device_id": phone_id,
            "dest_root_id": phone_ro_root,
            "dest_path": "incoming/secret.key",
        }))
        .await
        .assert_status(422);

    let created = app
        .post("/storage-network/transfers")
        .acting_as(&owner)
        .json(json!({
            "source_device_id": laptop_id,
            "source_root_id": laptop_root,
            "source_path": "clips/demo.mp4",
            "dest_device_id": phone_id,
            "dest_root_id": phone_ro_root,
            "dest_path": "incoming/demo.mp4",
            "size_bytes": 1048576_i64,
            "transport_mode": "lan_direct"
        }))
        .await;
    created.assert_created();
    let transfer_id = created.json()["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(created.json()["data"]["status"].as_str(), Some("pending"));

    // Cross-account stranger cannot list or cancel owner's transfer.
    app.post(format!("/storage-network/transfers/{transfer_id}/cancel"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Both Laptop (source) and Phone (dest) see the transfer + peer LAN IP + shared ticket.
    let laptop_pending = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    laptop_pending.assert_ok();
    assert_eq!(laptop_pending.json()["data"][0]["role"].as_str(), Some("source"));
    assert_eq!(
        laptop_pending.json()["data"][0]["peer_lan_addrs"][0].as_str(),
        Some("192.168.10.25:41821")
    );
    let laptop_ticket = laptop_pending.json()["data"][0]["transfer_ticket"]
        .as_str()
        .unwrap()
        .to_owned();

    let phone_pending = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    phone_pending.assert_ok();
    assert_eq!(phone_pending.json()["data"][0]["role"].as_str(), Some("dest"));
    assert_eq!(
        phone_pending.json()["data"][0]["transfer_ticket"].as_str(),
        Some(laptop_ticket.as_str())
    );

    // WebRTC/Iroh Control Plane signaling: Browser -> Phone, consumed once, then Phone -> Browser.
    let offer = app
        .post("/storage-network/signals")
        .acting_as(&owner)
        .json(json!({
            "to_device_id": phone_id,
            "transfer_id": transfer_id.parse::<i64>().unwrap(),
            "signal_kind": "webrtc_offer",
            "payload": { "sdp": "v=0...", "type": "offer" }
        }))
        .await;
    offer.assert_created();

    let phone_inbox = app
        .get("/api/v1/mesh/signals")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    phone_inbox.assert_ok();
    assert_eq!(phone_inbox.json()["data"].as_array().unwrap().len(), 1);
    assert_eq!(
        phone_inbox.json()["data"][0]["signal_kind"].as_str(),
        Some("webrtc_offer")
    );
    // One-time delivery: polling again yields empty inbox.
    let phone_inbox_second = app
        .get("/api/v1/mesh/signals")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    phone_inbox_second.assert_ok();
    assert_eq!(phone_inbox_second.json()["data"].as_array().unwrap().len(), 0);

    app.post("/api/v1/mesh/signals")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(json!({
            "transfer_id": transfer_id.parse::<i64>().unwrap(),
            "signal_kind": "webrtc_answer",
            "payload": { "sdp": "v=0...", "type": "answer" }
        }))
        .await
        .assert_created();

    let web_inbox = app.get("/storage-network/signals").acting_as(&owner).await;
    web_inbox.assert_ok();
    assert_eq!(
        web_inbox.json()["data"][0]["signal_kind"].as_str(),
        Some("webrtc_answer")
    );

    // Agent reports verified LAN completion -> clears pending list and records SHA-256.
    let fake_sha = "a".repeat(64);
    let done = app
        .post(format!("/api/v1/mesh/transfers/{transfer_id}/progress"))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({
            "status": "completed",
            "transport_mode": "lan_direct",
            "transferred_bytes": 1048576_i64,
            "size_bytes": 1048576_i64,
            "verified_sha256": fake_sha,
        }))
        .await;
    done.assert_ok();
    assert_eq!(done.json()["data"]["status"].as_str(), Some("completed"));
    assert_eq!(done.json()["data"]["verified_sha256"].as_str(), Some(fake_sha.as_str()));

    let after_done = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    after_done.assert_ok();
    assert_eq!(after_done.json()["data"].as_array().unwrap().len(), 0);

    // Authorized HTTP Range gateway checks owner, path confinement, Range bounds, and returns peer hints.
    app.get(format!(
        "/storage-network/devices/{laptop_id}/roots/{laptop_root}/stream?path=clips/demo.mp4"
    ))
    .acting_as(&stranger)
    .await
    .assert_not_found();

    app.get(format!(
        "/storage-network/devices/{laptop_id}/roots/{laptop_root}/stream?path=../etc/passwd"
    ))
    .acting_as(&owner)
    .await
    .assert_status(422);

    app.get(format!(
        "/storage-network/devices/{laptop_id}/roots/{laptop_root}/stream?path=clips/demo.mp4"
    ))
    .acting_as(&owner)
    .header("range", "bytes=500-100")
    .await
    .assert_status(416);

    let stream_hint = app
        .get(format!(
            "/storage-network/devices/{laptop_id}/roots/{laptop_root}/stream?path=clips/demo.mp4"
        ))
        .acting_as(&owner)
        .header("range", "bytes=0-65535")
        .await;
    stream_hint.assert_status(503);
    assert_eq!(stream_hint.json()["offline"].as_bool(), Some(false));
    assert_eq!(stream_hint.json()["requested_range"]["start"].as_u64(), Some(0));
    assert_eq!(stream_hint.json()["requested_range"]["end"].as_u64(), Some(65535));
    assert_eq!(
        stream_hint.json()["target"]["lan_addrs"][0].as_str(),
        Some("192.168.10.10:41820")
    );

    // Cross-device & Web Clipboard Sharing (`ROXI-21B.23`):
    // Web sends a link targeted to Phone -> Phone sees it, Laptop does not.
    let clip_sent = app
        .post("/storage-network/clipboard")
        .acting_as(&owner)
        .json(json!({
            "target_device_id": phone_id,
            "content_kind": "link",
            "body": "https://example.org/mesh-doc",
            "ttl_seconds": 900
        }))
        .await;
    clip_sent.assert_created();
    let clip_id = clip_sent.json()["data"]["id"].as_str().unwrap().to_owned();

    let phone_clips = app
        .get("/api/v1/mesh/clipboard")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    phone_clips.assert_ok();
    assert_eq!(
        phone_clips.json()["data"][0]["body"].as_str(),
        Some("https://example.org/mesh-doc")
    );

    let laptop_clips = app
        .get("/api/v1/mesh/clipboard")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    laptop_clips.assert_ok();
    assert_eq!(laptop_clips.json()["data"].as_array().unwrap().len(), 0);

    // Agent posts a broadcast snippet visible to Web UI, while stranger cannot delete owner's item.
    app.post("/api/v1/mesh/clipboard")
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({
            "content_kind": "text",
            "body": "rsync --info=progress2",
        }))
        .await
        .assert_created();

    let web_clips = app.get("/storage-network/clipboard").acting_as(&owner).await;
    web_clips.assert_ok();
    assert_eq!(web_clips.json()["data"].as_array().unwrap().len(), 2);

    app.delete(format!("/storage-network/clipboard/{clip_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    app.delete(format!("/storage-network/clipboard/{clip_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

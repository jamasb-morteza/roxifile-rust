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
        .json(json!({ "password": "password" }))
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

    for relay_url in [
        "http://192.168.10.25:8080/",
        "https://user:secret@relay.example.test/",
        "https://relay.example.test/?token=secret",
        "file:///tmp/relay",
    ] {
        app.post("/api/v1/mesh/heartbeat")
            .header("authorization", format!("Bearer {auth_token}"))
            .json(json!({"connection_type":"lan","iroh_node_id":"a".repeat(64),"relay_url":relay_url}))
            .await
            .assert_status(422);
    }
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(json!({"connection_type":"lan","relay_url":"https://relay.example.test/"}))
        .await
        .assert_status(422);
    let relayed = app
        .post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(json!({"connection_type":"lan","iroh_node_id":"a".repeat(64),"relay_url":"https://relay.example.test"}))
        .await;
    relayed.assert_ok();
    assert_eq!(
        relayed.json()["device"]["relay_url"].as_str(),
        Some("https://relay.example.test/")
    );

    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    laravel::db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;
    let sample = json!({"revision":1,"window_ms":2000,
        "upload":{"bytes_per_second":524288,"effective_bytes_per_second":1048576,"reason":"local_limit","paced":true},
        "download":{"bytes_per_second":0,"effective_bytes_per_second":8388608,"reason":"central_limit","paced":false}});
    let mut heartbeat =
        json!({"connection_type":"lan","iroh_node_id":"a".repeat(64),"quic_protocol_version":3,"qos_sample":sample});
    let telemetry = app
        .post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(heartbeat.clone())
        .await;
    telemetry.assert_ok();
    assert_eq!(telemetry.json()["device"]["qos_policy"]["upload_mib"], 8);
    assert_eq!(telemetry.json()["device"]["qos_policy"]["revision"], 1);
    let monitor = app.get("/admin/mesh-qos").acting_as(&admin).await;
    monitor.assert_ok();
    assert_eq!(monitor.json()["reporting_agents"], 1);
    assert_eq!(monitor.json()["upload_bps"], "524288");
    assert_eq!(monitor.json()["locally_paced_agents"], 1);
    assert_eq!(monitor.json()["min_upload_limit"], 1048576);
    heartbeat["qos_sample"]["upload"]["reason"] = json!("interactive_read");
    heartbeat["qos_sample"]["download"]["reason"] = json!("io_backpressure");
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(heartbeat.clone())
        .await
        .assert_ok();
    let monitor = app.get("/admin/mesh-qos").acting_as(&admin).await;
    monitor.assert_ok();
    assert_eq!(monitor.json()["interactive_agents"], 1);
    assert_eq!(monitor.json()["backpressure_agents"], 1);
    heartbeat["qos_sample"]["window_ms"] = json!(0);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(heartbeat)
        .await
        .assert_status(422);
    let device_db_id = device_id.parse::<i64>()?;
    laravel::db::query!(
        "UPDATE mesh_devices SET qos_sampled_at = clock_timestamp() - interval '121 seconds' WHERE id = {device_db_id}"
    )
    .update()
    .await?;
    let stale = app.get("/admin/mesh-qos").acting_as(&admin).await;
    stale.assert_ok();
    assert_eq!(stale.json()["reporting_agents"], 0);
    assert!(stale.json()["upload_bps"].is_null());

    let disabled_quic = app
        .post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(json!({"connection_type":"lan","lan_addrs":["192.168.1.42:41820"]}))
        .await;
    disabled_quic.assert_ok();
    assert!(disabled_quic.json()["device"]["iroh_node_id"].is_null());
    assert!(disabled_quic.json()["device"]["relay_url"].is_null());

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

    // Missing/wrong password is rejected and leaves existing bearer token valid.
    app.post(format!("/storage-network/devices/{device_id}/rotate"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(422);
    app.post(format!("/storage-network/devices/{device_id}/rotate"))
        .acting_as(&owner)
        .json(json!({ "password": "incorrect" }))
        .await
        .assert_status(403);
    app.get("/api/v1/mesh/manifest")
        .header("authorization", format!("Bearer {auth_token}"))
        .await
        .assert_ok();

    // Rotating device token with confirmed password invalidates old bearer token immediately.
    let rotated = app
        .post(format!("/storage-network/devices/{device_id}/rotate"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await;
    rotated.assert_ok();
    let new_token = rotated.json()["auth_token"].as_str().unwrap().to_owned();
    assert!(new_token.starts_with("rxm_"));
    assert_ne!(new_token, auth_token);
    let owner_id = i64::try_from(owner.id).unwrap();
    let audit = laravel::db::query!(
        "SELECT metadata::text AS metadata FROM account_security_audit_logs WHERE target_user_id={owner_id} AND event_type='mesh_device_token_rotated' ORDER BY id DESC LIMIT 1"
    )
    .select_one()
    .await?
    .unwrap();
    assert!(!audit.try_get::<String>("metadata")?.contains(&new_token));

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

    // Explicit QUIC requests must not create phantom jobs on older agents.
    let quic_request = json!({
        "source_device_id":laptop_id, "source_root_id":laptop_root, "source_path":"clips/demo.mp4",
        "dest_device_id":phone_id, "dest_root_id":phone_ro_root, "dest_path":"incoming/quic.mp4",
        "transport_mode":"iroh_p2p"
    });
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(quic_request.clone())
        .await
        .assert_status(409);
    // A valid older Iroh identity is not proof of publication-fence capability.
    for (token, node_id, addr) in [
        (&laptop_token, "a".repeat(64), "192.168.10.10:41820"),
        (&phone_token, "b".repeat(64), "192.168.10.25:41821"),
    ] {
        app.post("/api/v1/mesh/heartbeat")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({"connection_type":"lan","iroh_node_id":node_id,"lan_addrs":[addr]}))
            .await
            .assert_ok();
    }
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(quic_request.clone())
        .await
        .assert_status(409);
    let mut relay_request = quic_request;
    relay_request["transport_mode"] = json!("relay");
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(relay_request)
        .await
        .assert_status(422);
    for (token, node_id, addr) in [
        (&laptop_token, "a".repeat(64), "192.168.10.10:41820"),
        (&phone_token, "b".repeat(64), "192.168.10.25:41821"),
    ] {
        app.post("/api/v1/mesh/heartbeat")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({"connection_type":"lan","iroh_node_id":node_id,"quic_protocol_version":3,"lan_addrs":[addr]}))
            .await
            .assert_ok();
    }

    // A QUIC transfer cannot be downgraded by an agent or completed without its verified receipt.
    let quic_created = app
        .post("/storage-network/transfers")
        .acting_as(&owner)
        .json(json!({
            "source_device_id": laptop_id,
            "source_root_id": laptop_root,
            "source_path": "clips/demo.mp4",
            "dest_device_id": phone_id,
            "dest_root_id": phone_ro_root,
            "dest_path": "incoming/quic.mp4",
            "size_bytes": 1048576_i64,
            "expected_sha256": fake_sha,
            "transport_mode": "iroh_p2p"
        }))
        .await;
    quic_created.assert_created();
    let quic_id = quic_created.json()["data"]["id"].as_str().unwrap().to_owned();
    let progress_path = format!("/api/v1/mesh/transfers/{quic_id}/progress");
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0,"size_bytes":5}))
        .await
        .assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"completed","transport_mode":"iroh_p2p","transferred_bytes":1048576_i64,"verified_sha256":"0".repeat(64)}))
        .await.assert_not_found();

    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"in_progress","transport_mode":"lan_direct","transferred_bytes":0}))
        .await
        .assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {phone_token}"))
        .json(json!({"status":"completed","transport_mode":"iroh_p2p","transferred_bytes":1048576_i64,"verified_sha256":fake_sha}))
        .await.assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"completed","transport_mode":"iroh_p2p","transferred_bytes":1048576_i64}))
        .await
        .assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(
            json!({"status":"completed","transport_mode":"iroh_p2p","transferred_bytes":5,"verified_sha256":fake_sha}),
        )
        .await
        .assert_not_found();
    app.patch(format!("/storage-network/devices/{phone_id}/roots/{phone_ro_root}"))
        .acting_as(&owner)
        .json(json!({"allow_read":true,"allow_write":false,"allow_delete":false}))
        .await
        .assert_ok();
    let denied_pending = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    denied_pending.assert_ok();
    assert!(denied_pending.json()["data"].as_array().unwrap().is_empty());
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0}))
        .await
        .assert_not_found();
    app.patch(format!("/storage-network/devices/{phone_id}/roots/{phone_ro_root}"))
        .acting_as(&owner)
        .json(json!({"allow_read":true,"allow_write":true,"allow_delete":false}))
        .await
        .assert_ok();
    // No receiver ticket before capacity admission.
    let unarmed = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    unarmed.assert_ok();
    assert!(unarmed.json()["data"].as_array().unwrap().is_empty());
    let claim =
        json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0,"size_bytes":1048576_i64});
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_status(409);
    let alias = app.post(format!("/storage-network/devices/{phone_id}/roots"))
        .acting_as(&owner).json(json!({"label":"Same volume alias","root_kind":"directory","relative_label_path":"alias","allow_read":true,"allow_write":true})).await;
    alias.assert_created();
    let alias_root: i64 = alias.json()["data"]["id"].as_str().unwrap().parse().unwrap();
    let capacity_report = |free: i64| {
        json!({"connection_type":"lan","iroh_node_id":"b".repeat(64),"quic_protocol_version":3,
        "lan_addrs":["192.168.10.25:41821"],"roots":[{"root_id":phone_ro_root,"mount_identity":"linux-dev-77-ino-21","total_bytes":1073741824_i64,"free_bytes":free,"available":true},{"root_id":alias_root,"mount_identity":"linux-dev-77-ino-22","total_bytes":1073741824_i64,"free_bytes":free,"available":true}]})
    };
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(capacity_report(64 * 1024 * 1024))
        .await
        .assert_ok();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_status(409);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(capacity_report(1024 * 1024 * 1024))
        .await
        .assert_ok();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {phone_token}"))
        .json(claim.clone())
        .await
        .assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_ok();
    let armed = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    armed.assert_ok();
    assert_eq!(armed.json()["data"][0]["dest_path"].as_str(), Some("incoming/quic.mp4"));
    assert!(armed.json()["data"][0]["expires_at_unix"].as_str().is_some());
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0}))
        .await
        .assert_ok();
    let quic_db_id: i64 = quic_id.parse().unwrap();
    let reservation = laravel::db::query!(
        "SELECT reserved_bytes,reserved_volume,reserved_root_identity FROM mesh_transfers WHERE id = {quic_db_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(reservation.try_get::<i64>("reserved_bytes")?, 1048576);
    assert_eq!(reservation.try_get::<String>("reserved_volume")?, "77");
    assert_eq!(
        reservation.try_get::<String>("reserved_root_identity")?,
        "linux-dev-77-ino-21"
    );

    app.delete(format!("/storage-network/devices/{phone_id}/roots/{phone_ro_root}"))
        .acting_as(&owner)
        .header("accept", "application/json")
        .await
        .assert_status(409)
        .assert_json_path("message", "Shared root has an active or unreconciled Mesh reservation.");

    // Only the source can renew an active lease; both peers retain the same ticket.
    laravel::db::query!(
        "UPDATE mesh_transfers SET expires_at = clock_timestamp() + interval '60 seconds' WHERE id = {quic_db_id}"
    )
    .update()
    .await?;
    let before = laravel::db::query!("SELECT floor(extract(epoch FROM expires_at))::bigint AS expiry, ticket_hash FROM mesh_transfers WHERE id = {quic_db_id}").select_one().await?.unwrap();
    let dest_snapshot = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    dest_snapshot.assert_ok();
    assert_eq!(
        dest_snapshot.json()["data"][0]["expires_at_unix"]
            .as_str()
            .unwrap()
            .parse::<i64>()
            .unwrap(),
        before.try_get::<i64>("expiry")?
    );
    let source_snapshot = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    source_snapshot.assert_ok();
    assert!(
        source_snapshot.json()["data"][0]["expires_at_unix"]
            .as_str()
            .unwrap()
            .parse::<i64>()
            .unwrap()
            > before.try_get::<i64>("expiry")? + 1200
    );
    assert_eq!(
        source_snapshot.json()["data"][0]["transfer_ticket"],
        dest_snapshot.json()["data"][0]["transfer_ticket"]
    );
    let publication = json!({"status":"publishing","transport_mode":"iroh_p2p","transferred_bytes":1048576_i64,"size_bytes":1048576_i64,"verified_sha256":fake_sha});
    let completion = json!({"status":"completed","transport_mode":"iroh_p2p","transferred_bytes":1048576_i64,"size_bytes":1048576_i64,"verified_sha256":fake_sha});
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(completion.clone())
        .await
        .assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(publication.clone())
        .await
        .assert_status(409);
    app.post(&progress_path)
        .header("authorization", format!("Bearer {phone_token}"))
        .json(completion.clone())
        .await
        .assert_not_found();
    for _ in 0..2 {
        let authorized = app
            .post(&progress_path)
            .header("authorization", format!("Bearer {phone_token}"))
            .json(publication.clone())
            .await;
        authorized.assert_ok();
        assert_eq!(authorized.json()["data"]["publication_authorized"], true);
    }
    app.post(format!("/storage-network/transfers/{quic_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_status(409);
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"failed","transport_mode":"iroh_p2p","transferred_bytes":0}))
        .await
        .assert_not_found();
    app.post(&progress_path)
        .header("authorization", format!("Bearer {phone_token}"))
        .json(completion.clone())
        .await
        .assert_ok();
    // Either peer can replay the exact durable completion, not a different result.
    app.post(&progress_path)
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(completion.clone())
        .await
        .assert_ok();
    let mut conflicting = completion;
    conflicting["verified_sha256"] = json!("0".repeat(64));
    app.post(&progress_path)
        .header("authorization", format!("Bearer {phone_token}"))
        .json(conflicting)
        .await
        .assert_not_found();

    // Auto negotiation is resolved once from the current capability snapshots.
    for (token, node_id, addr) in [
        (&laptop_token, "a".repeat(64), "192.168.10.10:41820"),
        (&phone_token, "b".repeat(64), "192.168.10.25:41821"),
    ] {
        app.post("/api/v1/mesh/heartbeat")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({"connection_type":"lan","iroh_node_id":node_id,"quic_protocol_version":3,"lan_addrs":[addr]}))
            .await
            .assert_ok();
    }
    let automatic = json!({
        "source_device_id":laptop_id, "source_root_id":laptop_root, "source_path":"clips/demo.mp4",
        "dest_device_id":phone_id, "dest_root_id":phone_ro_root, "dest_path":"incoming/auto.mp4",
        "transport_mode":"auto"
    });
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(json!({"connection_type":"lan","iroh_node_id":"b".repeat(64),"quic_protocol_version":3,"relay_url":"https://relay.example.test","lan_addrs":["192.168.10.25:41821"]}))
        .await.assert_ok();
    let selected = app
        .post("/storage-network/transfers")
        .acting_as(&owner)
        .json(automatic.clone())
        .await;
    selected.assert_created();
    assert_eq!(selected.json()["data"]["transport_mode"].as_str(), Some("iroh_p2p"));
    let relay_pending = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    relay_pending.assert_ok();
    assert_eq!(
        relay_pending.json()["data"][0]["peer_relay_url"].as_str(),
        Some("https://relay.example.test/")
    );
    let auto_id = selected.json()["data"]["id"].as_str().unwrap().to_owned();
    app.post(format!("/storage-network/transfers/{auto_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_ok();
    // Cancellation is durable/idempotent; another user cannot inspect its state.
    app.post(format!("/storage-network/transfers/{auto_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.post(format!("/storage-network/transfers/{auto_id}/cancel"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.post(format!("/api/v1/mesh/transfers/{auto_id}/progress"))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(
            json!({"status":"completed","transport_mode":"iroh_p2p","transferred_bytes":1,"verified_sha256":fake_sha}),
        )
        .await
        .assert_not_found();
    app.post(format!("/api/v1/mesh/transfers/{auto_id}/progress"))
        .header("authorization",format!("Bearer {phone_token}"))
        .json(json!({"status":"publishing","transport_mode":"iroh_p2p","transferred_bytes":1,"size_bytes":1,"verified_sha256":fake_sha}))
        .await.assert_status(409);
    // Expiry is terminal and retires the secret, even when neither peer completes.
    let expired = app
        .post("/storage-network/transfers")
        .acting_as(&owner)
        .json(automatic.clone())
        .await;
    expired.assert_created();
    let expired_id: i64 = expired.json()["data"]["id"].as_str().unwrap().parse().unwrap();
    laravel::db::query!(
        "UPDATE mesh_transfers SET expires_at = clock_timestamp() - interval '1 second' WHERE id = {expired_id}"
    )
    .update()
    .await?;
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await
        .assert_ok();
    let row = laravel::db::query!("SELECT status, error_message, ticket_secret IS NULL AS retired, completed_at IS NOT NULL AS terminal FROM mesh_transfers WHERE id = {expired_id}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<String>("status")?, "failed");
    assert_eq!(row.try_get::<String>("error_message")?, "Transfer ticket expired.");
    assert!(row.try_get::<bool>("retired")? && row.try_get::<bool>("terminal")?);

    // Reset only the framework's test clock for the next burst of API requests.
    app.travel(2.minutes());
    // Existing work gets the first slot, even when it was created after a queued transfer.
    // Unknown-size jobs cannot be armed until the source declares the actual size.
    let mut queued_ids = Vec::new();
    for n in 0..2 {
        let mut queued = automatic.clone();
        queued["dest_path"] = json!(format!("incoming/priority-{n}.mp4"));
        queued["priority"] = json!(if n == 0 { "low" } else { "high" });
        if n == 0 {
            queued["dest_root_id"] = json!(alias_root);
        }
        let response = app
            .post("/storage-network/transfers")
            .acting_as(&owner)
            .json(queued)
            .await;
        response.assert_created();
        assert_eq!(response.json()["data"]["priority"], if n == 0 { "low" } else { "high" });
        queued_ids.push(response.json()["data"]["id"].as_str().unwrap().to_owned());
    }
    let mut invalid = automatic.clone();
    invalid["priority"] = json!("urgent");
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(invalid)
        .await
        .assert_status(422);
    let list = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    list.assert_ok();
    let body = list.json();
    let ids = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect::<Vec<_>>();
    assert!(
        ids.iter().position(|id| *id == queued_ids[1]).unwrap()
            < ids.iter().position(|id| *id == queued_ids[0]).unwrap()
    );
    let low_id = queued_ids[0].parse::<i64>()?;
    laravel::db::query!(
        "UPDATE mesh_transfers SET created_at = clock_timestamp() - interval '5 minutes' WHERE id = {low_id}"
    )
    .update()
    .await?;
    let aged = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    aged.assert_ok();
    let body = aged.json();
    let ids = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect::<Vec<_>>();
    assert!(
        ids.iter().position(|id| *id == queued_ids[0]).unwrap()
            < ids.iter().position(|id| *id == queued_ids[1]).unwrap()
    );
    app.travel(2.minutes());
    app.post(format!("/api/v1/mesh/transfers/{}/progress", queued_ids[1]))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0}))
        .await
        .assert_status(422);
    let claim =
        json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0,"size_bytes":1048576_i64});
    app.post(format!("/api/v1/mesh/transfers/{}/progress", queued_ids[1]))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_ok();
    app.post(format!("/api/v1/mesh/transfers/{}/progress", queued_ids[0]))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_status(429)
        .assert_json_path("message", "Mesh concurrency limit reached; transfer remains queued.");
    // Retrying the same admitted transfer is idempotent and keeps its one reservation.
    app.post(format!("/api/v1/mesh/transfers/{}/progress", queued_ids[1]))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_ok();
    let pending_dest = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {phone_token}"))
        .await;
    pending_dest.assert_ok();
    assert_eq!(pending_dest.json()["data"].as_array().unwrap().len(), 1);
    assert_eq!(
        pending_dest.json()["data"][0]["id"].as_str(),
        Some(queued_ids[1].as_str())
    );

    let queue = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {laptop_token}"))
        .await;
    queue.assert_ok();
    assert_eq!(queue.json()["data"][0]["id"].as_str(), Some(queued_ids[1].as_str()));
    assert_eq!(queue.json()["data"][1]["id"].as_str(), Some(queued_ids[0].as_str()));
    let first_id: i64 = queued_ids[0].parse().unwrap();
    let second_id: i64 = queued_ids[1].parse().unwrap();
    app.post(format!("/storage-network/transfers/{second_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_ok();
    // A cancelled receiver may still possess a recent ticket snapshot.
    app.post(format!("/api/v1/mesh/transfers/{first_id}/progress"))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_status(429)
        .assert_json_path("message", "Mesh concurrency limit reached; transfer remains queued.");
    // Test the end of the drain window without changing the host clock.
    laravel::db::query!(
        "UPDATE mesh_transfers SET completed_at = clock_timestamp() - interval '100 seconds' WHERE id = {second_id}"
    )
    .update()
    .await?;
    // The old capacity sample must still account for the cancelled reservation.
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(capacity_report(64 * 1024 * 1024 + 1048576))
        .await
        .assert_ok();
    // The previously completed transfer still consumes its hold until a post-drain sample.
    app.post(format!("/api/v1/mesh/transfers/{first_id}/progress"))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim.clone())
        .await
        .assert_status(409);
    laravel::db::query!(
        "UPDATE mesh_transfers SET completed_at = clock_timestamp() - interval '100 seconds' WHERE id = {quic_db_id}"
    )
    .update()
    .await?;
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(capacity_report(64 * 1024 * 1024 + 1048576))
        .await
        .assert_ok();
    app.post(format!("/api/v1/mesh/transfers/{first_id}/progress"))
        .header("authorization", format!("Bearer {laptop_token}"))
        .json(claim)
        .await
        .assert_ok();
    for id in queued_ids {
        app.post(format!("/storage-network/transfers/{id}/cancel"))
            .acting_as(&owner)
            .await
            .assert_ok();
    }

    // Android/older agents can withdraw their capability without persisting a stale endpoint.
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {phone_token}"))
        .json(json!({"connection_type":"lan","lan_addrs":["192.168.10.25:41821"]}))
        .await
        .assert_ok();
    let selected = app
        .post("/storage-network/transfers")
        .acting_as(&owner)
        .json(automatic)
        .await;
    selected.assert_created();
    assert_eq!(selected.json()["data"]["transport_mode"].as_str(), Some("lan_direct"));
    let auto_id = selected.json()["data"]["id"].as_str().unwrap().to_owned();
    app.post(format!("/storage-network/transfers/{auto_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_ok();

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

#[laravel::test]
async fn mesh_admission_caps_accounts_and_global_capacity(app: Application) -> laravel::Result<()> {
    fn sha256_hex(value: &str) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(value.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
    use laravel::db;

    // Real isolated database records; no network devices or external credentials.
    async fn pair(owner: i64, index: i64) -> laravel::Result<(i64, String)> {
        let mut devices = Vec::new();
        for direction in ["source", "dest"] {
            let token = format!("rxm_fixture_{owner}_{index}_{direction}");
            let digest = sha256_hex(&token);
            let name = format!("fixture-{index}-{direction}");
            let node = sha256_hex(&name);
            let id = db::query!(
                "INSERT INTO mesh_devices
                (user_id,name,platform,auth_token_hash,iroh_node_id,quic_protocol_version,connection_type,last_seen_at)
                VALUES ({owner},{name},'linux',{digest},{node},3,'lan',clock_timestamp()) RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .unwrap();
            let root = db::query!("INSERT INTO mesh_shared_roots
                (user_id,device_id,label,relative_label_path,allow_read,allow_write,mount_identity,total_bytes,free_bytes,capacity_reported_at)
                VALUES ({owner},{id},'fixture','fixture',true,true,'linux-dev-77-ino-21',1073741824,1073741824,clock_timestamp()) RETURNING id")
                .scalar::<i64>().await?.unwrap();
            devices.push((id, root, token));
        }
        let (source, source_root, token) = &devices[0];
        let (dest, dest_root, _) = &devices[1];
        let secret = format!("rxt_fixture_{owner}_{index}");
        let hash = sha256_hex(&secret);
        let id = db::query!(
            "INSERT INTO mesh_transfers
            (user_id,source_device_id,source_root_id,source_path,dest_device_id,dest_root_id,dest_path,
             ticket_secret,ticket_hash,transport_mode,expires_at)
            VALUES ({owner},{source},{source_root},'source.bin',{dest},{dest_root},'dest.bin',
                    {secret},{hash},'iroh_p2p',clock_timestamp()+interval '30 minutes') RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        Ok((id, token.clone()))
    }
    let claim =
        json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0,"size_bytes":1048576_i64});
    let mut last_slot = Vec::new();
    for account_index in 0..5 {
        let owner = User::factory().create().await?;
        let owner_id = i64::try_from(owner.id).unwrap();
        let wanted = match account_index {
            0 => 5,
            1..=2 => 4,
            3 => 4,
            _ => 1,
        };
        for index in 0..wanted {
            let (id, token) = pair(owner_id, index).await?;
            if (account_index == 3 && index == 3) || account_index == 4 {
                last_slot.push((id, token));
                continue;
            }
            let response = app
                .post(format!("/api/v1/mesh/transfers/{id}/progress"))
                .header("authorization", format!("Bearer {token}"))
                .json(claim.clone())
                .await;
            if account_index == 0 && index == 4 {
                response
                    .assert_status(429)
                    .assert_json_path("message", "Mesh concurrency limit reached; transfer remains queued.");
            } else {
                response.assert_ok();
            }
        }
    }
    let before = db::query!(
        "SELECT count(*)::bigint FROM mesh_transfers WHERE reserved_bytes IS NOT NULL AND status = 'in_progress'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(before, Some(15));
    let (a_id, a_token) = &last_slot[0];
    let (b_id, b_token) = &last_slot[1];
    let (a, b) = tokio::join!(
        app.post(format!("/api/v1/mesh/transfers/{a_id}/progress"))
            .header("authorization", format!("Bearer {a_token}"))
            .json(claim.clone()),
        app.post(format!("/api/v1/mesh/transfers/{b_id}/progress"))
            .header("authorization", format!("Bearer {b_token}"))
            .json(claim.clone())
    );
    if a.json()["data"]["status"] == "in_progress" {
        a.assert_ok();
        b.assert_status(429)
            .assert_json_path("message", "Mesh concurrency limit reached; transfer remains queued.");
    } else {
        b.assert_ok();
        a.assert_status(429)
            .assert_json_path("message", "Mesh concurrency limit reached; transfer remains queued.");
    }
    let after = db::query!(
        "SELECT count(*)::bigint FROM mesh_transfers WHERE reserved_bytes IS NOT NULL AND status = 'in_progress'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(after, Some(16));
    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;
    let monitor = app.get("/admin/mesh-qos").acting_as(&admin).await;
    monitor.assert_ok();
    assert_eq!(monitor.json()["occupied"], 16);
    assert_eq!(monitor.json()["admitted"], 16);
    assert_eq!(monitor.json()["queued"], 2);
    assert_eq!(monitor.json()["available"], 0);
    assert_eq!(monitor.json()["reserved_bytes"], "16777216");
    assert_eq!(monitor.json()["saturated_outgoing"], 16);
    assert_eq!(monitor.json()["saturated_peers"], 16);
    let (waiting_id, waiting_token) = if a.json()["data"]["status"] == "in_progress" {
        (b_id, b_token)
    } else {
        (a_id, a_token)
    };
    let policy = |revision, global_limit, account_limit, free_reserve_mib| json!({"revision":revision,"global_limit":global_limit,"account_limit":account_limit,"direction_limit":1,"peer_limit":1,"free_reserve_mib":free_reserve_mib,"password":"password"});
    app.patch("/admin/mesh-qos")
        .acting_as(&admin)
        .json(policy(1, 8, 4, 64))
        .await
        .assert_ok();
    let reduced = app.get("/admin/mesh-qos").acting_as(&admin).await;
    reduced.assert_ok();
    assert_eq!(reduced.json()["occupied"], 16);
    assert_eq!(reduced.json()["available"], 0);
    app.post(format!("/api/v1/mesh/transfers/{waiting_id}/progress"))
        .header("authorization", format!("Bearer {waiting_token}"))
        .json(claim.clone())
        .await
        .assert_status(429);
    app.patch("/admin/mesh-qos")
        .acting_as(&admin)
        .json(policy(2, 20, 5, 2048))
        .await
        .assert_ok();
    app.post(format!("/api/v1/mesh/transfers/{waiting_id}/progress"))
        .header("authorization", format!("Bearer {waiting_token}"))
        .json(claim.clone())
        .await
        .assert_status(409);
    app.patch("/admin/mesh-qos")
        .acting_as(&admin)
        .json(policy(3, 20, 5, 64))
        .await
        .assert_ok();
    app.post(format!("/api/v1/mesh/transfers/{waiting_id}/progress"))
        .header("authorization", format!("Bearer {waiting_token}"))
        .json(claim)
        .await
        .assert_ok();
    let mut fleet = policy(4, 20, 5, 64);
    fleet["fleet_mib"] = json!(100);
    app.patch("/admin/mesh-qos")
        .acting_as(&admin)
        .json(fleet)
        .await
        .assert_status(409);
    let expanded = app.get("/admin/mesh-qos").acting_as(&admin).await;
    expanded.assert_ok();
    assert_eq!(expanded.json()["occupied"], 17);
    assert_eq!(expanded.json()["available"], 3);
    Ok(())
}

#[allow(dead_code)]
#[path = "support/redis_app.rs"]
mod redis_app;

#[laravel::test(app = redis_app::playback_app)]
#[ignore = "requires installed redis-server; isolated private Unix socket"]
async fn mesh_heartbeat_propagates_owner_playback_pressure_and_expiry(app: Application) -> laravel::Result<()> {
    use app::domains::transfers::playback::{self, Pressure};
    use laravel::db;
    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;
    app.patch("/admin/mesh-qos").acting_as(&admin).json(json!({"revision":1,"global_limit":16,"account_limit":4,"direction_limit":1,"peer_limit":1,"free_reserve_mib":64,"adaptive_enabled":true,"password":"password"})).await.assert_ok();
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let mut tokens = Vec::new();
    for user in [&owner, &other] {
        let pair = app
            .post("/storage-network/pairings")
            .acting_as(user)
            .json(json!({"label":"Music fixture","platform":"linux"}))
            .await;
        pair.assert_created();
        let response = app
            .post("/api/v1/mesh/pair")
            .json(json!({"pairing_code":pair.json()["pairing_code"]}))
            .await;
        response.assert_created();
        tokens.push(response.json()["auth_token"].as_str().unwrap().to_owned());
    }
    let owner_id = i64::try_from(owner.id)?;
    let sample = json!({"connection_type":"lan","iroh_node_id":"a".repeat(64),"quic_protocol_version":3});
    for (pressure, label) in [(Pressure::Active, "active"), (Pressure::AtRisk, "at_risk")] {
        playback::record(owner_id, pressure).await?;
        let hb = app
            .post("/api/v1/mesh/heartbeat")
            .header("authorization", format!("Bearer {}", tokens[0]))
            .json(sample.clone())
            .await;
        hb.assert_ok().assert_json_path("device.qos_runtime.playback", label);
    }
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {}", tokens[1]))
        .json(sample.clone())
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.playback", "idle");
    let conn = laravel::redis::connection("cache")?;
    for suffix in ["active", "pressure"] {
        let key = format!("roxifile:playback:v1:{{{owner_id}}}:{suffix}");
        let _: i64 = conn.command("EXPIRE").arg(key).arg(0).await?;
    }
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {}", tokens[0]))
        .json(sample)
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.playback", "idle");
    Ok(())
}

#[laravel::test]
async fn mesh_bandwidth_leases_serialize_budget_rebalance_and_session_takeover(
    app: Application,
) -> laravel::Result<()> {
    use laravel::db;
    use sha2::{Digest, Sha256};
    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;
    let settings = |revision, budget| json!({"revision":revision,"global_limit":16,"account_limit":4,"direction_limit":1,"peer_limit":1,"free_reserve_mib":64,"upload_mib":64,"download_mib":64,"fleet_mib":budget,"password":"password"});
    app.patch("/admin/mesh-qos")
        .acting_as(&admin)
        .json(settings(1, 64))
        .await
        .assert_ok();
    let a = User::factory().create().await?;
    let b = User::factory().create().await?;
    let mut peers = Vec::new();
    let mut jobs = Vec::new();
    for (n, user) in [&a, &a, &b].into_iter().enumerate() {
        let owner = i64::try_from(user.id)?;
        let mut pair = Vec::new();
        for direction in ["source", "dest"] {
            let token = format!("rxm_lease_fixture_{owner}_{n}_{direction}");
            let digest = Sha256::digest(token.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            let label = format!("lease-{n}-{direction}");
            let id=db::query!("INSERT INTO mesh_devices(user_id,name,platform,auth_token_hash,quic_protocol_version,connection_type,last_seen_at) VALUES ({owner},{label},'linux',{digest},3,'lan',clock_timestamp()) RETURNING id").scalar::<i64>().await?.unwrap();
            let root=db::query!("INSERT INTO mesh_shared_roots(user_id,device_id,label,relative_label_path,allow_read,allow_write,mount_identity,total_bytes,free_bytes,capacity_reported_at) VALUES ({owner},{id},'fixture','fixture',true,true,'linux-dev-77-ino-21',1073741824,1073741824,clock_timestamp()) RETURNING id").scalar::<i64>().await?.unwrap();
            pair.push((id, root, token));
        }
        let (source, sroot, _) = &pair[0];
        let (dest, droot, _) = &pair[1];
        let secret = format!("rxt_lease_fixture_{n}");
        let hash = Sha256::digest(secret.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let job=db::query!("INSERT INTO mesh_transfers(user_id,source_device_id,source_root_id,source_path,dest_device_id,dest_root_id,dest_path,ticket_secret,ticket_hash,transport_mode,expires_at) VALUES ({owner},{source},{sroot},'source.bin',{dest},{droot},'dest.bin',{secret},{hash},'iroh_p2p',clock_timestamp()+interval '30 minutes') RETURNING id").scalar::<i64>().await?.unwrap();
        jobs.push(job);
        peers.extend(pair);
    }
    let hb = |index: usize, session: Option<&str>| {
        let mut body =
            json!({"connection_type":"lan","iroh_node_id":format!("{:064x}",index+1),"quic_protocol_version":3});
        if let Some(session) = session {
            body["qos_session"] = json!(session);
        }
        app.post("/api/v1/mesh/heartbeat")
            .header("authorization", format!("Bearer {}", peers[index].2))
            .json(body)
    };
    let sessions = (0..6).map(|i| format!("{:064x}", i + 100)).collect::<Vec<_>>();
    let mb = 1024 * 1024;
    // Legacy device cannot obtain a grant, and no scoped ticket is issued.
    hb(0, None)
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 0);
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {}", peers[0].2))
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    hb(0, Some(&sessions[0]))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 0);
    hb(1, Some(&sessions[1]))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.download_bps", 64 * mb);
    hb(0, Some(&sessions[0]))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 64 * mb);
    app.patch("/admin/mesh-qos")
        .acting_as(&admin)
        .json(settings(2, 32))
        .await
        .assert_status(409);
    // Duplicate process with same credentials cannot take the old lease.
    hb(0, Some(&"f".repeat(64)))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 0);
    hb(0, Some(&sessions[0]))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 64 * mb);
    for i in [2, 3, 4, 5] {
        hb(i, Some(&sessions[i])).await.assert_ok();
    }
    hb(0, Some(&sessions[0]))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 0);
    let monitor = app.get("/admin/mesh-qos").acting_as(&admin).await;
    monitor
        .assert_ok()
        .assert_json_path("leased_upload_bps", (64 * mb).to_string());
    // Simulate elapsed server hold on isolated fixture only, then race three accounts/devices.
    db::query!("UPDATE mesh_bandwidth_leases SET expires_at=clock_timestamp()-interval '1 second'")
        .statement()
        .await?;
    let (a1, a2, b1) = tokio::join!(
        hb(0, Some(&sessions[0])),
        hb(2, Some(&sessions[2])),
        hb(4, Some(&sessions[4]))
    );
    for response in [&a1, &a2, &b1] {
        response.assert_ok();
    }
    assert_eq!(a1.json()["device"]["qos_runtime"]["upload_bps"], 16 * mb);
    assert_eq!(a2.json()["device"]["qos_runtime"]["upload_bps"], 16 * mb);
    assert_eq!(b1.json()["device"]["qos_runtime"]["upload_bps"], 32 * mb);
    let (d1, d2, d3) = tokio::join!(
        hb(1, Some(&sessions[1])),
        hb(3, Some(&sessions[3])),
        hb(5, Some(&sessions[5]))
    );
    for response in [&d1, &d2, &d3] {
        response.assert_ok();
    }
    let monitor = app.get("/admin/mesh-qos").acting_as(&admin).await;
    monitor
        .assert_ok()
        .assert_json_path("leased_upload_bps", (64 * mb).to_string())
        .assert_json_path("leased_download_bps", (64 * mb).to_string())
        .assert_json_path("bandwidth_leases", 6);
    // A vanished account's previous grant remains held until its expiry.
    let gone = peers[4].0;
    let gone_dest = peers[5].0;
    db::query!(
        "UPDATE mesh_devices SET last_seen_at=clock_timestamp()-interval '21 seconds' WHERE id IN ({gone},{gone_dest})"
    )
    .statement()
    .await?;
    hb(0, Some(&sessions[0]))
        .await
        .assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 16 * mb);
    db::query!("UPDATE mesh_bandwidth_leases SET expires_at=clock_timestamp()-interval '1 second' WHERE device_id IN ({gone},{gone_dest})").statement().await?;
    let (a1, a2) = tokio::join!(hb(0, Some(&sessions[0])), hb(2, Some(&sessions[2])));
    a1.assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 32 * mb);
    a2.assert_ok()
        .assert_json_path("device.qos_runtime.upload_bps", 32 * mb);
    // The device must also have a valid lease on the destination side to obtain a ticket.
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", format!("Bearer {}", peers[0].2))
        .await
        .assert_ok()
        .assert_json_path("data.0.id", jobs[0].to_string());
    Ok(())
}

#[laravel::test]
async fn mesh_receipts_reconcile_retired_fenced_publication(app: Application) -> laravel::Result<()> {
    use laravel::db;
    fn digest(value: &str) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(value.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id).unwrap();
    let stranger_id = i64::try_from(stranger.id).unwrap();
    let mut peers = Vec::new();
    for (user_id, name) in [
        (owner_id, "source"),
        (owner_id, "destination"),
        (stranger_id, "stranger"),
    ] {
        let token = format!("rxm_receipt_fixture_{user_id}_{name}");
        let token_hash = digest(&token);
        let node = digest(name);
        let id = db::query!(
            "INSERT INTO mesh_devices
          (user_id,name,platform,auth_token_hash,iroh_node_id,quic_protocol_version,connection_type,last_seen_at)
          VALUES ({user_id},{name},'linux',{token_hash},{node},3,'lan',clock_timestamp()) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        let root = db::query!("INSERT INTO mesh_shared_roots
          (user_id,device_id,label,relative_label_path,allow_read,allow_write,mount_identity,total_bytes,free_bytes,capacity_reported_at)
          VALUES ({user_id},{id},'receipt fixture','fixture',true,true,'linux-dev-77-ino-21',1073741824,1073741824,clock_timestamp()) RETURNING id")
          .scalar::<i64>().await?.unwrap();
        peers.push((id, root, token));
    }
    let (source, source_root, source_token) = &peers[0];
    let (dest, dest_root, dest_token) = &peers[1];
    let secret = "rxt_receipt_fixture";
    let fingerprint = digest(secret);
    let sha = digest("receipt fixture bytes");
    let id = db::query!(
        "INSERT INTO mesh_transfers
       (user_id,source_device_id,source_root_id,source_path,dest_device_id,dest_root_id,dest_path,
        ticket_secret,ticket_hash,transport_mode,expires_at)
       VALUES ({owner_id},{source},{source_root},'source.bin',{dest},{dest_root},'dest.bin',
               {secret},{fingerprint},'iroh_p2p',clock_timestamp()+interval '30 minutes') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let progress = format!("/api/v1/mesh/transfers/{id}/progress");
    let endpoint = format!("/api/v1/mesh/transfers/{id}/receipt");
    let receipt = json!({"root_id":dest_root,"root_identity":"linux-dev-77-ino-21",
        "ticket_fingerprint":fingerprint,"size_bytes":1048576_i64,"sha256":sha});
    let source_auth = format!("Bearer {source_token}");
    let dest_auth = format!("Bearer {dest_token}");
    app.post(&endpoint).json(receipt.clone()).await.assert_status(401);
    app.post(&progress)
        .header("authorization", &source_auth)
        .json(
            json!({"status":"in_progress","transport_mode":"iroh_p2p","transferred_bytes":0,"size_bytes":1048576_i64}),
        )
        .await
        .assert_ok();
    // Admission alone never authorizes a receipt.
    app.post(&endpoint)
        .header("authorization", &dest_auth)
        .json(receipt.clone())
        .await
        .assert_not_found();
    app.post(&progress).header("authorization",&dest_auth)
        .json(json!({"status":"publishing","transport_mode":"iroh_p2p","transferred_bytes":1048576_i64,"size_bytes":1048576_i64,"verified_sha256":sha}))
        .await.assert_ok();
    // Retire ticket and withdraw source access; a receipt acknowledges an existing write.
    db::query!("UPDATE mesh_transfers SET expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", &dest_auth)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    db::query!("UPDATE mesh_devices SET revoked_at=clock_timestamp() WHERE id={source}")
        .update()
        .await?;
    db::query!("UPDATE mesh_shared_roots SET allow_write=false WHERE id={dest_root}")
        .update()
        .await?;
    let expired =
        db::query!("SELECT status,ticket_secret IS NULL AS retired, error_message FROM mesh_transfers WHERE id={id}")
            .select_one()
            .await?
            .unwrap();
    assert_eq!(expired.try_get::<String>("status")?, "failed");
    assert!(expired.try_get::<bool>("retired")?);
    assert_eq!(
        expired.try_get::<String>("error_message")?,
        "Publication outcome unknown: reconciliation required."
    );
    // Old terminal timestamps plus fresh observations do not release an unresolved fence.
    db::query!("UPDATE mesh_transfers SET completed_at=clock_timestamp()-interval '100 seconds' WHERE id={id}")
        .update()
        .await?;
    db::query!("UPDATE mesh_shared_roots SET capacity_reported_at=clock_timestamp() WHERE id={dest_root}")
        .update()
        .await?;
    app.delete(format!("/storage-network/devices/{dest}/roots/{dest_root}"))
        .acting_as(&owner)
        .header("accept", "application/json")
        .await
        .assert_status(409);
    app.post(&endpoint)
        .header("authorization", &source_auth)
        .json(receipt.clone())
        .await
        .assert_status(401);
    app.post(&endpoint)
        .header("authorization", format!("Bearer {}", peers[2].2))
        .json(receipt.clone())
        .await
        .assert_not_found();
    for (key, value) in [
        ("root_identity", json!("linux-dev-77-ino-22")),
        ("ticket_fingerprint", json!("a".repeat(64))),
        ("sha256", json!("b".repeat(64))),
        ("size_bytes", json!(1048575)),
        ("root_id", json!(source_root)),
    ] {
        let mut mismatch = receipt.clone();
        mismatch[key] = value;
        app.post(&endpoint)
            .header("authorization", &dest_auth)
            .json(mismatch)
            .await
            .assert_not_found();
    }
    db::query!("UPDATE mesh_devices SET revoked_at=clock_timestamp() WHERE id={dest}")
        .update()
        .await?;
    app.post(&endpoint)
        .header("authorization", &dest_auth)
        .json(receipt.clone())
        .await
        .assert_status(401);
    db::query!("UPDATE mesh_devices SET revoked_at=NULL WHERE id={dest}")
        .update()
        .await?;
    // Two identical receipts race; both acknowledge exactly one durable result.
    let (a, b) = tokio::join!(
        app.post(&endpoint)
            .header("authorization", &dest_auth)
            .json(receipt.clone()),
        app.post(&endpoint)
            .header("authorization", &dest_auth)
            .json(receipt.clone())
    );
    a.assert_ok().assert_json_path("acknowledged", true);
    b.assert_ok().assert_json_path("acknowledged", true);
    let completed = db::query!("SELECT status,ticket_secret IS NULL AS retired, completed_at::text AS receipt_time FROM mesh_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(completed.try_get::<String>("status")?, "completed");
    assert!(completed.try_get::<bool>("retired")?);
    app.post(&endpoint)
        .header("authorization", &dest_auth)
        .json(receipt)
        .await
        .assert_ok();
    let time = db::query!("SELECT completed_at::text FROM mesh_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(time, completed.try_get::<String>("receipt_time")?);
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", &dest_auth)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    Ok(())
}

#[laravel::test]
async fn scoped_lan_requires_admission_and_destination_fence(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let mut peers = Vec::new();
    for (name, platform) in [("Phone source", "android"), ("Linux destination", "linux")] {
        let pair = app
            .post("/storage-network/pairings")
            .acting_as(&owner)
            .json(json!({"label":name,"platform":platform}))
            .await;
        pair.assert_created();
        let response = app
            .post("/api/v1/mesh/pair")
            .json(json!({"pairing_code":pair.json()["pairing_code"],"device_name":name}))
            .await;
        response.assert_created();
        let id: i64 = response.json()["device"]["id"].as_str().unwrap().parse().unwrap();
        let token = format!("Bearer {}", response.json()["auth_token"].as_str().unwrap());
        let root=app.post(format!("/storage-network/devices/{id}/roots")).acting_as(&owner)
            .json(json!({"label":"Fixture","root_kind":"directory","relative_label_path":"fixture","allow_read":true,"allow_write":true})).await;
        root.assert_created();
        let rid: i64 = root.json()["data"]["id"].as_str().unwrap().parse().unwrap();
        peers.push((id, rid, token));
    }
    let (src, sr, sa) = &peers[0];
    let (dst, dr, da) = &peers[1];
    let heartbeat = |version| json!({"connection_type":"lan","lan_protocol_version":version,"lan_addrs":["192.168.10.25:41821"],"roots":[{"root_id":dr,"available":true,"mount_identity":"linux-dev-77-ino-21","total_bytes":1073741824_i64,"free_bytes":1073741824_i64}]});
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(heartbeat(2))
        .await
        .assert_status(422);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(heartbeat(1))
        .await
        .assert_ok();
    let digest = "a".repeat(64);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(heartbeat(0))
        .await
        .assert_ok();
    app.post("/storage-network/transfers").acting_as(&owner).json(json!({"source_device_id":src,"source_root_id":sr,"source_path":"input.bin","dest_device_id":dst,"dest_root_id":dr,"dest_path":"output.bin","transport_mode":"lan_direct"})).await.assert_status(409);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(heartbeat(1))
        .await
        .assert_ok();
    let response=app.post("/storage-network/transfers").acting_as(&owner).json(json!({"source_device_id":src,"source_root_id":sr,"source_path":"input.bin","dest_device_id":dst,"dest_root_id":dr,"dest_path":"output.bin","transport_mode":"lan_direct","expected_sha256":digest})).await;
    response.assert_created();
    let id = response.json()["data"]["id"].as_str().unwrap().to_owned();
    let url = format!("/api/v1/mesh/transfers/{id}/progress");
    let source = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", sa)
        .await;
    source.assert_ok().assert_json_path("data.0.lan_scoped", true);
    let ticket = source.json()["data"][0]["transfer_ticket"].as_str().unwrap().to_owned();
    use sha2::{Digest, Sha256};
    let fingerprint: String = Sha256::digest(ticket.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", da)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    let claim =
        json!({"status":"in_progress","transport_mode":"lan_direct","transferred_bytes":0,"size_bytes":1048576_i64});
    let publish = json!({"status":"publishing","transport_mode":"lan_direct","transferred_bytes":1048576_i64,"size_bytes":1048576_i64,"verified_sha256":digest});
    let complete = json!({"status":"completed","transport_mode":"lan_direct","transferred_bytes":1048576_i64,"size_bytes":1048576_i64,"verified_sha256":digest});
    app.post(&url)
        .header("authorization", sa)
        .json(complete.clone())
        .await
        .assert_not_found();
    app.post(&url)
        .header("authorization", da)
        .json(claim.clone())
        .await
        .assert_not_found();
    app.post(&url)
        .header("authorization", sa)
        .json(claim.clone())
        .await
        .assert_ok();
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", da)
        .await
        .assert_ok()
        .assert_json_path("data.0.lan_scoped", true);
    // Capability withdrawal never downgrades an existing scoped transfer.
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(heartbeat(0))
        .await
        .assert_ok();
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", da)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    app.post(&url)
        .header("authorization", da)
        .json(publish.clone())
        .await
        .assert_status(409);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(heartbeat(1))
        .await
        .assert_ok();
    app.post(&url)
        .header("authorization", sa)
        .json(publish.clone())
        .await
        .assert_status(409);
    let mut downgrade = complete.clone();
    downgrade["transport_mode"] = json!("webrtc");
    app.post(&url)
        .header("authorization", sa)
        .json(downgrade)
        .await
        .assert_not_found();
    app.post(&url)
        .header("authorization", da)
        .json(publish)
        .await
        .assert_ok();
    app.post(format!("/storage-network/transfers/{id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_status(409);
    app.post(&url)
        .header("authorization", sa)
        .json(complete.clone())
        .await
        .assert_not_found();
    // Independent receipt works for the scoped LAN destination as well.
    let receipt = json!({"root_id":dr,"root_identity":"linux-dev-77-ino-21","ticket_fingerprint":fingerprint,"size_bytes":1048576_i64,"sha256":digest});
    let endpoint = format!("/api/v1/mesh/transfers/{id}/receipt");
    app.post(&endpoint)
        .header("authorization", sa)
        .json(receipt.clone())
        .await
        .assert_not_found();
    app.post(&endpoint)
        .header("authorization", da)
        .json(receipt)
        .await
        .assert_ok()
        .assert_json_path("acknowledged", true);
    app.post(&url)
        .header("authorization", sa)
        .json(complete)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn enrolled_lan_identity_is_immutable(app: Application) -> laravel::Result<()> {
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    fn key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_pkcs8(Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap().as_ref()).unwrap()
    }
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    let owner = User::factory().create().await?;
    let mut peers = Vec::new();
    for name in ["Source fixture", "Destination fixture"] {
        let pair = app
            .post("/storage-network/pairings")
            .acting_as(&owner)
            .json(json!({"label":name,"platform":"linux"}))
            .await;
        pair.assert_created();
        let response = app
            .post("/api/v1/mesh/pair")
            .json(json!({"pairing_code":pair.json()["pairing_code"],"device_name":name}))
            .await;
        response.assert_created();
        let id = response.json()["device"]["id"]
            .as_str()
            .unwrap()
            .parse::<i64>()
            .unwrap();
        let auth = format!("Bearer {}", response.json()["auth_token"].as_str().unwrap());
        let root=app.post(format!("/storage-network/devices/{id}/roots")).acting_as(&owner)
            .json(json!({"label":"Fixture","root_kind":"directory","relative_label_path":"fixture","allow_read":true,"allow_write":true})).await;
        root.assert_created();
        let rid = root.json()["data"]["id"].as_str().unwrap().parse::<i64>().unwrap();
        peers.push((id, rid, auth, key()));
    }
    let (src, sr, sa, sk) = &peers[0];
    let (dst, dr, da, dk) = &peers[1];
    let heartbeat = |id: i64, root: i64, k: &Ed25519KeyPair| {
        let public = hex(k.public_key().as_ref());
        let proof = hex(k
            .sign(format!("roxifile/lan-identity/2:{id}:{public}").as_bytes())
            .as_ref());
        json!({"connection_type":"lan","lan_protocol_version":2,"lan_public_key":public,"lan_key_proof":proof,
            "lan_addrs":["192.168.10.25:41821"],"roots":[{"root_id":root,"available":true,"mount_identity":"linux-dev-77-ino-21","total_bytes":1073741824_i64,"free_bytes":1073741824_i64}]})
    };
    let source = heartbeat(*src, *sr, sk);
    let dest = heartbeat(*dst, *dr, dk);
    let mut bad = source.clone();
    bad["lan_key_proof"] = json!("0".repeat(128));
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", sa)
        .json(bad)
        .await
        .assert_status(422);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(source.clone())
        .await
        .assert_status(422);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(dest.clone())
        .await
        .assert_ok();
    let create = json!({"source_device_id":src,"source_root_id":sr,"source_path":"input.bin","dest_device_id":dst,
        "dest_root_id":dr,"dest_path":"output.bin","transport_mode":"lan_direct","expected_sha256":"a".repeat(64)});
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(create.clone())
        .await
        .assert_status(409);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", sa)
        .json(source.clone())
        .await
        .assert_ok();
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", sa)
        .json(source.clone())
        .await
        .assert_ok();
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", sa)
        .json(heartbeat(*src, *sr, &key()))
        .await
        .assert_status(409);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", sa)
        .json(heartbeat(*src, *sr, dk))
        .await
        .assert_status(409);
    let transfer = app
        .post("/storage-network/transfers")
        .acting_as(&owner)
        .json(create.clone())
        .await;
    transfer.assert_created();
    let id = transfer.json()["data"]["id"].as_str().unwrap().to_owned();
    let url = format!("/api/v1/mesh/transfers/{id}/progress");
    let pending = app
        .get("/api/v1/mesh/transfers/pending")
        .header("authorization", sa)
        .await;
    pending
        .assert_ok()
        .assert_json_path("data.0.lan_authenticated", true)
        .assert_json_path("data.0.local_lan_public_key", source["lan_public_key"].clone())
        .assert_json_path("data.0.peer_lan_public_key", dest["lan_public_key"].clone());
    let claim =
        json!({"status":"in_progress","transport_mode":"lan_direct","transferred_bytes":0,"size_bytes":1048576_i64});
    app.post(&url).header("authorization", sa).json(claim).await.assert_ok();
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", da)
        .await
        .assert_ok()
        .assert_json_path("data.0.lan_authenticated", true)
        .assert_json_path("data.0.peer_lan_public_key", source["lan_public_key"].clone());
    // Capability withdrawal retains the pin; it cannot re-enable v1.
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(json!({"connection_type":"lan","lan_protocol_version":1}))
        .await
        .assert_ok();
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", da)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", sa)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    app.post("/storage-network/transfers")
        .acting_as(&owner)
        .json(create)
        .await
        .assert_status(409);
    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", da)
        .json(dest)
        .await
        .assert_ok();
    let publish = json!({"status":"publishing","transport_mode":"lan_direct","transferred_bytes":1048576_i64,"size_bytes":1048576_i64,"verified_sha256":"a".repeat(64)});
    app.post(&url)
        .header("authorization", da)
        .json(publish)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn mesh_control_session_fences_cloned_processes(app: Application) -> laravel::Result<()> {
    use laravel::db;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use sha2::{Digest, Sha256};
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    let owner = User::factory().create().await?;
    let pair = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({"label":"Session fixture","platform":"linux"}))
        .await;
    pair.assert_created();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({"pairing_code":pair.json()["pairing_code"]}))
        .await;
    paired.assert_created();
    let id = paired.json()["device"]["id"].as_str().unwrap().parse::<i64>().unwrap();
    let auth = format!("Bearer {}", paired.json()["auth_token"].as_str().unwrap());
    let key =
        Ed25519KeyPair::from_pkcs8(Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap().as_ref()).unwrap();
    let public = hex(key.public_key().as_ref());
    let enrollment = hex(key
        .sign(format!("roxifile/lan-identity/2:{id}:{public}").as_bytes())
        .as_ref());
    let session_a = "1".repeat(64);
    let session_b = "2".repeat(64);
    let heartbeat = |session: &str, timestamp: i64| {
        let digest = hex(&Sha256::digest(session.as_bytes()));
        let proof = hex(key
            .sign(format!("roxifile/control-session/1:{id}:{digest}:{timestamp}").as_bytes())
            .as_ref());
        json!({"connection_type":"lan","lan_protocol_version":2,"lan_public_key":public,"lan_key_proof":enrollment,
            "control_session_proof":proof,"control_session_timestamp":timestamp})
    };
    let now = laravel::now().timestamp().as_second();
    let endpoint = "/api/v1/mesh/heartbeat";
    app.get("/api/v1/mesh/identity")
        .header("authorization", &auth)
        .await
        .assert_ok()
        .assert_json_path("device_id", id.to_string());
    app.post(endpoint)
        .header("authorization", &auth)
        .header("x-roxifile-session", &session_a)
        .json(heartbeat(&session_b, now))
        .await
        .assert_status(422);
    app.post(endpoint)
        .header("authorization", &auth)
        .header("x-roxifile-session", &session_a)
        .json(heartbeat(&session_a, now - 120))
        .await
        .assert_status(422);
    let (a, b) = tokio::join!(
        app.post(endpoint)
            .header("authorization", &auth)
            .header("x-roxifile-session", &session_a)
            .json(heartbeat(&session_a, now)),
        app.post(endpoint)
            .header("authorization", &auth)
            .header("x-roxifile-session", &session_b)
            .json(heartbeat(&session_b, now))
    );
    let live = if a.status() == 200 {
        a.assert_ok();
        b.assert_status(409);
        &session_a
    } else {
        b.assert_ok();
        a.assert_status(409);
        &session_b
    };
    let other = if live == &session_a { &session_b } else { &session_a };
    app.get("/api/v1/mesh/manifest")
        .header("authorization", &auth)
        .await
        .assert_status(401);
    app.get("/api/v1/mesh/manifest")
        .header("authorization", &auth)
        .header("x-roxifile-session", other)
        .await
        .assert_status(401);
    app.get("/api/v1/mesh/manifest")
        .header("authorization", &auth)
        .header("x-roxifile-session", live)
        .await
        .assert_ok();
    app.post(endpoint)
        .header("authorization", &auth)
        .json(json!({"connection_type":"lan","lan_protocol_version":0}))
        .await
        .assert_status(401);
    app.post(endpoint)
        .header("authorization", &auth)
        .header("x-roxifile-session", other)
        .json(heartbeat(other, now))
        .await
        .assert_status(409);
    // Expire only this isolated fixture's lease; a second process can claim afterward.
    db::query!(
        "UPDATE mesh_devices SET control_session_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}"
    )
    .update()
    .await?;
    app.get("/api/v1/mesh/manifest")
        .header("authorization", &auth)
        .header("x-roxifile-session", live)
        .await
        .assert_status(401);
    app.post(endpoint)
        .header("authorization", &auth)
        .header("x-roxifile-session", other)
        .json(heartbeat(other, now))
        .await
        .assert_ok();
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", &auth)
        .header("x-roxifile-session", live)
        .await
        .assert_status(401);
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", &auth)
        .header("x-roxifile-session", other)
        .await
        .assert_ok();
    app.post(format!("/storage-network/devices/{id}/rotate"))
        .acting_as(&owner)
        .json(json!({ "password": "incorrect" }))
        .await
        .assert_status(403);
    let rotated = app
        .post(format!("/storage-network/devices/{id}/rotate"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await;
    rotated.assert_ok();
    let new_auth = format!("Bearer {}", rotated.json()["auth_token"].as_str().unwrap());
    app.post(endpoint)
        .header("authorization", &auth)
        .header("x-roxifile-session", other)
        .json(heartbeat(other, now))
        .await
        .assert_status(401);
    app.get("/api/v1/mesh/manifest")
        .header("authorization", &new_auth)
        .header("x-roxifile-session", other)
        .await
        .assert_status(401);
    app.post(endpoint)
        .header("authorization", &new_auth)
        .header("x-roxifile-session", other)
        .json(heartbeat(other, now))
        .await
        .assert_ok();
    app.delete(format!("/storage-network/devices/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get("/api/v1/mesh/identity")
        .header("authorization", &new_auth)
        .await
        .assert_status(401);
    app.post(endpoint)
        .header("authorization", &new_auth)
        .header("x-roxifile-session", other)
        .json(heartbeat(other, now))
        .await
        .assert_status(401);
    Ok(())
}

#[laravel::test]
async fn mesh_reenrollment_retires_device_without_inheriting_grants(app: Application) -> laravel::Result<()> {
    use laravel::db;
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let mut peers = Vec::new();
    for (name, platform) in [("Lost key fixture", "linux"), ("Peer fixture", "android")] {
        let pairing = app
            .post("/storage-network/pairings")
            .acting_as(&owner)
            .json(json!({"label":name,"platform":platform}))
            .await;
        pairing.assert_created();
        let response = app
            .post("/api/v1/mesh/pair")
            .json(json!({"pairing_code":pairing.json()["pairing_code"]}))
            .await;
        response.assert_created();
        let id = response.json()["device"]["id"]
            .as_str()
            .unwrap()
            .parse::<i64>()
            .unwrap();
        let auth = format!("Bearer {}", response.json()["auth_token"].as_str().unwrap());
        let root=app.post(format!("/storage-network/devices/{id}/roots")).acting_as(&owner).json(json!({"label":"Fixture","root_kind":"directory","relative_label_path":"fixture","allow_read":true,"allow_write":true})).await;
        root.assert_created();
        let rid = root.json()["data"]["id"].as_str().unwrap().parse::<i64>().unwrap();
        peers.push((id, rid, auth));
    }
    let (src, sr, auth) = &peers[0];
    let (dst, dr, peer_auth) = &peers[1];
    let transfer=app.post("/storage-network/transfers").acting_as(&owner).json(json!({"source_device_id":src,"source_root_id":sr,
        "source_path":"input.bin","dest_device_id":dst,"dest_root_id":dr,"dest_path":"output.bin","transport_mode":"lan_direct"})).await;
    transfer.assert_created();
    let tid = transfer.json()["data"]["id"].as_str().unwrap().parse::<i64>().unwrap();
    let url = format!("/storage-network/devices/{src}/reenroll");
    app.post(&url)
        .acting_as(&stranger)
        .json(json!({"password":"password"}))
        .await
        .assert_not_found();
    app.post(&url)
        .acting_as(&owner)
        .json(json!({"password":"incorrect"}))
        .await
        .assert_status(403);
    app.get("/api/v1/mesh/manifest")
        .header("authorization", auth)
        .await
        .assert_ok();
    let replacement = app
        .post(&url)
        .acting_as(&owner)
        .json(json!({"password":"password"}))
        .await;
    replacement.assert_created();
    let code = replacement.json()["pairing_code"].as_str().unwrap().to_owned();
    app.get("/api/v1/mesh/manifest")
        .header("authorization", auth)
        .await
        .assert_status(401);
    app.get("/api/v1/mesh/transfers/pending")
        .header("authorization", peer_auth)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));
    let state = db::query!("SELECT status,ticket_secret IS NULL AS retired FROM mesh_transfers WHERE id={tid}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(state.try_get::<String>("status")?, "cancelled");
    assert!(state.try_get::<bool>("retired")?);
    app.post(&url)
        .acting_as(&owner)
        .json(json!({"password":"password"}))
        .await
        .assert_status(409);
    let enrolled = app.post("/api/v1/mesh/pair").json(json!({"pairing_code":code})).await;
    enrolled.assert_created();
    assert_ne!(enrolled.json()["device"]["id"], src.to_string());
    enrolled.assert_json_path("device.roots", json!([]));
    app.post("/api/v1/mesh/pair")
        .json(json!({"pairing_code":code}))
        .await
        .assert_status(403);
    let owner_id = i64::try_from(owner.id).unwrap();
    let audit=db::query!("SELECT metadata::text AS metadata FROM account_security_audit_logs WHERE target_user_id={owner_id} AND event_type='mesh_device_reenrollment_issued'").select_one().await?.unwrap();
    assert!(!audit.try_get::<String>("metadata")?.contains(&code));
    Ok(())
}

#[laravel::test]
async fn agent_can_register_confined_root_without_delete_privilege(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let created = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "Self-Register Box", "platform": "linux" }))
        .await;
    created.assert_created();
    let code = created.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({ "pairing_code": code }))
        .await;
    paired.assert_created();
    let auth = format!("Bearer {}", paired.json()["auth_token"].as_str().unwrap());

    app.post("/api/v1/mesh/roots")
        .json(json!({
            "label": "RoxiFile",
            "relative_label_path": "RoxiFile",
            "allow_read": true,
            "allow_write": true
        }))
        .await
        .assert_status(401);

    let first = app
        .post("/api/v1/mesh/roots")
        .header("authorization", &auth)
        .json(json!({
            "label": "RoxiFile",
            "root_kind": "directory",
            "relative_label_path": "RoxiFile",
            "allow_read": true,
            "allow_write": true,
            "allow_delete": true
        }))
        .await;
    first.assert_created();
    let first_id = first.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(first.json()["allow_read"], true);
    assert_eq!(first.json()["allow_write"], true);
    assert_eq!(first.json()["allow_delete"], false);

    let second = app
        .post("/api/v1/mesh/roots")
        .header("authorization", &auth)
        .json(json!({
            "label": "RoxiFile",
            "root_kind": "directory",
            "relative_label_path": "RoxiFile",
            "allow_read": true,
            "allow_write": true
        }))
        .await;
    second.assert_created();
    assert_eq!(second.json()["id"].as_str().unwrap(), first_id);

    app.post("/api/v1/mesh/roots")
        .header("authorization", &auth)
        .json(json!({
            "label": "Escape",
            "relative_label_path": "../escape",
            "allow_read": true,
            "allow_write": true
        }))
        .await
        .assert_status(422);

    let device_id: i64 = paired.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    app.delete(format!("/storage-network/devices/{device_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.post("/api/v1/mesh/roots")
        .header("authorization", &auth)
        .json(json!({
            "label": "AfterRevoke",
            "relative_label_path": "AfterRevoke",
            "allow_read": true,
            "allow_write": true
        }))
        .await
        .assert_status(401);
    Ok(())
}

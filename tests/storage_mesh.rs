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

    // Agent sends heartbeat reporting direct Iroh connection and root capacity.
    let hb = app
        .post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {auth_token}"))
        .json(json!({
            "connection_type": "direct",
            "agent_version": "0.1.1",
            "iroh_node_id": "iroh_node_demo_abc123",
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
    assert_eq!(hb.json()["device"]["connection_type"].as_str(), Some("direct"));
    assert_eq!(
        hb.json()["device"]["roots"][0]["free_bytes"].as_str(),
        Some("1250000000")
    );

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

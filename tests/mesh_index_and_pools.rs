#[allow(dead_code)]
#[path = "support/telegram_simulator.rs"]
mod simulator;
#[path = "support/tus_app.rs"]
mod tus_app;

use app::{
    config::SpoolStorage,
    domains::{
        telegram::{
            provider, publication,
            registry::{self, ConnectionKind},
        },
        transfers::durable::{
            self,
            pipeline::{self, TickOutcome},
        },
    },
    models::User,
};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};
use simulator::{Fault, Simulator};
use std::{num::NonZeroU32, time::Duration};
use tus_app::isolated_tus_app;

async fn stage_verified_telegram_file(
    app: &Application,
    user: &User,
    session_id: i64,
    filename_b64: &str,
    bytes: &[u8],
) -> laravel::Result<i64> {
    let owner = i64::try_from(user.id)?;
    let created = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", bytes.len().to_string())
        .header("roxifile-telegram-session", session_id.to_string())
        .header(
            "upload-metadata",
            format!("filename {filename_b64},filetype dGV4dC9wbGFpbg=="),
        )
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let binding = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(5), Fault::None).await?;

    for (index, chunk) in bytes.chunks(512 * 1024).enumerate() {
        app.patch(&location)
            .acting_as(user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", (index * 512 * 1024).to_string())
            .header("content-type", "application/offset+octet-stream")
            .body(chunk.to_vec())
            .await
            .assert_no_content();
    }

    let width = NonZeroU32::new(2).unwrap();
    let mut ready = false;
    for _ in 0..64 {
        if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "pool-test", width)
            .await?
            .outcome
            == TickOutcome::ReadyToPublish
        {
            ready = true;
            break;
        }
    }
    assert!(ready, "simulated upload reached ReadyToPublish");
    publication::publish_and_verify(&spool, &sim, binding).await?;

    let file_id = db::query!(
        "SELECT f.id
         FROM files f
         JOIN upload_transfers t ON t.id = f.object_id
         JOIN telegram_upload_bindings b ON b.transfer_id = t.id
         WHERE f.user_id = {owner} AND b.session_id = {session_id}
         ORDER BY f.id DESC
         LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(file_id)
}

async fn pair_device_and_root(
    app: &Application,
    owner: &User,
    label: &str,
    platform: &str,
    allow_read: bool,
    allow_write: bool,
    free_bytes: i64,
) -> (i64, String, i64) {
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(owner)
        .json(json!({ "label": label, "platform": platform }))
        .await;
    pairing.assert_created();
    let pairing_code = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({
            "pairing_code": pairing_code,
            "device_name": label,
            "agent_version": "0.3.0",
        }))
        .await;
    paired.assert_created();
    let device_id: i64 = paired.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    let token = paired.json()["auth_token"].as_str().unwrap().to_owned();

    let root_resp = app
        .post(format!("/storage-network/devices/{device_id}/roots"))
        .acting_as(owner)
        .json(json!({
            "label": "Camera",
            "root_kind": "directory",
            "relative_label_path": "dcim/camera",
            "allow_read": allow_read,
            "allow_write": allow_write,
        }))
        .await;
    root_resp.assert_created();
    let root_id: i64 = root_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "connection_type": "lan",
            "agent_version": "0.3.0",
            "roots": [{
                "root_id": root_id,
                "total_bytes": free_bytes.saturating_mul(2),
                "free_bytes": free_bytes,
                "available": true,
            }]
        }))
        .await
        .assert_ok();

    (device_id, token, root_id)
}

#[laravel::test(app = isolated_tus_app)]
async fn mesh_distributed_index_permission_search_and_mobile_photo_backup_work(
    app: Application,
) -> laravel::Result<()> {
    app.get("/storage-network/index/search").await.assert_status(401);
    app.get("/storage-network/mobile-backups").await.assert_status(401);
    app.get("/api/v1/mesh/photo-backup-policy").await.assert_status(401);

    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let tg_session = registry::create(owner_id, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', label='Photo Backup TG', is_default=true,
             telegram_account_id=910001, verified_home_dc=2, encrypted_snapshot='sim-photo'
         WHERE id={tg_session}"
    )
    .update()
    .await?;

    let (device_id, token, root_id) =
        pair_device_and_root(&app, &owner, "Pixel 9 Phone", "android", true, false, 50_000_000).await;

    // 1) Reject confined path traversal and foreign roots when syncing index.
    app.post("/api/v1/mesh/index")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "root_id": root_id,
            "upserts": [{
                "relative_path": "../secret.jpg",
                "mime_type": "image/jpeg",
                "size_bytes": 123,
                "modified_at_unix": 1734150000,
            }]
        }))
        .await
        .assert_status(422);

    let img_sha_pending = "11".repeat(32);
    let img_sha_backed = "22".repeat(32);
    let vid_sha = "33".repeat(32);
    let sync = app
        .post("/api/v1/mesh/index")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "root_id": root_id,
            "upserts": [
                {
                    "relative_path": "2026/vacation_sunset.jpg",
                    "mime_type": "image/jpeg",
                    "size_bytes": 4096,
                    "sha256_hex": img_sha_pending,
                    "modified_at_unix": 1734150100,
                },
                {
                    "relative_path": "2026/holiday_clip.mp4",
                    "mime_type": "video/mp4",
                    "size_bytes": 81920,
                    "sha256_hex": vid_sha,
                    "modified_at_unix": 1734150200,
                },
                {
                    "relative_path": "docs/notes.txt",
                    "mime_type": "text/plain",
                    "size_bytes": 512,
                    "sha256_hex": img_sha_backed,
                    "modified_at_unix": 1734150050,
                }
            ]
        }))
        .await;
    sync.assert_ok();
    assert_eq!(sync.json()["upserted"].as_u64(), Some(3));

    // 2) Permission-aware search filters by query/mime and reports reachability honestly.
    let s_img = app
        .get("/storage-network/index/search?q=vacation&mime_prefix=image/")
        .acting_as(&owner)
        .await;
    s_img.assert_ok();
    assert_eq!(s_img.json()["data"].as_array().unwrap().len(), 1);
    assert_eq!(s_img.json()["data"][0]["device_online"].as_bool(), Some(true));
    assert_eq!(s_img.json()["data"][0]["content_reachable"].as_bool(), Some(true));
    assert_eq!(
        s_img.json()["data"][0]["has_verified_backup_copy"].as_bool(),
        Some(false)
    );

    // Stranger sees zero entries.
    let s_stranger = app
        .get("/storage-network/index/search?q=vacation")
        .acting_as(&stranger)
        .await;
    s_stranger.assert_ok();
    assert!(s_stranger.json()["data"].as_array().unwrap().is_empty());

    // Offline device distinguishes cached metadata (`content_reachable: false`) from live availability.
    db::query!(
        "UPDATE mesh_devices
         SET last_seen_at = clock_timestamp() - interval '10 minutes'
         WHERE id = {device_id}"
    )
    .update()
    .await?;
    let s_offline = app
        .get("/storage-network/index/search?q=vacation")
        .acting_as(&owner)
        .await;
    s_offline.assert_ok();
    assert_eq!(s_offline.json()["data"].as_array().unwrap().len(), 1);
    assert_eq!(s_offline.json()["data"][0]["device_online"].as_bool(), Some(false));
    assert_eq!(s_offline.json()["data"][0]["content_reachable"].as_bool(), Some(false));

    let s_only_online = app
        .get("/storage-network/index/search?q=vacation&only_online=true")
        .acting_as(&owner)
        .await;
    s_only_online.assert_ok();
    assert!(s_only_online.json()["data"].as_array().unwrap().is_empty());

    // Revoking allow_read hides indexed metadata immediately and blocks agent re-indexing.
    app.patch(format!("/storage-network/devices/{device_id}/roots/{root_id}"))
        .acting_as(&owner)
        .json(json!({ "allow_read": false, "allow_write": false, "allow_delete": false }))
        .await
        .assert_ok();
    let s_revoked = app
        .get("/storage-network/index/search?q=vacation")
        .acting_as(&owner)
        .await;
    s_revoked.assert_ok();
    assert!(s_revoked.json()["data"].as_array().unwrap().is_empty());
    app.post("/api/v1/mesh/index")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "root_id": root_id, "upserts": [] }))
        .await
        .assert_status(403);

    // Restore allow_read and configure mobile photo backup policy (images only).
    app.patch(format!("/storage-network/devices/{device_id}/roots/{root_id}"))
        .acting_as(&owner)
        .json(json!({ "allow_read": true, "allow_write": false, "allow_delete": false }))
        .await
        .assert_ok();

    let backup_policy = app
        .put("/storage-network/mobile-backups")
        .acting_as(&owner)
        .json(json!({
            "device_id": device_id,
            "source_root_id": root_id,
            "enabled": true,
            "destination_kind": "telegram",
            "destination_telegram_session_id": tg_session,
            "wifi_only": true,
            "charging_only": true,
            "min_battery_percent": 30,
            "include_videos": false,
        }))
        .await;
    backup_policy.assert_ok();
    assert_eq!(backup_policy.json()["data"]["pending_media_count"].as_str(), Some("1"));
    assert_eq!(backup_policy.json()["data"]["min_battery_percent"].as_i64(), Some(30));

    let policy_id = backup_policy.json()["data"]["id"].as_str().unwrap().to_owned();
    let agent_manifest = app
        .get("/api/v1/mesh/photo-backup-policy")
        .header("authorization", format!("Bearer {token}"))
        .await;
    agent_manifest.assert_ok();
    assert_eq!(agent_manifest.json()["policies"].as_array().unwrap().len(), 1);
    assert_eq!(
        agent_manifest.json()["policies"][0]["pending_media_count"].as_str(),
        Some("1")
    );

    // Enabling include_videos includes the MP4 in pending count; deleting path enforces owner isolation.
    let updated_policy = app
        .put("/storage-network/mobile-backups")
        .acting_as(&owner)
        .json(json!({
            "device_id": device_id,
            "source_root_id": root_id,
            "enabled": true,
            "destination_kind": "telegram",
            "destination_telegram_session_id": tg_session,
            "include_videos": true,
        }))
        .await;
    updated_policy.assert_ok();
    assert_eq!(updated_policy.json()["data"]["pending_media_count"].as_str(), Some("2"));

    app.delete(format!("/storage-network/mobile-backups/{policy_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("/storage-network/mobile-backups/{policy_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn storage_pools_placement_failover_and_honest_offline_availability_work(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let tg_session = registry::create(owner_id, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', label='Pool TG Primary', is_default=true,
             telegram_account_id=910002, verified_home_dc=2, encrypted_snapshot='sim-pool',
             quota_bytes=5000
         WHERE id={tg_session}"
    )
    .update()
    .await?;

    let s3_resp = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Pool S3 Failover",
            "endpoint_url": "http://127.0.0.1:9999",
            "region": "us-east-1",
            "bucket": "roxi-pool",
            "key_prefix": "pool",
            "access_key_id": "AKIA_POOL_01",
            "secret_access_key": "pool-secret-never-leak",
            "path_style": true,
            "quota_bytes": 50000,
        }))
        .await;
    s3_resp.assert_created();
    let s3_id: i64 = s3_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    let (mesh_device_id, token, mesh_root_id) =
        pair_device_and_root(&app, &owner, "Home NAS", "linux", true, true, 120_000).await;

    // 1) Create pools: `primary_with_failover`, `most_free_space`, and `redundant_mirror`.
    let primary_pool_resp = app
        .post("/storage-network/pools")
        .acting_as(&owner)
        .json(json!({
            "name": "Primary Tier Pool",
            "placement_policy": "primary_with_failover",
            "min_verified_replicas": 1,
            "allow_failover": true,
            "members": [
                { "provider_kind": "telegram", "telegram_session_id": tg_session, "priority": 10, "role": "primary" },
                { "provider_kind": "s3", "s3_connection_id": s3_id, "priority": 20, "role": "failover" },
                { "provider_kind": "mesh", "mesh_device_id": mesh_device_id, "mesh_root_id": mesh_root_id, "priority": 30, "role": "replica" },
            ]
        }))
        .await;
    primary_pool_resp.assert_created();
    let primary_pool_id: i64 = primary_pool_resp.json()["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(primary_pool_resp.json()["data"]["status"].as_str(), Some("healthy"));

    let space_pool_resp = app
        .post("/storage-network/pools")
        .acting_as(&owner)
        .json(json!({
            "name": "Most Free Pool",
            "placement_policy": "most_free_space",
            "min_verified_replicas": 1,
            "allow_failover": true,
            "members": [
                { "provider_kind": "telegram", "telegram_session_id": tg_session, "priority": 10, "role": "primary" },
                { "provider_kind": "s3", "s3_connection_id": s3_id, "priority": 20, "role": "replica" },
                { "provider_kind": "mesh", "mesh_device_id": mesh_device_id, "mesh_root_id": mesh_root_id, "priority": 30, "role": "replica" },
            ]
        }))
        .await;
    space_pool_resp.assert_created();
    let space_pool_id: i64 = space_pool_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    let mirror_pool_resp = app
        .post("/storage-network/pools")
        .acting_as(&owner)
        .json(json!({
            "name": "Redundant Mirror Pool",
            "placement_policy": "redundant_mirror",
            "min_verified_replicas": 2,
            "allow_failover": true,
            "members": [
                { "provider_kind": "telegram", "telegram_session_id": tg_session, "priority": 10, "role": "primary" },
                { "provider_kind": "s3", "s3_connection_id": s3_id, "priority": 20, "role": "replica" },
                { "provider_kind": "mesh", "mesh_device_id": mesh_device_id, "mesh_root_id": mesh_root_id, "priority": 30, "role": "failover" },
            ]
        }))
        .await;
    mirror_pool_resp.assert_created();
    let mirror_pool_id: i64 = mirror_pool_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    // Cross-user isolation on pool endpoints.
    app.post(format!("/storage-network/pools/{primary_pool_id}/resolve-placement"))
        .acting_as(&stranger)
        .json(json!({ "required_bytes": 1024 }))
        .await
        .assert_not_found();

    // 2) Placement resolution: healthy primary vs failover vs most_free_space vs redundant_mirror.
    let res_primary = app
        .post(format!("/storage-network/pools/{primary_pool_id}/resolve-placement"))
        .acting_as(&owner)
        .json(json!({ "required_bytes": 1024 }))
        .await;
    res_primary.assert_ok();
    assert_eq!(res_primary.json()["failover_activated"].as_bool(), Some(false));
    assert_eq!(
        res_primary.json()["selected_targets"][0]["provider_kind"].as_str(),
        Some("telegram")
    );

    let res_space = app
        .post(format!("/storage-network/pools/{space_pool_id}/resolve-placement"))
        .acting_as(&owner)
        .json(json!({ "required_bytes": 1024 }))
        .await;
    res_space.assert_ok();
    // Mesh root has 120,000 free > S3 50,000 > Telegram 5,000.
    assert_eq!(
        res_space.json()["selected_targets"][0]["provider_kind"].as_str(),
        Some("mesh")
    );

    // Stage a real verified file on Telegram + insert verified S3 replica + index on Mesh before testing failover.
    let payload = b"pool-failover-verified-bytes-0123456789".to_vec();
    let sha_bytes: Vec<u8> = Sha256::digest(&payload).to_vec();
    let mut sha_hex = String::new();
    for b in &sha_bytes {
        use std::fmt::Write as _;
        let _ = write!(sha_hex, "{b:02x}");
    }
    let file_id = stage_verified_telegram_file(&app, &owner, tg_session, "cG9vbC50eHQ=", &payload).await?;
    let payload_len = i64::try_from(payload.len())?;

    db::query!(
        "INSERT INTO s3_object_replicas (user_id, s3_connection_id, file_id, object_key, size_bytes, sha256)
         VALUES ({owner_id}, {s3_id}, {file_id}, 'pool/verified.txt', {payload_len}, {sha_bytes})"
    )
    .insert()
    .await?;

    app.post("/api/v1/mesh/index")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "root_id": mesh_root_id,
            "upserts": [{
                "relative_path": "verified/pool.txt",
                "mime_type": "text/plain",
                "size_bytes": payload_len,
                "sha256_hex": sha_hex,
                "modified_at_unix": 1734150500,
            }]
        }))
        .await
        .assert_ok();

    // Open Telegram circuit -> primary_with_failover switches write placement to Mesh/S3 failover,
    // AND read availability switches to healthy verified S3 replica (`read_failover_active: true`).
    db::query!(
        "UPDATE telegram_sessions
         SET circuit_state='open', cooldown_until=clock_timestamp() + interval '60 seconds', cooldown_reason='flood_wait'
         WHERE id={tg_session}"
    )
    .update()
    .await?;

    let res_failover = app
        .post(format!("/storage-network/pools/{primary_pool_id}/resolve-placement"))
        .acting_as(&owner)
        .json(json!({ "required_bytes": 1024 }))
        .await;
    res_failover.assert_ok();
    assert_eq!(res_failover.json()["failover_activated"].as_bool(), Some(true));
    assert_eq!(res_failover.json()["skipped_members"].as_array().unwrap().len(), 1);

    let avail_failover = app
        .get(format!(
            "/storage-network/pools/{mirror_pool_id}/availability/{file_id}"
        ))
        .acting_as(&owner)
        .await;
    avail_failover.assert_ok();
    assert_eq!(avail_failover.json()["available_now"].as_bool(), Some(true));
    assert_eq!(avail_failover.json()["meets_redundancy_target"].as_bool(), Some(true));
    assert_eq!(avail_failover.json()["verified_accessible_copies"].as_u64(), Some(2));
    assert_eq!(avail_failover.json()["verified_offline_copies"].as_u64(), Some(1));
    assert_eq!(avail_failover.json()["read_failover_active"].as_bool(), Some(true));
    assert_eq!(
        avail_failover.json()["recommended_read_target"]["provider_kind"].as_str(),
        Some("s3")
    );

    // Redundant mirror with S3 also disabled -> only 1 healthy member (< 2 min_verified_replicas) -> 503 fail closed!
    app.patch(format!("/storage-network/s3/{s3_id}"))
        .acting_as(&owner)
        .json(json!({ "enabled": false }))
        .await
        .assert_ok();
    app.post(format!("/storage-network/pools/{mirror_pool_id}/resolve-placement"))
        .acting_as(&owner)
        .json(json!({ "required_bytes": 1024 }))
        .await
        .assert_status(503);

    // Take Mesh offline too -> zero accessible verified copies -> `available_now: false`, `recommended_read_target: null`.
    db::query!(
        "UPDATE mesh_devices
         SET last_seen_at = clock_timestamp() - interval '10 minutes'
         WHERE id = {mesh_device_id}"
    )
    .update()
    .await?;
    let avail_none = app
        .get(format!(
            "/storage-network/pools/{mirror_pool_id}/availability/{file_id}"
        ))
        .acting_as(&owner)
        .await;
    avail_none.assert_ok();
    assert_eq!(avail_none.json()["available_now"].as_bool(), Some(false));
    assert_eq!(avail_none.json()["verified_accessible_copies"].as_u64(), Some(0));
    assert_eq!(avail_none.json()["verified_offline_copies"].as_u64(), Some(3));
    assert!(avail_none.json()["recommended_read_target"].is_null());

    // Cross-user isolation and delete pool.
    app.delete(format!("/storage-network/pools/{mirror_pool_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("/storage-network/pools/{mirror_pool_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

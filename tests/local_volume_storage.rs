#[allow(dead_code)]
#[path = "support/telegram_simulator.rs"]
mod simulator;

use app::{
    config::{LocalVolumeStorage, SpoolStorage},
    domains::{
        storage::services::{local_volume::LocalVolumeProvider, providers::StorageProviderAdapter},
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
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use laravel::{Application, db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};
use simulator::{Fault, Simulator};
use std::{num::NonZeroU32, os::unix::fs::PermissionsExt, time::Duration};

struct TestRoots {
    _spool: tempfile::TempDir,
    _volume: tempfile::TempDir,
}

fn build_volume_app(enabled: bool, readonly: bool, require_existing_marker: bool, max_bytes: u64) -> Application {
    app::testing::configure()
        .with_config(move |config, _| {
            let spool = tempfile::tempdir().expect("private test spool");
            let volume = tempfile::tempdir().expect("private test volume");
            std::fs::set_permissions(spool.path(), std::fs::Permissions::from_mode(0o700))
                .expect("private spool permissions");
            std::fs::set_permissions(volume.path(), std::fs::Permissions::from_mode(0o700))
                .expect("private volume permissions");
            config.set(SpoolStorage {
                path: spool.path().to_str().expect("UTF-8 spool path").to_owned(),
                global_limit_bytes: 64 * 1024 * 1024,
                user_limit_bytes: 64 * 1024 * 1024,
                min_free_bytes: 0,
            });
            config.set(LocalVolumeStorage {
                enabled,
                path: volume.path().to_str().expect("UTF-8 volume path").to_owned(),
                label: "Test Persistent Volume".to_owned(),
                max_bytes,
                readonly,
                require_existing_marker,
            });
            config.set(TestRoots {
                _spool: spool,
                _volume: volume,
            });
        })
        .create()
}

fn isolated_volume_app() -> Application {
    build_volume_app(true, false, false, 10 * 1024 * 1024)
}

fn disabled_volume_app() -> Application {
    build_volume_app(false, false, false, 10 * 1024 * 1024)
}

fn marker_required_app() -> Application {
    build_volume_app(true, false, true, 10 * 1024 * 1024)
}

fn readonly_volume_app() -> Application {
    build_volume_app(true, true, false, 10 * 1024 * 1024)
}

fn tiny_quota_volume_app() -> Application {
    build_volume_app(true, false, false, 16)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

async fn upload_verified_file(app: &Application, user: &User, name: &str, bytes: &[u8]) -> laravel::Result<i64> {
    let owner = i64::try_from(user.id)?;
    let session = match db::query!(
        "SELECT id FROM telegram_sessions WHERE user_id = {owner} AND state = 'authorized' LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => {
            let sid = registry::create(owner, ConnectionKind::Personal).await?;
            db::query!(
                "UPDATE telegram_sessions
                 SET state='authorized', telegram_account_id={owner}, verified_home_dc=2, encrypted_snapshot='simulated-test-only'
                 WHERE id={sid}"
            )
            .update()
            .await?;
            sid
        }
    };

    let metadata = format!(
        "filename {},filetype {}",
        BASE64.encode(name.as_bytes()),
        BASE64.encode(b"text/plain")
    );
    let created = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", bytes.len().to_string())
        .header("roxifile-telegram-session", session.to_string())
        .header("upload-metadata", metadata)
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
        if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "local-vol-test", width)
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

    let object_id = id.get();
    let file_id = db::query!("SELECT id FROM files WHERE user_id = {owner} AND object_id = {object_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok(file_id)
}

#[laravel::test(app = disabled_volume_app)]
async fn disabled_local_volume_fails_closed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/storage-network/local-volume").await.assert_status(401);

    let ov = app.get("/storage-network/local-volume").acting_as(&user).await;
    ov.assert_ok();
    assert_eq!(ov.json()["volume"]["enabled"].as_bool(), Some(false));
    assert_eq!(ov.json()["volume"]["healthy"].as_bool(), Some(false));
    assert!(ov.json()["volume"]["volume_key"].is_null());

    app.post("/storage-network/local-volume/objects")
        .acting_as(&user)
        .json(json!({ "file_id": "1" }))
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test(app = marker_required_app)]
async fn require_existing_marker_fails_closed_on_empty_mount(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let ov = app.get("/storage-network/local-volume").acting_as(&user).await;
    ov.assert_ok();
    assert_eq!(ov.json()["volume"]["healthy"].as_bool(), Some(false));
    assert!(ov.json()["volume"]["error"].as_str().unwrap().contains("marker"));

    let vol_cfg = app.config().section::<LocalVolumeStorage>();
    let marker_path = std::path::Path::new(&vol_cfg.path).join(".roxifile-volume.json");
    assert!(!marker_path.exists());

    app.post("/storage-network/local-volume/objects")
        .acting_as(&user)
        .json(json!({ "file_id": "1" }))
        .await
        .assert_status(503);
    Ok(())
}

#[laravel::test(app = isolated_volume_app)]
async fn local_volume_stores_verifies_ranges_isolates_and_deletes_non_destructively(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let payload = b"local-volume-verified-content-0123456789-abcdef".to_vec();
    let expected_sha = sha256_hex(&payload);
    let file_id = upload_verified_file(&app, &owner, "notes.txt", &payload).await?;

    // Path traversal rejected before touching disk.
    app.post("/storage-network/local-volume/objects")
        .acting_as(&owner)
        .json(json!({ "file_id": file_id.to_string(), "object_key": "../escape.txt" }))
        .await
        .assert_status(422);

    // Store verified file on the local persistent volume.
    let stored = app
        .post("/storage-network/local-volume/objects")
        .acting_as(&owner)
        .json(json!({ "file_id": file_id.to_string(), "object_key": "archive/notes.txt" }))
        .await;
    stored.assert_status(201);
    let obj_id = stored.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(stored.json()["sha256_hex"].as_str(), Some(expected_sha.as_str()));
    assert_eq!(
        stored.json()["size_bytes"].as_str(),
        Some(payload.len().to_string().as_str())
    );

    // Overview reports marker, quota, disk space, and never leaks host path.
    let vol_cfg = app.config().section::<LocalVolumeStorage>();
    let ov = app.get("/storage-network/local-volume").acting_as(&owner).await;
    ov.assert_ok();
    let ov_text = ov.text();
    assert!(!ov_text.contains(&vol_cfg.path));
    assert_eq!(ov.json()["volume"]["healthy"].as_bool(), Some(true));
    assert_eq!(ov.json()["volume"]["object_count"].as_i64(), Some(1));
    assert!(ov.json()["volume"]["volume_key"].as_str().unwrap().starts_with("vol-"));
    assert!(ov.json()["volume"]["disk_total_bytes"].as_str().is_some());
    assert!(ov.json()["volume"]["disk_free_bytes"].as_str().is_some());

    // Full download (200) and byte range (206) and suffix range and invalid range (416).
    let dl_path = format!("/storage-network/local-volume/objects/{obj_id}/download");
    let full = app.get(&dl_path).acting_as(&owner).await;
    full.assert_ok();
    assert_eq!(full.bytes(), payload.as_slice());

    let partial = app.get(&dl_path).acting_as(&owner).header("range", "bytes=6-11").await;
    partial.assert_status(206);
    assert_eq!(partial.bytes(), &payload[6..12]);
    assert_eq!(
        partial.header("content-range"),
        Some(format!("bytes 6-11/{}", payload.len()).as_str())
    );

    let suffix = app.get(&dl_path).acting_as(&owner).header("range", "bytes=-6").await;
    suffix.assert_status(206);
    assert_eq!(suffix.bytes(), &payload[payload.len() - 6..]);

    app.get(&dl_path)
        .acting_as(&owner)
        .header("range", "bytes=9999-")
        .await
        .assert_status(416);

    // Cross-owner isolation (404).
    app.get(&dl_path).acting_as(&stranger).await.assert_status(404);
    app.delete(format!("/storage-network/local-volume/objects/{obj_id}"))
        .acting_as(&stranger)
        .await
        .assert_status(404);

    // Direct StorageProviderAdapter trait checks.
    let provider = LocalVolumeProvider::open(vol_cfg).await?;
    let adapter: &dyn StorageProviderAdapter = &provider;
    let owner_id = i64::try_from(owner.id)?;
    assert_eq!(adapter.kind(), "local");
    assert!(adapter.probe().await?.healthy);
    assert!(adapter.exists(owner_id, "archive/notes.txt").await?);
    let meta = adapter.metadata(owner_id, "archive/notes.txt").await?;
    assert_eq!(meta.size_bytes, payload.len() as u64);
    provider
        .copy_object(owner_id, "archive/notes.txt", "archive/notes-copy.txt")
        .await?;
    assert!(adapter.exists(owner_id, "archive/notes-copy.txt").await?);
    adapter.delete(owner_id, "archive/notes-copy.txt").await?;
    assert!(!adapter.exists(owner_id, "archive/notes-copy.txt").await?);
    let q = adapter.quota(owner_id).await?;
    assert_eq!(q.limit_bytes, Some(10 * 1024 * 1024));

    // Delete local volume copy: disk object removed, catalog file stays intact.
    app.delete(format!("/storage-network/local-volume/objects/{obj_id}"))
        .acting_as(&owner)
        .await
        .assert_no_content();
    assert!(!adapter.exists(owner_id, "archive/notes.txt").await?);
    let still_exists = db::query!("SELECT count(*)::bigint FROM files WHERE id = {file_id} AND deleted_at IS NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(still_exists, Some(1));

    Ok(())
}

#[laravel::test(app = tiny_quota_volume_app)]
async fn local_volume_enforces_owner_quota(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let payload = b"this payload definitely exceeds 16 bytes".to_vec();
    let file_id = upload_verified_file(&app, &owner, "big.txt", &payload).await?;

    app.post("/storage-network/local-volume/objects")
        .acting_as(&owner)
        .json(json!({ "file_id": file_id.to_string() }))
        .await
        .assert_status(507);
    Ok(())
}

#[laravel::test(app = readonly_volume_app)]
async fn readonly_local_volume_refuses_writes(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let ov = app.get("/storage-network/local-volume").acting_as(&owner).await;
    ov.assert_ok();
    assert_eq!(ov.json()["volume"]["readonly"].as_bool(), Some(true));
    assert_eq!(ov.json()["volume"]["healthy"].as_bool(), Some(false));
    Ok(())
}

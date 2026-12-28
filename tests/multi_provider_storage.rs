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
use std::{
    collections::HashMap,
    num::NonZeroU32,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tus_app::isolated_tus_app;

#[derive(Default)]
struct MockS3State {
    objects: HashMap<String, Vec<u8>>,
    probe_ok: bool,
}

async fn spawn_mock_s3() -> (std::net::SocketAddr, Arc<Mutex<MockS3State>>) {
    let state = Arc::new(Mutex::new(MockS3State {
        objects: HashMap::new(),
        probe_ok: true,
    }));
    let state_clone = state.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let st = state_clone.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 65536];
                let header_end;
                loop {
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos + 4;
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
                let mut lines = head.lines();
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let target = parts.next().unwrap_or("/");
                let (path, _) = target.split_once('?').unwrap_or((target, ""));

                let mut content_len = 0usize;
                let mut has_sigv4 = false;
                let mut has_amz_date = false;
                let mut range_hdr: Option<(usize, usize)> = None;
                for line in lines {
                    let lower = line.to_ascii_lowercase();
                    if let Some(val) = lower.strip_prefix("content-length:") {
                        content_len = val.trim().parse::<usize>().unwrap_or(0);
                    }
                    if lower.starts_with("authorization:") && line.contains("AWS4-HMAC-SHA256") {
                        has_sigv4 = true;
                    }
                    if lower.starts_with("x-amz-date:") {
                        has_amz_date = true;
                    }
                    if let Some(val) = lower.strip_prefix("range:")
                        && let Some((a, b)) = val.trim().strip_prefix("bytes=").and_then(|s| s.split_once('-'))
                        && let (Ok(start), Ok(end)) = (a.parse::<usize>(), b.parse::<usize>())
                    {
                        range_hdr = Some((start, end));
                    }
                }
                while raw.len() < header_end + content_len {
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                let body = if raw.len() >= header_end + content_len {
                    raw[header_end..header_end + content_len].to_vec()
                } else {
                    raw[header_end..].to_vec()
                };

                let (status, resp_headers, resp_body): (&str, String, Vec<u8>) = if !has_sigv4 || !has_amz_date {
                    ("403 Forbidden", "Content-Length: 0\r\n".to_owned(), Vec::new())
                } else {
                    let key = path.trim_start_matches('/').to_owned();
                    let mut guard = st.lock().unwrap();
                    match method {
                        "HEAD" => {
                            if path.matches('/').count() <= 1 {
                                if guard.probe_ok {
                                    ("200 OK", "Content-Length: 0\r\n".to_owned(), Vec::new())
                                } else {
                                    (
                                        "503 Service Unavailable",
                                        "Content-Length: 0\r\n".to_owned(),
                                        Vec::new(),
                                    )
                                }
                            } else if let Some(obj) = guard.objects.get(&key) {
                                ("200 OK", format!("Content-Length: {}\r\n", obj.len()), Vec::new())
                            } else {
                                ("404 Not Found", "Content-Length: 0\r\n".to_owned(), Vec::new())
                            }
                        }
                        "PUT" => {
                            guard.objects.insert(key, body);
                            ("200 OK", "Content-Length: 0\r\n".to_owned(), Vec::new())
                        }
                        "GET" => {
                            if let Some(obj) = guard.objects.get(&key).cloned() {
                                if let Some((start, end)) = range_hdr {
                                    if start <= end && end < obj.len() {
                                        let slice = obj[start..=end].to_vec();
                                        (
                                            "206 Partial Content",
                                            format!(
                                                "Content-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\n",
                                                slice.len(),
                                                obj.len()
                                            ),
                                            slice,
                                        )
                                    } else {
                                        (
                                            "416 Range Not Satisfiable",
                                            "Content-Length: 0\r\n".to_owned(),
                                            Vec::new(),
                                        )
                                    }
                                } else {
                                    ("200 OK", format!("Content-Length: {}\r\n", obj.len()), obj)
                                }
                            } else {
                                ("404 Not Found", "Content-Length: 0\r\n".to_owned(), Vec::new())
                            }
                        }
                        "DELETE" => {
                            guard.objects.remove(&key);
                            ("204 No Content", "Content-Length: 0\r\n".to_owned(), Vec::new())
                        }
                        _ => ("405 Method Not Allowed", "Content-Length: 0\r\n".to_owned(), Vec::new()),
                    }
                };
                let hdr = format!("HTTP/1.1 {status}\r\n{resp_headers}Connection: close\r\n\r\n");
                let _ = stream.write_all(hdr.as_bytes()).await;
                if !resp_body.is_empty() {
                    let _ = stream.write_all(&resp_body).await;
                }
            });
        }
    });

    (addr, state)
}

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
        if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "multi-test", width)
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

#[laravel::test(app = isolated_tus_app)]
async fn multi_provider_registration_selection_quotas_and_health_work(app: Application) -> laravel::Result<()> {
    for endpoint in [
        "/storage-network/providers",
        "/storage-network/providers/selection",
        "/storage-network/providers/quotas",
        "/storage-network/providers/health",
        "/storage-network/providers/reconciliation",
        "/storage-network/providers/backup-manifest",
    ] {
        app.get(endpoint).await.assert_status(401);
    }

    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    // 1) Provider registration across Telegram, S3, and Mesh.
    let tg_session = registry::create(owner_id, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', label='Primary TG', is_default=true,
             telegram_account_id=880001, verified_home_dc=2, encrypted_snapshot='sim-tg',
             quota_bytes=1048576
         WHERE id={tg_session}"
    )
    .update()
    .await?;

    let (s3_addr, s3_state) = spawn_mock_s3().await;
    let s3_resp = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Primary Archive Bucket",
            "endpoint_url": format!("http://{s3_addr}"),
            "region": "us-east-1",
            "bucket": "roxi-multi",
            "key_prefix": "archive",
            "access_key_id": "AKIA_MULTI_01",
            "secret_access_key": "super-secret-multi-key",
            "path_style": true,
            "quota_bytes": 200,
        }))
        .await;
    s3_resp.assert_created();
    let s3_id: i64 = s3_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(s3_resp.json()["data"]["quota_bytes"].as_str(), Some("200"));
    assert!(!s3_resp.text().contains("super-secret-multi-key"));

    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "Office NAS", "platform": "linux" }))
        .await;
    pairing.assert_created();
    let pairing_code = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({
            "pairing_code": pairing_code,
            "device_name": "Office NAS",
            "agent_version": "0.2.0",
        }))
        .await;
    paired.assert_created();
    let mesh_device_id: i64 = paired.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    let mesh_token = paired.json()["auth_token"].as_str().unwrap().to_owned();

    let ro_root_resp = app
        .post(format!("/storage-network/devices/{mesh_device_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "ReadOnlyVault",
            "root_kind": "nas",
            "relative_label_path": "vault/ro",
            "allow_read": true,
            "allow_write": false,
        }))
        .await;
    ro_root_resp.assert_created();
    let ro_root_id: i64 = ro_root_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    let rw_root_resp = app
        .post(format!("/storage-network/devices/{mesh_device_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "WritableVault",
            "root_kind": "nas",
            "relative_label_path": "vault/rw",
            "allow_read": true,
            "allow_write": true,
        }))
        .await;
    rw_root_resp.assert_created();
    let rw_root_id: i64 = rw_root_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {mesh_token}"))
        .json(json!({
            "connection_type": "lan",
            "agent_version": "0.2.0",
            "roots": [
                { "root_id": ro_root_id, "total_bytes": 10000_i64, "free_bytes": 6000_i64, "available": true },
                { "root_id": rw_root_id, "total_bytes": 20000_i64, "free_bytes": 15000_i64, "available": true },
            ]
        }))
        .await
        .assert_ok();

    let overview = app.get("/storage-network/providers").acting_as(&owner).await;
    overview.assert_ok();
    let ov_json = overview.json();
    assert!(!overview.text().contains("super-secret-multi-key"));
    assert_eq!(ov_json["selection"]["default_provider"].as_str(), Some("telegram"));
    assert_eq!(
        ov_json["capabilities"]["telegram_connections"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(ov_json["capabilities"]["s3_connections"].as_array().unwrap().len(), 1);
    assert_eq!(ov_json["capabilities"]["mesh_devices"].as_array().unwrap().len(), 1);

    // 2) Storage selection validation, cross-owner isolation & persistence.
    app.put("/storage-network/providers/selection")
        .acting_as(&owner)
        .json(json!({ "default_provider": "invalid" }))
        .await
        .assert_status(422);

    // Stranger cannot bind owner's S3, Telegram, or Mesh targets.
    app.put("/storage-network/providers/selection")
        .acting_as(&stranger)
        .json(json!({ "default_provider": "s3", "s3_connection_id": s3_id }))
        .await
        .assert_not_found();
    app.put("/storage-network/providers/selection")
        .acting_as(&stranger)
        .json(json!({ "default_provider": "mesh", "mesh_device_id": mesh_device_id, "mesh_root_id": rw_root_id }))
        .await
        .assert_not_found();

    // Read-only Mesh root cannot become write default -> 409.
    app.put("/storage-network/providers/selection")
        .acting_as(&owner)
        .json(json!({
            "default_provider": "mesh",
            "mesh_device_id": mesh_device_id,
            "mesh_root_id": ro_root_id,
        }))
        .await
        .assert_status(409);

    // Writable Mesh root and S3 selection succeed.
    let sel_mesh = app
        .put("/storage-network/providers/selection")
        .acting_as(&owner)
        .json(json!({
            "default_provider": "mesh",
            "mesh_device_id": mesh_device_id,
            "mesh_root_id": rw_root_id,
        }))
        .await;
    sel_mesh.assert_ok();
    assert_eq!(sel_mesh.json()["default_provider"].as_str(), Some("mesh"));
    assert_eq!(
        sel_mesh.json()["default_mesh_root_id"].as_str(),
        Some(rw_root_id.to_string().as_str())
    );

    let sel_s3 = app
        .put("/storage-network/providers/selection")
        .acting_as(&owner)
        .json(json!({ "default_provider": "s3", "s3_connection_id": s3_id }))
        .await;
    sel_s3.assert_ok();
    assert_eq!(sel_s3.json()["default_provider"].as_str(), Some("s3"));
    assert_eq!(
        sel_s3.json()["default_s3_connection_id"].as_str(),
        Some(s3_id.to_string().as_str())
    );

    // 3) Multi-provider quotas + S3 quota enforcement (507) + policy update.
    let payload = vec![b'R'; 320]; // 320 bytes > initial 200-byte S3 quota!
    let file_id = stage_verified_telegram_file(&app, &owner, tg_session, "ZGF0YS5iaW4=", &payload).await?;

    app.post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_id,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
            "destination_object_key": "quota-check.bin",
        }))
        .await
        .assert_status(507);

    // Raise S3 connection quota via PATCH /storage-network/s3/{id}; cross-owner gets 404.
    app.patch(format!("/storage-network/s3/{s3_id}"))
        .acting_as(&stranger)
        .json(json!({ "quota_bytes": 1000 }))
        .await
        .assert_not_found();

    let raised = app
        .patch(format!("/storage-network/s3/{s3_id}"))
        .acting_as(&owner)
        .json(json!({ "quota_bytes": 1000 }))
        .await;
    raised.assert_ok();
    assert_eq!(raised.json()["data"]["quota_bytes"].as_str(), Some("1000"));

    app.post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_id,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
            "destination_object_key": "quota-check.bin",
        }))
        .await
        .assert_created();

    let quotas = app.get("/storage-network/providers/quotas").acting_as(&owner).await;
    quotas.assert_ok();
    let q_json = quotas.json();
    assert_eq!(q_json["telegram_connections"][0]["used_bytes"].as_str(), Some("320"));
    assert_eq!(q_json["s3_connections"][0]["used_bytes"].as_str(), Some("320"));
    assert_eq!(q_json["s3_connections"][0]["remaining_bytes"].as_str(), Some("680"));
    assert_eq!(q_json["total_s3_bytes"].as_str(), Some("320"));
    // Mesh roots: (10000-6000) + (20000-15000) = 9000 used bytes.
    assert_eq!(q_json["total_mesh_used_bytes"].as_str(), Some("9000"));

    // 4) Provider health reporting across states.
    // Initially S3 is unprobed, Telegram is closed (healthy), Mesh is online (healthy).
    let h1 = app.get("/storage-network/providers/health").acting_as(&owner).await;
    h1.assert_ok();
    assert_eq!(h1.json()["overall_status"].as_str(), Some("healthy"));

    // Probe S3 OK -> healthy.
    app.post(format!("/storage-network/s3/{s3_id}/probe"))
        .acting_as(&owner)
        .await
        .assert_ok();
    // Simulate failed probe -> S3 becomes degraded -> overall becomes degraded.
    {
        s3_state.lock().unwrap().probe_ok = false;
    }
    app.post(format!("/storage-network/s3/{s3_id}/probe"))
        .acting_as(&owner)
        .await
        .assert_ok();
    let h2 = app.get("/storage-network/providers/health").acting_as(&owner).await;
    h2.assert_ok();
    assert_eq!(h2.json()["overall_status"].as_str(), Some("degraded"));
    let s3_summary = h2.json()["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["provider_kind"] == "s3")
        .unwrap()
        .clone();
    assert_eq!(s3_summary["status"].as_str(), Some("degraded"));

    // Disable S3 connection -> selecting it fails closed with 409 and health marks target disabled.
    app.patch(format!("/storage-network/s3/{s3_id}"))
        .acting_as(&owner)
        .json(json!({ "enabled": false }))
        .await
        .assert_ok();
    app.put("/storage-network/providers/selection")
        .acting_as(&owner)
        .json(json!({ "default_provider": "s3", "s3_connection_id": s3_id }))
        .await
        .assert_status(409);

    // Open Telegram circuit breaker + stale Mesh heartbeat -> health degrades/unavailables accurately.
    db::query!(
        "UPDATE telegram_sessions
         SET circuit_state='open', cooldown_until=clock_timestamp() + interval '60 seconds', cooldown_reason='flood_wait'
         WHERE id={tg_session}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE mesh_devices
         SET last_seen_at=clock_timestamp() - interval '10 minutes'
         WHERE id={mesh_device_id}"
    )
    .update()
    .await?;

    let h3 = app.get("/storage-network/providers/health").acting_as(&owner).await;
    h3.assert_ok();
    let providers = h3.json()["providers"].as_array().unwrap().clone();
    let tg_health = providers.iter().find(|p| p["provider_kind"] == "telegram").unwrap();
    let mesh_health = providers.iter().find(|p| p["provider_kind"] == "mesh").unwrap();
    assert_eq!(tg_health["status"].as_str(), Some("degraded"));
    assert_eq!(mesh_health["status"].as_str(), Some("unavailable"));

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn multi_provider_verification_reconciliation_backup_manifest_and_recovery_work(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let tg_session = registry::create(owner_id, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', label='Recovery Target TG', is_default=true,
             telegram_account_id=880002, verified_home_dc=2, encrypted_snapshot='sim-rec'
         WHERE id={tg_session}"
    )
    .update()
    .await?;

    let (s3_addr, s3_state) = spawn_mock_s3().await;
    let s3_resp = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Backup Bucket",
            "endpoint_url": format!("http://{s3_addr}"),
            "region": "us-east-1",
            "bucket": "roxi-backup",
            "key_prefix": "vault",
            "access_key_id": "AKIA_BACKUP_01",
            "secret_access_key": "backup-secret-do-not-leak",
            "path_style": true,
        }))
        .await;
    s3_resp.assert_created();
    let s3_id: i64 = s3_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    // Stage and verify Telegram file, then copy it to S3.
    let payload = b"multi-provider-verified-backup-payload-0123456789abcdef".to_vec();
    let expected_sha_hex = {
        let digest = Sha256::digest(&payload);
        let mut s = String::new();
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
        }
        s
    };
    let file_id = stage_verified_telegram_file(&app, &owner, tg_session, "YnVja2V0LnR4dA==", &payload).await?;

    app.post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_id,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
            "destination_object_key": "critical/bucket.txt",
        }))
        .await
        .assert_created();

    let listed = app.get("/storage-network/cross-transfers").acting_as(&owner).await;
    listed.assert_ok();
    let replica_id: i64 = listed.json()["replicas"][0]["id"].as_str().unwrap().parse().unwrap();

    // 1) Cross-user access fails closed.
    app.post(format!("/storage-network/providers/replicas/{replica_id}/verify"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.post(format!("/storage-network/providers/replicas/{replica_id}/recover"))
        .acting_as(&stranger)
        .json(json!({ "request_id": "dddddddd-dddd-4ddd-8ddd-dddddddddddd" }))
        .await
        .assert_not_found();

    // 2) Live S3 replica verification detects intact vs corrupted remote bytes without mutating catalog state.
    let ok_verify = app
        .post(format!("/storage-network/providers/replicas/{replica_id}/verify"))
        .acting_as(&owner)
        .await;
    ok_verify.assert_ok();
    assert_eq!(ok_verify.json()["verified"].as_bool(), Some(true));
    assert_eq!(
        ok_verify.json()["actual_sha256"].as_str(),
        Some(expected_sha_hex.as_str())
    );

    let full_key = "roxi-backup/vault/critical/bucket.txt".to_owned();
    let saved_obj = {
        let mut guard = s3_state.lock().unwrap();
        let orig = guard.objects.get(&full_key).unwrap().clone();
        let mut tampered = orig.clone();
        tampered[0] ^= 0xff;
        guard.objects.insert(full_key.clone(), tampered);
        orig
    };

    let bad_verify = app
        .post(format!("/storage-network/providers/replicas/{replica_id}/verify"))
        .acting_as(&owner)
        .await;
    bad_verify.assert_ok();
    assert_eq!(bad_verify.json()["verified"].as_bool(), Some(false));
    assert!(
        bad_verify.json()["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str() == Some("sha256_mismatch"))
    );

    // Recovery refuses corrupted S3 replica bytes (fail closed 409).
    app.post(format!("/storage-network/providers/replicas/{replica_id}/recover"))
        .acting_as(&owner)
        .json(json!({
            "request_id": "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
            "destination_name": "restored-bad.txt",
        }))
        .await
        .assert_status(409);

    // Restore valid bytes on S3 and verify clean recovery & backup manifest.
    {
        s3_state.lock().unwrap().objects.insert(full_key, saved_obj);
    }

    // 3) Read-only multi-provider reconciliation sees healthy state before faults, and reports findings safely.
    let rec_clean = app
        .get("/storage-network/providers/reconciliation")
        .acting_as(&owner)
        .await;
    rec_clean.assert_ok();
    assert_eq!(rec_clean.json()["healthy"].as_bool(), Some(true));

    // Backup manifest contains file + verified replica without leaking any secret keys.
    let manifest_resp = app
        .get("/storage-network/providers/backup-manifest")
        .acting_as(&owner)
        .await;
    manifest_resp.assert_ok();
    assert!(!manifest_resp.text().contains("backup-secret-do-not-leak"));
    let manifest = manifest_resp.json();
    assert_eq!(manifest["schema_version"].as_str(), Some("roxifile.backup-manifest.v1"));
    assert_eq!(manifest["file_count"].as_u64(), Some(1));
    assert_eq!(manifest["replica_count"].as_u64(), Some(1));
    assert_eq!(manifest["manifest_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(
        manifest["files"][0]["s3_replicas"][0]["object_key"].as_str(),
        Some("critical/bucket.txt")
    );

    // 4) Verified S3 replica recovery stages real durable Telegram upload + idempotent replay before completing.
    let recover_req = json!({
        "request_id": "ffffffff-ffff-4fff-8fff-ffffffffffff",
        "destination_name": "recovered-from-s3.txt",
    });
    let recovered = app
        .post(format!("/storage-network/providers/replicas/{replica_id}/recover"))
        .acting_as(&owner)
        .json(recover_req.clone())
        .await;
    recovered.assert_status(202);
    assert_eq!(recovered.json()["verified"].as_bool(), Some(false));
    assert_eq!(recovered.json()["status"].as_str(), Some("in_progress"));
    let recover_transfer_id: i64 = recovered.json()["id"].as_str().unwrap().parse()?;

    // Idempotent replay with the same request_id returns identical transfer & child upload without duplicating work.
    let replayed = app
        .post(format!("/storage-network/providers/replicas/{replica_id}/recover"))
        .acting_as(&owner)
        .json(recover_req)
        .await;
    replayed.assert_status(202);
    assert_eq!(replayed.json()["id"].as_str(), recovered.json()["id"].as_str());

    let child_upload_id = db::query!(
        "SELECT telegram_upload_id FROM storage_provider_transfers WHERE id = {recover_transfer_id} AND user_id = {owner_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let child_binding = provider::read(owner_id, durable::UploadId::from_db(child_upload_id)?)
        .await?
        .unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let child_sim = Simulator::start(child_binding, Duration::from_millis(5), Fault::None).await?;
    let mut child_ready = false;
    for _ in 0..64 {
        if pipeline::tick(
            &spool,
            &child_sim,
            child_binding.user_id,
            child_binding.transfer,
            "replica-recover-test",
            NonZeroU32::new(2).unwrap(),
        )
        .await?
        .outcome
            == TickOutcome::ReadyToPublish
        {
            child_ready = true;
            break;
        }
    }
    assert!(child_ready, "replica recovery upload reached ReadyToPublish");
    publication::publish_and_verify(&spool, &child_sim, child_binding).await?;

    let completed = db::query!(
        "SELECT status, verified, destination_file_id FROM storage_provider_transfers WHERE id = {recover_transfer_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(completed.try_get::<String>("status")?, "completed");
    assert!(completed.try_get::<bool>("verified")?);
    let restored_file_id: i64 = completed.try_get("destination_file_id")?;
    assert_ne!(restored_file_id, file_id);
    assert!(
        s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-backup/vault/critical/bucket.txt"),
        "copy recovery must preserve S3 replica"
    );

    // Trashing the replica-linked restored file + recording a failed transfer triggers read-only reconciliation findings.
    db::query!(
        "UPDATE files SET deleted_at=clock_timestamp(), updated_at=clock_timestamp() WHERE id={restored_file_id}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO storage_provider_transfers
         (user_id, request_id, operation, source_kind, source_ref, destination_kind, destination_ref, status, error_message)
         VALUES ({owner_id}, '12345678-1234-4123-8123-1234567890ab', 'copy', 'telegram', 'file:0', 's3', 's3:0', 'failed', 'synthetic probe failure')"
    )
    .insert()
    .await?;
    let rec_dirty = app
        .get("/storage-network/providers/reconciliation")
        .acting_as(&owner)
        .await;
    rec_dirty.assert_ok();
    assert_eq!(rec_dirty.json()["healthy"].as_bool(), Some(false));
    assert!(
        rec_dirty.json()["s3_replica_findings"][0]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str() == Some("replica_file_trashed"))
    );
    assert!(
        rec_dirty.json()["transfer_findings"][0]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str() == Some("transfer_failed"))
    );

    Ok(())
}

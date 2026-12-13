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
    corrupt_next_get: bool,
    put_count: usize,
}

async fn spawn_mock_s3() -> (std::net::SocketAddr, Arc<Mutex<MockS3State>>) {
    let state = Arc::new(Mutex::new(MockS3State::default()));
    let state_clone = state.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let st = state_clone.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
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
                let path = target.split('?').next().unwrap_or("/");
                let mut content_len = 0usize;
                let mut has_sigv4 = false;
                let mut has_amz_date = false;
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
                    ("403 Forbidden", String::new(), Vec::new())
                } else {
                    let key = path.trim_start_matches('/').to_owned();
                    let mut guard = st.lock().unwrap();
                    match method {
                        "HEAD" => {
                            if path.matches('/').count() <= 1 {
                                ("200 OK", String::new(), Vec::new())
                            } else if let Some(obj) = guard.objects.get(&key) {
                                ("200 OK", format!("Content-Length: {}\r\n", obj.len()), Vec::new())
                            } else {
                                ("404 Not Found", "Content-Length: 0\r\n".to_owned(), Vec::new())
                            }
                        }
                        "PUT" => {
                            guard.put_count += 1;
                            guard.objects.insert(key, body);
                            ("200 OK", "Content-Length: 0\r\n".to_owned(), Vec::new())
                        }
                        "GET" => {
                            if let Some(obj) = guard.objects.get(&key).cloned() {
                                let mut out = obj;
                                if guard.corrupt_next_get {
                                    guard.corrupt_next_get = false;
                                    if let Some(first) = out.first_mut() {
                                        *first ^= 0xff;
                                    } else {
                                        out.push(0x42);
                                    }
                                }
                                ("200 OK", format!("Content-Length: {}\r\n", out.len()), out)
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
                let mut hdr = format!("HTTP/1.1 {status}\r\n{resp_headers}Connection: close\r\n\r\n");
                if !resp_headers.contains("Content-Length:") && resp_body.is_empty() && status == "200 OK" {
                    hdr = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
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
        if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "cross-test", width)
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
async fn cross_provider_capabilities_telegram_s3_mesh_and_migrations_work(app: Application) -> laravel::Result<()> {
    app.get("/storage-network/capabilities").await.assert_status(401);
    app.get("/storage-network/cross-transfers").await.assert_status(401);

    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let session_a = registry::create(owner_id, ConnectionKind::Personal).await?;
    let session_b = registry::create(owner_id, ConnectionKind::Bot).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=700001, verified_home_dc=2, encrypted_snapshot='sim-a'
         WHERE id={session_a}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=700002, verified_home_dc=4, encrypted_snapshot='sim-b'
         WHERE id={session_b}"
    )
    .update()
    .await?;

    let (s3_addr, s3_state) = spawn_mock_s3().await;
    let s3_resp = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Bridge Bucket",
            "endpoint_url": format!("http://{s3_addr}"),
            "region": "us-east-1",
            "bucket": "roxi-bridge",
            "key_prefix": "sync",
            "access_key_id": "AKIA_BRIDGE_01",
            "secret_access_key": "bridge-secret-key",
            "path_style": true,
        }))
        .await;
    s3_resp.assert_created();
    let s3_id: i64 = s3_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    // Capabilities overview includes telegram, s3, mesh.
    let caps = app.get("/storage-network/capabilities").acting_as(&owner).await;
    caps.assert_ok();
    let caps_json = caps.json();
    let cap_kinds: Vec<&str> = caps_json["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["provider_kind"].as_str())
        .collect();
    assert_eq!(cap_kinds, vec!["telegram", "s3", "mesh"]);
    assert_eq!(caps.json()["telegram_connections"].as_array().unwrap().len(), 2);
    assert_eq!(caps.json()["s3_connections"].as_array().unwrap().len(), 1);

    // Stage two verified Telegram files with retained spool bytes.
    let payload_a = b"telegram-to-s3-verified-payload-alpha-0123456789".to_vec();
    let payload_b = b"telegram-to-s3-move-payload-beta-9876543210".to_vec();
    // "alpha.txt" -> YWxwaGEudHh0, "beta.txt" -> YmV0YS50eHQ=
    let file_a = stage_verified_telegram_file(&app, &owner, session_a, "YWxwaGEudHh0", &payload_a).await?;
    let file_b = stage_verified_telegram_file(&app, &owner, session_a, "YmV0YS50eHQ=", &payload_b).await?;

    // 1) Corrupted S3 readback fails closed: source stays intact, S3 object is deleted, transfer recorded as failed.
    {
        s3_state.lock().unwrap().corrupt_next_get = true;
    }
    let failed_copy = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "11111111-1111-4111-8111-111111111111",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_a,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
            "destination_object_key": "corrupted.txt",
        }))
        .await;
    failed_copy.assert_status(409);
    assert!(
        !s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-bridge/sync/corrupted.txt")
    );
    let file_a_deleted: Option<bool> = db::query!("SELECT deleted_at IS NOT NULL FROM files WHERE id = {file_a}")
        .scalar()
        .await?;
    assert_eq!(file_a_deleted, Some(false));

    // 2) Clean Telegram -> S3 verified copy + idempotent replay on duplicate request_id.
    let copy_req = json!({
        "request_id": "22222222-2222-4222-8222-222222222222",
        "operation": "copy",
        "source_kind": "telegram",
        "source_file_id": file_a,
        "destination_kind": "s3",
        "destination_connection_id": s3_id,
        "destination_object_key": "verified-alpha.txt",
    });
    let copy_ok = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(copy_req.clone())
        .await;
    copy_ok.assert_created();
    assert_eq!(copy_ok.json()["verified"].as_bool(), Some(true));
    assert_eq!(copy_ok.json()["status"].as_str(), Some("completed"));
    assert_eq!(
        copy_ok.json()["source_sha256"].as_str(),
        copy_ok.json()["destination_sha256"].as_str()
    );
    assert_eq!(
        s3_state
            .lock()
            .unwrap()
            .objects
            .get("roxi-bridge/sync/verified-alpha.txt")
            .map(Vec::as_slice),
        Some(payload_a.as_slice())
    );
    let puts_before_replay = s3_state.lock().unwrap().put_count;
    let replay = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(copy_req)
        .await;
    replay.assert_created();
    assert_eq!(replay.json()["id"], copy_ok.json()["id"]);
    assert_eq!(s3_state.lock().unwrap().put_count, puts_before_replay);

    // 3) Verified Telegram -> S3 move soft-trashes source file only after readback verification.
    let move_ok = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "33333333-3333-4333-8333-333333333333",
            "operation": "move",
            "source_kind": "telegram",
            "source_file_id": file_b,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
            "destination_object_key": "moved-beta.txt",
        }))
        .await;
    move_ok.assert_created();
    assert_eq!(move_ok.json()["verified"].as_bool(), Some(true));
    let file_b_deleted: Option<bool> = db::query!("SELECT deleted_at IS NOT NULL FROM files WHERE id = {file_b}")
        .scalar()
        .await?;
    assert_eq!(file_b_deleted, Some(true));

    // Stranger cannot reference owner's file or S3 connection -> 404.
    app.post("/storage-network/cross-transfers")
        .acting_as(&stranger)
        .json(json!({
            "request_id": "44444444-4444-4444-8444-444444444444",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_a,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
        }))
        .await
        .assert_not_found();

    // 4) S3 -> Telegram move imports object into verified catalog (/files/verified) and deletes source S3 key.
    let s3_import = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "55555555-5555-4555-8555-555555555555",
            "operation": "move",
            "source_kind": "s3",
            "source_connection_id": s3_id,
            "source_object_key": "moved-beta.txt",
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
            "destination_name": "reimported-beta.txt",
        }))
        .await;
    s3_import.assert_created();
    assert_eq!(s3_import.json()["verified"].as_bool(), Some(true));
    let imported_file_id = s3_import.json()["destination_file_id"].as_str().unwrap().to_owned();
    assert!(
        !s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-bridge/sync/moved-beta.txt")
    );

    let verified_listing = app.get("/files/verified").acting_as(&owner).await;
    verified_listing.assert_ok();
    assert!(
        verified_listing.json()["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"].as_str() == Some(imported_file_id.as_str())
                && row["name"].as_str() == Some("reimported-beta.txt"))
    );

    // 5) Telegram Account A -> Account B migration rejects same-account target (422), stages distinct account (202), and supports cancel.
    app.post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "66666666-6666-4666-8666-666666666666",
            "operation": "migrate",
            "source_kind": "telegram",
            "source_file_id": file_a,
            "destination_kind": "telegram",
            "destination_connection_id": session_a,
        }))
        .await
        .assert_status(422);

    let staged_migrate = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "77777777-7777-4777-8777-777777777777",
            "operation": "migrate",
            "source_kind": "telegram",
            "source_file_id": file_a,
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
        }))
        .await;
    staged_migrate.assert_status(202);
    let migrate_id = staged_migrate.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(staged_migrate.json()["status"].as_str(), Some("pending"));

    // 6) Telegram <-> Mesh staging with paired mesh device & shared root + cancel lifecycle.
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "NAS Node", "platform": "linux" }))
        .await;
    pairing.assert_created();
    let pairing_code = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({
            "pairing_code": pairing_code,
            "device_name": "NAS Node",
            "agent_version": "0.1.0",
            "iroh_node_id": "iroh_node_cross_test",
        }))
        .await;
    paired.assert_created();
    let device_id: i64 = paired.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    let root_resp = app
        .post(format!("/storage-network/devices/{device_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "NAS Export",
            "root_kind": "directory",
            "relative_label_path": "exports",
            "allow_read": true,
            "allow_write": true,
            "allow_delete": false,
        }))
        .await;
    root_resp.assert_created();
    let root_id: i64 = root_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    let tg_to_mesh = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "88888888-8888-4888-8888-888888888888",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_a,
            "destination_kind": "mesh",
            "destination_device_id": device_id,
            "destination_root_id": root_id,
            "destination_object_key": "exports/alpha.txt",
        }))
        .await;
    tg_to_mesh.assert_status(202);

    let mesh_to_tg = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "99999999-9999-4999-8999-999999999999",
            "operation": "copy",
            "source_kind": "mesh",
            "source_device_id": device_id,
            "source_root_id": root_id,
            "source_object_key": "exports/incoming.bin",
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
        }))
        .await;
    mesh_to_tg.assert_status(202);

    // Cancel staged migration -> ok, cancelling already completed copy -> 409.
    let cancelled = app
        .post(format!("/storage-network/cross-transfers/{migrate_id}/cancel"))
        .acting_as(&owner)
        .await;
    cancelled.assert_ok();
    assert_eq!(cancelled.json()["status"].as_str(), Some("cancelled"));

    let completed_id = copy_ok.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/storage-network/cross-transfers/{completed_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    let ledger = app.get("/storage-network/cross-transfers").acting_as(&owner).await;
    ledger.assert_ok();
    assert!(ledger.json()["data"].as_array().unwrap().len() >= 6);
    assert!(!ledger.json()["replicas"].as_array().unwrap().is_empty());

    Ok(())
}

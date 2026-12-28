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

type MultipartEntry = (String, Vec<(u32, Vec<u8>)>);

#[derive(Default)]
struct MockS3State {
    objects: HashMap<String, Vec<u8>>,
    multipart_uploads: HashMap<String, MultipartEntry>,
    next_upload_seq: usize,
    corrupt_next_get: bool,
    put_count: usize,
    multipart_parts_uploaded: usize,
    range_get_count: usize,
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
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
                let (path, query) = target.split_once('?').unwrap_or((target, ""));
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
                        "POST" => {
                            if query_param(query, "uploads").is_some() {
                                guard.next_upload_seq += 1;
                                let upload_id = format!("up-{}", guard.next_upload_seq);
                                guard.multipart_uploads.insert(upload_id.clone(), (key, Vec::new()));
                                let xml = format!(
                                    "<InitiateMultipartUploadResult><UploadId>{upload_id}</UploadId></InitiateMultipartUploadResult>"
                                );
                                let bytes = xml.into_bytes();
                                ("200 OK", format!("Content-Length: {}\r\n", bytes.len()), bytes)
                            } else if let Some(upload_id) = query_param(query, "uploadId") {
                                if let Some((obj_key, mut parts_list)) = guard.multipart_uploads.remove(upload_id) {
                                    parts_list.sort_by_key(|(num, _)| *num);
                                    let mut assembled = Vec::new();
                                    for (_, part_bytes) in parts_list {
                                        assembled.extend_from_slice(&part_bytes);
                                    }
                                    guard.objects.insert(obj_key, assembled);
                                    ("200 OK", "Content-Length: 0\r\n".to_owned(), Vec::new())
                                } else {
                                    ("404 Not Found", "Content-Length: 0\r\n".to_owned(), Vec::new())
                                }
                            } else {
                                ("400 Bad Request", "Content-Length: 0\r\n".to_owned(), Vec::new())
                            }
                        }
                        "PUT" => {
                            if let (Some(part_str), Some(upload_id)) =
                                (query_param(query, "partNumber"), query_param(query, "uploadId"))
                                && let Ok(part_num) = part_str.parse::<u32>()
                            {
                                if let Some((_, parts_list)) = guard.multipart_uploads.get_mut(upload_id) {
                                    parts_list.push((part_num, body));
                                    guard.multipart_parts_uploaded += 1;
                                    (
                                        "200 OK",
                                        format!("ETag: \"etag-{part_num}\"\r\nContent-Length: 0\r\n"),
                                        Vec::new(),
                                    )
                                } else {
                                    ("404 Not Found", "Content-Length: 0\r\n".to_owned(), Vec::new())
                                }
                            } else {
                                guard.put_count += 1;
                                guard.objects.insert(key, body);
                                ("200 OK", "Content-Length: 0\r\n".to_owned(), Vec::new())
                            }
                        }
                        "GET" => {
                            if let Some(obj) = guard.objects.get(&key).cloned() {
                                let mut full = obj;
                                if guard.corrupt_next_get {
                                    guard.corrupt_next_get = false;
                                    if let Some(first) = full.first_mut() {
                                        *first ^= 0xff;
                                    } else {
                                        full.push(0x42);
                                    }
                                }
                                if let Some((start, end)) = range_hdr {
                                    guard.range_get_count += 1;
                                    if start <= end && end < full.len() {
                                        let slice = full[start..=end].to_vec();
                                        (
                                            "206 Partial Content",
                                            format!(
                                                "Content-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\n",
                                                slice.len(),
                                                full.len()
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
                                    ("200 OK", format!("Content-Length: {}\r\n", full.len()), full)
                                }
                            } else {
                                ("404 Not Found", "Content-Length: 0\r\n".to_owned(), Vec::new())
                            }
                        }
                        "DELETE" => {
                            if let Some(upload_id) = query_param(query, "uploadId") {
                                guard.multipart_uploads.remove(upload_id);
                            } else {
                                guard.objects.remove(&key);
                            }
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
    let session_b = registry::create(owner_id, ConnectionKind::Personal).await?;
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
    assert_eq!(cap_kinds, vec!["telegram", "s3", "mesh", "local"]);
    let ext_kinds: Vec<&str> = caps_json["extension_points"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    assert_eq!(
        ext_kinds,
        vec!["web_dav", "sftp", "remote_device", "mesh", "additional_cloud"]
    );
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

    // 4) S3 -> Telegram move stages real durable Telegram upload, refuses premature deletion on cancel/before verify,
    //    transitions to 'verified' on Telegram SHA-256 readback, and deletes source S3 key only during settlement.
    let s3_cancel_move = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "55555555-5555-4555-8555-555555555556",
            "operation": "move",
            "source_kind": "s3",
            "source_connection_id": s3_id,
            "source_object_key": "verified-alpha.txt",
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
            "destination_name": "cancelled-alpha.txt",
        }))
        .await;
    s3_cancel_move.assert_status(202);
    let cancel_move_id = s3_cancel_move.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(s3_cancel_move.json()["status"].as_str(), Some("in_progress"));
    assert_eq!(s3_cancel_move.json()["verified"].as_bool(), Some(false));
    app.post(format!("/storage-network/cross-transfers/{cancel_move_id}/cancel"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app::domains::storage::cross_provider::process_pending_cross_transfers(app.config().section::<SpoolStorage>(), 20)
        .await?;
    assert!(
        s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-bridge/sync/verified-alpha.txt"),
        "cancelled S3 -> Telegram move must preserve source S3 object"
    );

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
    s3_import.assert_status(202);
    let s3_import_id: i64 = s3_import.json()["id"].as_str().unwrap().parse()?;
    assert_eq!(s3_import.json()["status"].as_str(), Some("in_progress"));
    assert_eq!(s3_import.json()["verified"].as_bool(), Some(false));
    assert!(s3_import.json()["destination_file_id"].is_null());
    assert!(
        s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-bridge/sync/moved-beta.txt"),
        "source S3 object must remain intact before Telegram verification"
    );

    let child_upload_id = db::query!(
        "SELECT telegram_upload_id FROM storage_provider_transfers WHERE id = {s3_import_id} AND user_id = {owner_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let child_dest = db::query!(
        "SELECT destination FROM telegram_upload_bindings WHERE transfer_id = {child_upload_id} AND user_id = {owner_id}"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(child_dest.as_deref(), Some("saved_messages"));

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
            "s3-import-test",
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
    assert!(child_ready, "S3 -> Telegram child upload reached ReadyToPublish");
    publication::publish_and_verify(&spool, &child_sim, child_binding).await?;

    let after_verify = db::query!(
        "SELECT status, verified, destination_file_id FROM storage_provider_transfers WHERE id = {s3_import_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(after_verify.try_get::<String>("status")?, "verified");
    assert!(after_verify.try_get::<bool>("verified")?);
    let imported_file_id = after_verify.try_get::<i64>("destination_file_id")?.to_string();
    let tg_msg_id = db::query!("SELECT telegram_message_id FROM upload_transfers WHERE id = {child_upload_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert!(
        tg_msg_id.is_some(),
        "Telegram message ID must be persisted after verification"
    );
    assert!(
        s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-bridge/sync/moved-beta.txt"),
        "source S3 object remains until move settlement runs"
    );

    let settled = app
        .post(format!("/storage-network/cross-transfers/{s3_import_id}/execute"))
        .acting_as(&owner)
        .await;
    settled.assert_ok();
    assert_eq!(settled.json()["status"].as_str(), Some("completed"));
    assert_eq!(settled.json()["verified"].as_bool(), Some(true));
    assert!(
        !s3_state
            .lock()
            .unwrap()
            .objects
            .contains_key("roxi-bridge/sync/moved-beta.txt"),
        "source S3 object is deleted only after verified Telegram settlement"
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

#[laravel::test(app = isolated_tus_app)]
async fn s3_multipart_streaming_over_5mib_and_cross_transfer_worker_execution_work(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let session_a = registry::create(owner_id, ConnectionKind::Personal).await?;
    let session_b = registry::create(owner_id, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=710001, verified_home_dc=2, encrypted_snapshot='sim-p1'
         WHERE id={session_a}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=710002, verified_home_dc=4, encrypted_snapshot='sim-p2'
         WHERE id={session_b}"
    )
    .update()
    .await?;

    let (s3_addr, s3_state) = spawn_mock_s3().await;
    let s3_resp = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Streaming Bucket",
            "endpoint_url": format!("http://{s3_addr}"),
            "region": "us-east-1",
            "bucket": "stream-bucket",
            "key_prefix": "mp",
            "access_key_id": "AKIA_STREAM_01",
            "secret_access_key": "stream-secret-key",
            "path_style": true,
        }))
        .await;
    s3_resp.assert_created();
    let s3_id: i64 = s3_resp.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    // Stage a 6 MiB + 19 B Telegram catalog file (exceeds 5 MiB S3 multipart part threshold).
    let large_len: usize = 6 * 1024 * 1024 + 19;
    let large_payload: Vec<u8> = (0_usize..large_len)
        .map(|i| ((i.wrapping_mul(29) ^ (i >> 7)) & 0xff) as u8)
        .collect();
    // "multipart.bin" -> bXVsdGlwYXJ0LmJpbg==
    let file_id = stage_verified_telegram_file(&app, &owner, session_a, "bXVsdGlwYXJ0LmJpbg==", &large_payload).await?;

    let mp_copy = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_id,
            "destination_kind": "s3",
            "destination_connection_id": s3_id,
            "destination_object_key": "multipart-6m.bin",
        }))
        .await;
    mp_copy.assert_created();
    assert_eq!(mp_copy.json()["verified"].as_bool(), Some(true));
    assert_eq!(mp_copy.json()["status"].as_str(), Some("completed"));
    assert_eq!(
        mp_copy.json()["bytes_transferred"].as_str(),
        Some(large_len.to_string().as_str())
    );
    assert_eq!(
        mp_copy.json()["source_sha256"].as_str(),
        mp_copy.json()["destination_sha256"].as_str()
    );
    {
        let st = s3_state.lock().unwrap();
        assert_eq!(st.multipart_parts_uploaded, 2);
        assert!(st.range_get_count >= 2);
        assert_eq!(
            st.objects.get("stream-bucket/mp/multipart-6m.bin").map(Vec::as_slice),
            Some(large_payload.as_slice())
        );
    }

    // Stream back > 5 MiB object from S3 -> Telegram via bounded ranged reads into a real durable Telegram upload.
    let reimport = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "operation": "copy",
            "source_kind": "s3",
            "source_connection_id": s3_id,
            "source_object_key": "multipart-6m.bin",
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
            "destination_name": "streamed-back-6m.bin",
        }))
        .await;
    reimport.assert_status(202);
    assert_eq!(reimport.json()["verified"].as_bool(), Some(false));
    assert_eq!(reimport.json()["status"].as_str(), Some("in_progress"));
    let reimport_id: i64 = reimport.json()["id"].as_str().unwrap().parse()?;
    let reimport_upload_id = db::query!(
        "SELECT telegram_upload_id FROM storage_provider_transfers WHERE id = {reimport_id} AND user_id = {owner_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let reimport_binding = provider::read(owner_id, durable::UploadId::from_db(reimport_upload_id)?)
        .await?
        .unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let reimport_sim = Simulator::start(reimport_binding, Duration::from_millis(5), Fault::None).await?;
    let mut reimport_ready = false;
    for _ in 0..64 {
        if pipeline::tick(
            &spool,
            &reimport_sim,
            reimport_binding.user_id,
            reimport_binding.transfer,
            "s3-mp-reimport-test",
            NonZeroU32::new(2).unwrap(),
        )
        .await?
        .outcome
            == TickOutcome::ReadyToPublish
        {
            reimport_ready = true;
            break;
        }
    }
    assert!(
        reimport_ready,
        "6 MiB S3 -> Telegram child upload reached ReadyToPublish"
    );
    publication::publish_and_verify(&spool, &reimport_sim, reimport_binding).await?;

    let reimport_done = db::query!(
        "SELECT status, verified, destination_file_id FROM storage_provider_transfers WHERE id = {reimport_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(reimport_done.try_get::<String>("status")?, "completed");
    assert!(reimport_done.try_get::<bool>("verified")?);
    let imported_id = reimport_done.try_get::<i64>("destination_file_id")?.to_string();
    let replica_linked = db::query!(
        "SELECT file_id FROM s3_object_replicas
         WHERE user_id = {owner_id} AND s3_connection_id = {s3_id} AND object_key = 'multipart-6m.bin'"
    )
    .scalar::<Option<i64>>()
    .await?
    .flatten();
    assert_eq!(replica_linked.map(|v| v.to_string()), Some(imported_id.clone()));
    let verified_files = app.get("/files/verified").acting_as(&owner).await;
    verified_files.assert_ok();
    assert!(
        verified_files.json()["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"].as_str() == Some(imported_id.as_str())
                && r["name"].as_str() == Some("streamed-back-6m.bin"))
    );

    // Stage and execute Telegram Account A -> Account B migration worker step.
    let mig_stage = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            "operation": "migrate",
            "source_kind": "telegram",
            "source_file_id": file_id,
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
        }))
        .await;
    mig_stage.assert_status(202);
    let mig_id = mig_stage.json()["id"].as_str().unwrap().to_owned();

    let mig_exec = app
        .post(format!("/storage-network/cross-transfers/{mig_id}/execute"))
        .acting_as(&owner)
        .await;
    mig_exec.assert_ok();
    assert_eq!(mig_exec.json()["status"].as_str(), Some("in_progress"));
    assert_eq!(mig_exec.json()["verified"].as_bool(), Some(false));
    assert_eq!(
        mig_exec.json()["bytes_transferred"].as_str(),
        Some(large_len.to_string().as_str())
    );
    let dest_ref = mig_exec.json()["destination_ref"].as_str().unwrap().to_owned();
    assert!(dest_ref.starts_with(&format!("telegram:{session_b}:transfer:")));
    let new_tid: i64 = dest_ref.rsplit(':').next().unwrap().parse().unwrap();
    let bound_count: Option<i64> = db::query!(
        "SELECT count(*) FROM telegram_upload_bindings WHERE transfer_id = {new_tid} AND session_id = {session_b}"
    )
    .scalar()
    .await?;
    assert_eq!(bound_count, Some(1));
    Box::pin(publish_child(&app, owner_id, mig_id.parse()?, &large_payload)).await?;

    // A source read alone cannot prove that the device published the file.
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(&owner)
        .json(json!({ "label": "Worker Mesh Node", "platform": "linux" }))
        .await;
    pairing.assert_created();
    let pcode = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({
            "pairing_code": pcode,
            "device_name": "Worker Mesh Node",
            "agent_version": "0.1.0",
            "iroh_node_id": "iroh_node_worker_exec",
        }))
        .await;
    paired.assert_created();
    let dev_id: i64 = paired.json()["device"]["id"].as_str().unwrap().parse().unwrap();
    let root_res = app
        .post(format!("/storage-network/devices/{dev_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label": "Mesh Target",
            "root_kind": "directory",
            "relative_label_path": "mesh-exports",
            "allow_read": true,
            "allow_write": true,
            "allow_delete": false,
        }))
        .await;
    root_res.assert_created();
    let r_id: i64 = root_res.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    let mesh_stage = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
            "operation": "copy",
            "source_kind": "telegram",
            "source_file_id": file_id,
            "destination_kind": "mesh",
            "destination_device_id": dev_id,
            "destination_root_id": r_id,
            "destination_object_key": "mesh-exports/multipart-6m.bin",
        }))
        .await;
    mesh_stage.assert_status(202);
    let mesh_exec_id = mesh_stage.json()["id"].as_str().unwrap().to_owned();

    let mesh_exec = app
        .post(format!("/storage-network/cross-transfers/{mesh_exec_id}/execute"))
        .acting_as(&owner)
        .await;
    mesh_exec.assert_ok();
    assert_eq!(mesh_exec.json()["status"].as_str(), Some("in_progress"));
    assert_eq!(mesh_exec.json()["verified"].as_bool(), Some(false));

    let mesh_cancel = app
        .post(format!("/storage-network/cross-transfers/{mesh_exec_id}/cancel"))
        .acting_as(&owner)
        .await;
    mesh_cancel.assert_ok();
    assert_eq!(mesh_cancel.json()["status"].as_str(), Some("cancelled"));

    // Mesh uploads wait for an authenticated agent without a 409 loop.
    let m2t_stage = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id": "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
            "operation": "copy",
            "source_kind": "mesh",
            "source_device_id": dev_id,
            "source_root_id": r_id,
            "source_object_key": "mesh-exports/in.bin",
            "destination_kind": "telegram",
            "destination_connection_id": session_b,
        }))
        .await;
    m2t_stage.assert_status(202);
    let m2t_id = m2t_stage.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/storage-network/cross-transfers/{m2t_id}/execute"))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

async fn publish_child(app: &Application, owner: i64, parent: i64, expected: &[u8]) -> laravel::Result<()> {
    let child=db::query!("SELECT telegram_upload_id FROM storage_provider_transfers WHERE user_id={owner} AND id={parent} AND NOT verified AND status='in_progress'").scalar::<i64>().await?.unwrap();
    let binding = provider::read(owner, durable::UploadId::from_db(child)?)
        .await?
        .unwrap();
    let sim = Simulator::start(binding, Duration::from_millis(1), Fault::None).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    for _ in 0..100 {
        if pipeline::tick(
            &spool,
            &sim,
            owner,
            binding.transfer,
            "tg-cross-test",
            NonZeroU32::new(2).unwrap(),
        )
        .await?
        .outcome
            == TickOutcome::ReadyToPublish
        {
            break;
        }
    }
    publication::publish_and_verify(&spool, &sim, binding).await?;
    let dest = db::query!(
        "SELECT f.object_id FROM storage_provider_transfers t
        JOIN files f ON f.user_id=t.user_id AND f.id=t.destination_file_id
        WHERE t.id={parent} AND t.user_id={owner} AND t.status='completed' AND t.verified
            AND t.source_sha256=t.destination_sha256 AND t.telegram_upload_id=f.object_id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(child, dest);
    let source = spool.verified_source(owner, dest).await?;
    let mut received = vec![];
    while (received.len() as u64) < source.size {
        received.extend(source.read_next(received.len() as u64, source.size).await?);
    }
    assert!(expected == received);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn telegram_mesh_both_directions_require_real_bytes_and_independent_receipts(
    app: Application,
) -> laravel::Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized', telegram_account_id=790001,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let bytes: Vec<u8> = (0_usize..512 * 1024 + 139).map(|i| (i % 241) as u8).collect();
    let digest = Sha256::digest(&bytes)
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect::<String>();
    let file = Box::pin(stage_verified_telegram_file(
        &app,
        &user,
        session,
        "dGVzdC5iaW4=",
        &bytes,
    ))
    .await?;
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(&user)
        .json(json!({"label":"Transfers","platform":"linux"}))
        .await;
    let device=app.post("/api/v1/mesh/pair").json(json!({"pairing_code":pairing.json()["pairing_code"],"device_name":"Transfers","agent_version":"test","iroh_node_id":"transfer-fixture"})).await;
    device.assert_created();
    let dev: i64 = device.json()["device"]["id"].as_str().unwrap().parse()?;
    let token = format!("Bearer {}", device.json()["auth_token"].as_str().unwrap());
    let root = app
        .post(format!("/storage-network/devices/{dev}/roots"))
        .acting_as(&user)
        .json(json!({
            "label":"Folder","root_kind":"directory","relative_label_path":"exports","mount_identity":"test-mount",
            "allow_write":true,"allow_read":true,"allow_delete":false
        }))
        .await;
    root.assert_created();
    let root: i64 = root.json()["data"]["id"].as_str().unwrap().parse()?;
    db::query!("UPDATE mesh_shared_roots SET available=true WHERE id={root}")
        .update()
        .await?;
    let collection = "/api/v1/mesh/telegram-transfers";
    let path = "/storage-network/cross-transfers";
    let key = "a9dd4ddd-62a3-487f-b1e0-d30599c63988";
    let staged = app
        .post(path)
        .acting_as(&user)
        .json(json!({"operation":"copy","request_id":key,
        "source_kind":"telegram","source_file_id":file,"destination_kind":"mesh","destination_device_id":dev,
        "destination_root_id":root,"destination_object_key":"folder/test.bin"}))
        .await;
    staged.assert_status(202);
    let id: i64 = staged.json()["id"].as_str().unwrap().parse()?;
    let url = format!("{collection}/{id}");
    let jobs = app.get(collection).header("authorization", &token).await;
    jobs.assert_ok();
    assert_eq!(jobs.json()["data"][0]["id"], id);
    let action = |act: &str, offset: usize, hash: &str| json!({"action":act,"offset":offset,"request_id":key,"root_identity":"test-mount","size_bytes":bytes.len(),"sha256":hash});
    app.post(&url)
        .header("authorization", &token)
        .json(action("receipt", 0, &digest))
        .await
        .assert_status(409);
    app.post(&url)
        .header("authorization", &token)
        .json(action("read", 16, &digest))
        .await
        .assert_status(409);
    let object = db::query!("SELECT object_id FROM files WHERE id={file} AND user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let competing_read = spool.verified_source(owner, object).await?;
    app.post(&url)
        .header("authorization", &token)
        .json(action("read", 0, &digest))
        .await
        .assert_status(429);
    drop(competing_read);
    let pending = app.get(collection).header("authorization", &token).await;
    assert_eq!(pending.json()["data"][0]["offset"], 0);
    let mut received = vec![];
    for offset in [0, 0, 512 * 1024] {
        let response = app
            .post(&url)
            .header("authorization", &token)
            .json(action("read", offset, &digest))
            .await;
        response.assert_ok();
        let chunk = STANDARD.decode(response.json()["data"].as_str().unwrap())?;
        assert_eq!(response.json()["offset"], offset + chunk.len());
        received.truncate(offset);
        received.extend(chunk);
    }
    assert!(received == bytes);
    app.post(&url)
        .header("authorization", &token)
        .json(action("receipt", 0, &digest))
        .await
        .assert_status(409);
    app.post(&url)
        .header("authorization", &token)
        .json(action("publish", 0, &digest))
        .await
        .assert_ok();
    app.post(format!("{path}/{id}/cancel"))
        .acting_as(&user)
        .await
        .assert_status(409);
    app.post(&url)
        .header("authorization", &token)
        .json(action("receipt", 0, &"0".repeat(64)))
        .await
        .assert_status(409);
    for _ in 0..2 {
        app.post(&url)
            .header("authorization", &token)
            .json(action("receipt", 0, &digest))
            .await
            .assert_ok();
    }
    let actual = app.get(path).acting_as(&user).await;
    assert_eq!(actual.json()["data"][0]["status"], "completed");
    assert_eq!(actual.json()["data"][0]["destination_sha256"], digest);

    let key = "686b6bf8-8c51-4469-9bc7-6507813b9f34";
    let inbound = json!({"operation":"copy","request_id":key,"source_kind":"mesh","source_device_id":dev,
        "source_root_id":root,"source_object_key":"folder/test.bin","destination_kind":"telegram","destination_connection_id":session});
    let staged = app.post(path).acting_as(&user).json(inbound.clone()).await;
    staged.assert_status(202);
    let id: i64 = staged.json()["id"].as_str().unwrap().parse()?;
    let url = format!("{collection}/{id}");
    let write = |offset: usize, hash: &str| {
        json!({"action":"write","request_id":key,"root_identity":"test-mount","offset":offset,
        "size_bytes":bytes.len(),"sha256":hash,"data":STANDARD.encode(&bytes[offset..bytes.len().min(offset+512*1024)])})
    };
    let first = app
        .post(&url)
        .header("authorization", &token)
        .json(write(0, &digest))
        .await;
    first.assert_ok();
    let next = first.json()["offset"].as_u64().unwrap() as usize;
    assert_eq!(next, 512 * 1024);
    let again = app.post(path).acting_as(&user).json(inbound).await;
    again.assert_status(202);
    assert_eq!(again.json()["id"], id.to_string());
    app.post(&url)
        .header("authorization", &token)
        .json(write(0, &digest))
        .await
        .assert_status(409);
    app.post(&url)
        .header("authorization", &token)
        .json(write(next, &"1".repeat(64)))
        .await
        .assert_status(409);
    let jobs = app.get(collection).header("authorization", &token).await;
    assert_eq!(jobs.json()["data"][0]["offset"], next);
    let last = app
        .post(&url)
        .header("authorization", &token)
        .json(write(next, &digest))
        .await;
    last.assert_ok();
    assert_eq!(last.json()["offset"], bytes.len());
    let jobs = app.get(collection).header("authorization", &token).await;
    assert_eq!(jobs.json()["data"], json!([]));
    Box::pin(publish_child(&app, owner, id, &bytes)).await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn overlapping_telegram_copy_workers_reuse_one_upload_without_spurious_failures(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::storage::actions::cross_provider::process_pending_cross_transfers;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let source = registry::create(owner, ConnectionKind::Personal).await?;
    let dest = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=790001+id,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id IN ({source},{dest})").update().await?;
    let bytes: Vec<u8> = (0..4 * simulator::PART + 137).map(|i| (i % 251) as u8).collect();
    let file = Box::pin(stage_verified_telegram_file(
        &app,
        &user,
        source,
        "c291cmNlLmJpbg==",
        &bytes,
    ))
    .await?;
    let parent=app.post("/storage-network/cross-transfers").acting_as(&user).json(json!({
        "request_id":"29e84696-1067-462a-84f4-3ca47a96860b","operation":"migrate",
        "source_kind":"telegram","source_file_id":file,"destination_kind":"telegram","destination_connection_id":dest
    })).await;
    parent.assert_status(202);
    let id: i64 = parent.json()["id"].as_str().unwrap().parse()?;
    let config = app.config().section::<SpoolStorage>();
    let (one, two) = tokio::join!(
        Box::pin(process_pending_cross_transfers(config, 1)),
        Box::pin(process_pending_cross_transfers(config, 1))
    );
    let (one, two) = (one?, two?);
    assert_eq!(one.failed + two.failed, 0);
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_upload_bindings WHERE user_id={owner} AND session_id={dest}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Box::pin(publish_child(&app, owner, id, &bytes)).await?;
    Ok(())
}

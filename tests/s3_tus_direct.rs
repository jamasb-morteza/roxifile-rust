#[path = "support/tus_app.rs"]
mod tus_app;

use app::{config::SpoolStorage, domains::storage::cross_provider, models::User};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{db, http::Method, testing::prelude::*};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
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
    fail_put_503: bool,
    put_count: usize,
    create_mp_count: usize,
    upload_part_count: usize,
    complete_mp_count: usize,
    delete_count: usize,
    range_get_count: usize,
    seen_paths: Vec<String>,
    seen_queries: Vec<String>,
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
                    Vec::new()
                };

                if !has_sigv4 || !has_amz_date {
                    let resp = "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes()).await;
                    return;
                }

                let mut resp_status = "200 OK";
                let mut resp_headers = String::new();
                let mut resp_body = Vec::new();
                {
                    let mut guard = st.lock().unwrap();
                    guard.seen_paths.push(path.to_owned());
                    if !query.is_empty() {
                        guard.seen_queries.push(query.to_owned());
                    }
                    match method {
                        "HEAD" => {
                            if let Some(obj) = guard.objects.get(path) {
                                resp_headers = format!("Content-Length: {}\r\n", obj.len());
                            } else if path.matches('/').count() <= 1 {
                                resp_status = "200 OK";
                            } else {
                                resp_status = "404 Not Found";
                            }
                        }
                        "PUT" => {
                            if guard.fail_put_503 {
                                resp_status = "503 Service Unavailable";
                            } else if let (Some(upload_id), Some(part_str)) =
                                (query_param(query, "uploadId"), query_param(query, "partNumber"))
                            {
                                let part_num = part_str.parse::<u32>().unwrap_or(0);
                                if let Some((_, mp_parts)) = guard.multipart_uploads.get_mut(upload_id) {
                                    mp_parts.push((part_num, body));
                                    guard.upload_part_count += 1;
                                    resp_headers = format!("ETag: \"etag-{part_num}\"\r\n");
                                } else {
                                    resp_status = "404 Not Found";
                                }
                            } else {
                                guard.objects.insert(path.to_owned(), body);
                                guard.put_count += 1;
                                resp_headers = "ETag: \"single-etag\"\r\n".to_owned();
                            }
                        }
                        "POST" => {
                            if query_param(query, "uploads").is_some() {
                                guard.next_upload_seq += 1;
                                guard.create_mp_count += 1;
                                let uid = format!("mp-{}", guard.next_upload_seq);
                                guard
                                    .multipart_uploads
                                    .insert(uid.clone(), (path.to_owned(), Vec::new()));
                                resp_body = format!(
                                    "<InitiateMultipartUploadResult><UploadId>{uid}</UploadId></InitiateMultipartUploadResult>"
                                )
                                .into_bytes();
                            } else if let Some(upload_id) = query_param(query, "uploadId") {
                                if let Some((obj_path, mut mp_parts)) = guard.multipart_uploads.remove(upload_id) {
                                    mp_parts.sort_by_key(|(num, _)| *num);
                                    let mut joined = Vec::new();
                                    for (_, data) in mp_parts {
                                        joined.extend_from_slice(&data);
                                    }
                                    guard.objects.insert(obj_path, joined);
                                    guard.complete_mp_count += 1;
                                    resp_body = b"<CompleteMultipartUploadResult/>".to_vec();
                                } else {
                                    resp_status = "404 Not Found";
                                }
                            } else {
                                resp_status = "400 Bad Request";
                            }
                        }
                        "GET" => {
                            if let Some(obj) = guard.objects.get(path).cloned() {
                                let mut payload = if let Some((start, end)) = range_hdr {
                                    guard.range_get_count += 1;
                                    if start >= obj.len() {
                                        resp_status = "416 Range Not Satisfiable";
                                        Vec::new()
                                    } else {
                                        resp_status = "206 Partial Content";
                                        let stop = end.min(obj.len() - 1);
                                        resp_headers = format!("Content-Range: bytes {start}-{stop}/{}\r\n", obj.len());
                                        obj[start..=stop].to_vec()
                                    }
                                } else {
                                    obj
                                };
                                if guard.corrupt_next_get && !payload.is_empty() {
                                    guard.corrupt_next_get = false;
                                    payload[0] ^= 0xFF;
                                }
                                resp_body = payload;
                            } else {
                                resp_status = "404 Not Found";
                            }
                        }
                        "DELETE" => {
                            if let Some(upload_id) = query_param(query, "uploadId") {
                                guard.multipart_uploads.remove(upload_id);
                                resp_status = "204 No Content";
                            } else {
                                guard.objects.remove(path);
                                guard.delete_count += 1;
                                resp_status = "204 No Content";
                            }
                        }
                        _ => resp_status = "405 Method Not Allowed",
                    }
                }
                let head_out = format!(
                    "HTTP/1.1 {resp_status}\r\n{resp_headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    resp_body.len()
                );
                let _ = stream.write_all(head_out.as_bytes()).await;
                if !resp_body.is_empty() {
                    let _ = stream.write_all(&resp_body).await;
                }
            });
        }
    });

    (addr, state)
}

async fn create_s3_conn(
    app: &Application,
    user: &User,
    addr: std::net::SocketAddr,
    key_prefix: &str,
    quota_bytes: Option<i64>,
) -> String {
    let mut body = json!({
        "label": "Local MinIO",
        "endpoint_url": format!("http://{addr}"),
        "region": "us-east-1",
        "bucket": "roxi-direct",
        "key_prefix": key_prefix,
        "access_key_id": "AKIA_DIRECT_TEST",
        "secret_access_key": "direct-secret-do-not-leak",
        "path_style": true,
    });
    if let Some(q) = quota_bytes {
        body["quota_bytes"] = json!(q);
    }
    let resp = app.post("/storage-network/s3").acting_as(user).json(body).await;
    resp.assert_created();
    resp.json()["data"]["id"].as_str().unwrap().to_owned()
}

fn search_url(spec: serde_json::Value) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("spec", &spec.to_string());
    format!("/search/results?{}", query.finish())
}

fn tus_metadata_filename(name: &str) -> String {
    format!("filename {}", STANDARD.encode(name.as_bytes()))
}

async fn tus_upload_bytes(
    app: &Application,
    user: &User,
    conn_id: &str,
    dir_id: Option<&str>,
    filename: &str,
    payload: &[u8],
    chunk_size: usize,
) -> String {
    let mut req = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", payload.len().to_string())
        .header("upload-metadata", tus_metadata_filename(filename))
        .header("roxifile-s3-connection", conn_id);
    if let Some(dir) = dir_id {
        req = req.header("roxifile-directory", dir);
    }
    let created = req.await;
    created.assert_created();
    let location = created.header("location").expect("TUS Location").to_owned();
    let tus_id = location.rsplit('/').next().unwrap().to_owned();

    let mut offset = 0usize;
    while offset < payload.len() {
        let end = (offset + chunk_size).min(payload.len());
        let patched = app
            .patch(format!("/tus/{tus_id}"))
            .acting_as(user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", offset.to_string())
            .header("content-type", "application/offset+octet-stream")
            .body(payload[offset..end].to_vec())
            .await;
        patched.assert_no_content();
        offset = end;
        assert_eq!(patched.header("upload-offset"), Some(offset.to_string().as_str()));
    }
    tus_id
}

async fn mark_spool_cleaned(transfer_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE upload_transfers
         SET spool_state = 'cleaned',
             cleanup_requested_at = clock_timestamp(),
             cleaned_at = clock_timestamp(),
             updated_at = clock_timestamp()
         WHERE id = {transfer_id}"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn direct_tus_to_s3_put_readback_catalog_search_and_cleaned_spool_downloads(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let (addr, mock_state) = spawn_mock_s3().await;
    let conn_id = create_s3_conn(&app, &user, addr, "tenant", None).await;

    let folder_resp = app
        .post("/directories")
        .acting_as(&user)
        .json(json!({"name": "S3 Notes"}))
        .await;
    folder_resp.assert_created();
    let dir_id = folder_resp.json()["id"].as_str().unwrap().to_owned();

    let payload = b"Hello direct TUS to S3 storage! Line two.\n".to_vec();
    let tus_id = tus_upload_bytes(&app, &user, &conn_id, Some(&dir_id), "notes.txt", &payload, 16).await;

    let state = db::query!(
        "SELECT id, state FROM upload_transfers WHERE user_id = {owner} AND tus_id = CAST({tus_id} AS uuid)"
    )
    .select_one()
    .await?
    .unwrap();
    let transfer_id: i64 = state.try_get("id")?;
    assert_eq!(state.try_get::<String>("state")?, "completed");
    assert_eq!(mock_state.lock().unwrap().put_count, 1);

    let listing = app
        .get(format!("/files/verified?directory={dir_id}"))
        .acting_as(&user)
        .await;
    listing.assert_ok().assert_json_count_at("data", 1);
    let file_id = listing.json()["data"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(listing.json()["data"][0]["provider"].as_str(), Some("s3"));

    let search_all = app.get(search_url(json!({"q":"notes.txt"}))).acting_as(&user).await;
    search_all.assert_ok().assert_json_count_at("data", 1);

    let search_s3 = app
        .get(search_url(json!({"q":"notes.txt","provider":"s3"})))
        .acting_as(&user)
        .await;
    search_s3.assert_ok().assert_json_count_at("data", 1);

    let search_tg = app
        .get(search_url(json!({"q":"notes.txt","provider":"telegram"})))
        .acting_as(&user)
        .await;
    search_tg.assert_ok().assert_json_count_at("data", 0);

    let props = app.get(format!("/files/{file_id}/properties")).acting_as(&user).await;
    props.assert_ok();
    assert!(!props.text().contains("direct-secret-do-not-leak"));
    assert_eq!(props.json()["provider"].as_str(), Some("s3"));
    assert_eq!(props.json()["connection_id"].as_str(), Some(conn_id.as_str()));
    assert_eq!(props.json()["connection_kind"].as_str(), Some("s3_compatible"));
    assert_eq!(props.json()["connection_state"].as_str(), Some("available"));

    // Simulate post-cleanup spool so reads must stream directly from S3.
    mark_spool_cleaned(transfer_id).await?;

    let status_resp = app
        .post(format!("/files/{file_id}/download-status"))
        .acting_as(&user)
        .await;
    status_resp.assert_ok();
    assert_eq!(status_resp.json()["state"].as_str(), Some("ready"));
    assert_eq!(
        status_resp.json()["confirmed_bytes"].as_str(),
        Some(payload.len().to_string().as_str())
    );

    let full = app.get(format!("/files/{file_id}/download")).acting_as(&user).await;
    full.assert_ok();
    assert_eq!(full.bytes(), payload.as_slice());

    let head = app
        .request(Method::HEAD, format!("/files/{file_id}/download"))
        .acting_as(&user)
        .await;
    head.assert_ok();
    assert_eq!(head.header("content-length"), Some(payload.len().to_string().as_str()));

    let partial = app
        .get(format!("/files/{file_id}/download"))
        .acting_as(&user)
        .header("range", "bytes=4-15")
        .await;
    partial.assert_status(206);
    assert_eq!(partial.bytes(), &payload[4..=15]);

    let suffix = app
        .get(format!("/files/{file_id}/download"))
        .acting_as(&user)
        .header("range", "bytes=-8")
        .await;
    suffix.assert_status(206);
    assert_eq!(suffix.bytes(), &payload[payload.len() - 8..]);

    app.get(format!("/files/{file_id}/download"))
        .acting_as(&user)
        .header("range", "bytes=9999-")
        .await
        .assert_status(416);

    let preview = app.get(format!("/files/{file_id}/preview-text")).acting_as(&user).await;
    preview.assert_ok();
    assert_eq!(
        preview.json()["text"].as_str(),
        Some(std::str::from_utf8(&payload).unwrap())
    );

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn direct_tus_to_s3_multipart_over_5mib_and_range_across_part_boundary(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let (addr, mock_state) = spawn_mock_s3().await;
    let conn_id = create_s3_conn(&app, &user, addr, "", None).await;

    let total_len = 6 * 1024 * 1024 + 19;
    let payload: Vec<u8> = (0..total_len).map(|i| ((i * 31 + 17) % 251) as u8).collect();
    let tus_id = tus_upload_bytes(&app, &user, &conn_id, None, "big.bin", &payload, 1024 * 1024).await;

    let transfer_id = db::query!(
        "SELECT id FROM upload_transfers WHERE user_id = {owner} AND tus_id = CAST({tus_id} AS uuid) AND state = 'completed'"
    )
    .scalar::<i64>()
    .await?
    .expect("multipart transfer should complete");

    {
        let st = mock_state.lock().unwrap();
        assert_eq!(st.create_mp_count, 1);
        assert_eq!(st.upload_part_count, 2);
        assert_eq!(st.complete_mp_count, 1);
        assert!(st.seen_queries.iter().any(|q| q == "uploads="));
    }

    let file_id = db::query!("SELECT id FROM files WHERE user_id = {owner} AND object_id = {transfer_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let replica_size =
        db::query!("SELECT size_bytes FROM s3_object_replicas WHERE user_id = {owner} AND file_id = {file_id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(replica_size, Some(total_len as i64));

    mark_spool_cleaned(transfer_id).await?;

    let start = 5 * 1024 * 1024 - 20;
    let end = 5 * 1024 * 1024 + 20;
    let partial = app
        .get(format!("/files/{file_id}/download"))
        .acting_as(&user)
        .header("range", format!("bytes={start}-{end}"))
        .await;
    partial.assert_status(206);
    assert_eq!(partial.bytes(), &payload[start..=end]);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn direct_tus_to_s3_minio_path_style_utf8_quota_disabled_isolation_and_exclusion(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let (addr, mock_state) = spawn_mock_s3().await;
    let conn_id = create_s3_conn(&app, &owner, addr, "", Some(100)).await;

    // UTF-8 + space + paren + '+' filename with empty prefix on path-style MinIO.
    let utf8_name = "my report (1)+گزارش.txt";
    let payload = b"0123456789abcdef0123".to_vec(); // 20 bytes
    let _tus_id = tus_upload_bytes(&app, &owner, &conn_id, None, utf8_name, &payload, 20).await;
    {
        let st = mock_state.lock().unwrap();
        assert!(st.seen_paths.iter().any(|p| {
            p.starts_with("/roxi-direct/uploads/")
                && p.contains("my%20report%20%281%29%2B%DA%AF%D8%B2%D8%A7%D8%B1%D8%B4.txt")
                && !p.contains("%25")
        }));
    }

    // Empty upload rejected -> 422.
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "0")
        .header("roxifile-s3-connection", &conn_id)
        .await
        .assert_status(422);

    // Quota exceeded -> 507 (20 used + 81 > 100).
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "81")
        .header("roxifile-s3-connection", &conn_id)
        .await
        .assert_status(507);

    // Stranger cannot bind owner's S3 connection -> 404.
    app.post("/tus")
        .acting_as(&stranger)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "10")
        .header("roxifile-s3-connection", &conn_id)
        .await
        .assert_not_found();

    // Mutual exclusion with Telegram/managed/protected -> 400.
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "10")
        .header("roxifile-s3-connection", &conn_id)
        .header("roxifile-telegram-session", "1")
        .await
        .assert_status(400);
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "10")
        .header("roxifile-s3-connection", &conn_id)
        .header("roxifile-managed-drive", "1")
        .await
        .assert_status(400);

    // Disabled S3 connection -> 409.
    app.patch(format!("/storage-network/s3/{conn_id}"))
        .acting_as(&owner)
        .json(json!({"enabled": false}))
        .await
        .assert_ok();
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "10")
        .header("roxifile-s3-connection", &conn_id)
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn direct_tus_to_s3_corrupt_readback_fails_closed_and_deletes_remote_object(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let (addr, mock_state) = spawn_mock_s3().await;
    let conn_id = create_s3_conn(&app, &user, addr, "", None).await;
    mock_state.lock().unwrap().corrupt_next_get = true;

    let tus_id = tus_upload_bytes(
        &app,
        &user,
        &conn_id,
        None,
        "corrupt.bin",
        b"integrity-check-payload",
        23,
    )
    .await;

    let state =
        db::query!("SELECT state FROM upload_transfers WHERE user_id = {owner} AND tus_id = CAST({tus_id} AS uuid)")
            .scalar::<String>()
            .await?;
    assert_eq!(state.as_deref(), Some("failed"));
    assert!(mock_state.lock().unwrap().objects.is_empty());
    assert!(mock_state.lock().unwrap().delete_count >= 1);
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM storage_objects WHERE user_id = {owner}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM files WHERE user_id = {owner}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM s3_object_replicas WHERE user_id = {owner}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn direct_tus_to_s3_transient_503_retries_via_cross_transfer_worker(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let (addr, mock_state) = spawn_mock_s3().await;
    let conn_id = create_s3_conn(&app, &user, addr, "retry", None).await;
    mock_state.lock().unwrap().fail_put_503 = true;

    let payload = b"retry-after-503-bytes".to_vec();
    let tus_id = tus_upload_bytes(&app, &user, &conn_id, None, "retry.txt", &payload, payload.len()).await;

    let row = db::query!(
        "SELECT id, state, spool_state FROM upload_transfers WHERE user_id = {owner} AND tus_id = CAST({tus_id} AS uuid)"
    )
    .select_one()
    .await?
    .unwrap();
    let transfer_id: i64 = row.try_get("id")?;
    assert_eq!(row.try_get::<String>("state")?, "retry_waiting");
    assert_eq!(row.try_get::<String>("spool_state")?, "retained");
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM files WHERE user_id = {owner}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    mock_state.lock().unwrap().fail_put_503 = false;
    db::query!(
        "UPDATE upload_transfers
         SET retry_at = clock_timestamp() - interval '1 second'
         WHERE id = {transfer_id} AND user_id = {owner}"
    )
    .update()
    .await?;
    let spool_cfg = app.config().get::<SpoolStorage>().expect("spool config");
    let report = cross_provider::process_pending_cross_transfers(spool_cfg, 10).await?;
    assert!(report.processed >= 1);
    assert!(report.completed >= 1);
    assert_eq!(report.failed, 0);

    let state = db::query!("SELECT state FROM upload_transfers WHERE id = {transfer_id} AND user_id = {owner}")
        .scalar::<String>()
        .await?;
    assert_eq!(state.as_deref(), Some("completed"));
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM files WHERE user_id = {owner} AND object_id = {transfer_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM s3_object_replicas WHERE user_id = {owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );

    Ok(())
}

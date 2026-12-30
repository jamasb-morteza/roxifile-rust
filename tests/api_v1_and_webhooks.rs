use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};

fn test_hmac_sha256_hex(secret: &str, message: &str) -> String {
    let mut key_block = [0u8; 64];
    let key_bytes = secret.as_bytes();
    if key_bytes.len() > 64 {
        let hashed = Sha256::digest(key_bytes);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key_bytes.len()].copy_from_slice(key_bytes);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message.as_bytes());
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let final_digest = outer.finalize();

    let mut hex = String::with_capacity(64);
    for b in final_digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

#[laravel::test]
async fn bearer_api_v1_endpoints_enforce_scopes_revocation_suspension_and_sync_delta(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    // OpenAPI document is publicly readable under /api/v1/openapi.json.
    let spec = app.get("/api/v1/openapi.json").await;
    spec.assert_ok();
    assert_eq!(spec.json()["openapi"].as_str(), Some("3.1.0"));

    // Unauthenticated API calls fail closed with 401.
    app.get("/api/v1/files").await.assert_status(401);

    // Create scoped personal API token via authenticated session route.
    let created = app
        .post("/account/api-tokens")
        .acting_as(&user)
        .json(json!({
            "name": "Desktop Sync Agent",
            "scopes": ["files:read", "files:write", "search:read", "transfers:read", "sharing:read", "workspaces:read", "sync:read"],
            "expires_in_days": 30
        }))
        .await;
    created.assert_created();
    let token_id = created.json()["token"]["id"].as_str().unwrap().to_owned();
    let plain_token = created.json()["plain_text_token"].as_str().unwrap().to_owned();
    assert!(plain_token.starts_with("rxk_"));

    let bearer = format!("Bearer {plain_token}");

    // Read-only token lacks webhooks:write -> 403.
    app.get("/api/v1/webhooks")
        .header("authorization", &bearer)
        .await
        .assert_status(403);

    // Create directory and inspect files/directories/connections/transfers/search/sharing/workspaces/sync.
    let dir_res = app
        .post("/api/v1/directories")
        .header("authorization", &bearer)
        .json(json!({ "name": "API Synced" }))
        .await;
    dir_res.assert_created();

    app.get("/api/v1/directories")
        .header("authorization", &bearer)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/v1/files")
        .header("authorization", &bearer)
        .await
        .assert_ok();
    app.get("/api/v1/connections")
        .header("authorization", &bearer)
        .await
        .assert_ok();
    app.get("/api/v1/transfers")
        .header("authorization", &bearer)
        .await
        .assert_ok();
    app.get("/api/v1/search")
        .header("authorization", &bearer)
        .await
        .assert_ok();
    app.get("/api/v1/sharing/links")
        .header("authorization", &bearer)
        .await
        .assert_ok();
    app.get("/api/v1/workspaces")
        .header("authorization", &bearer)
        .await
        .assert_ok();

    let sync = app
        .get("/api/v1/sync/changes?since=0")
        .header("authorization", &bearer)
        .await;
    sync.assert_ok();
    assert_eq!(sync.json()["conflict_policy"].as_str(), Some("server_revision_fenced"));
    assert_eq!(sync.json()["changes"].as_array().unwrap().len(), 1);

    // Suspended users cannot use previously issued Bearer tokens.
    let uid = i64::try_from(user.id)?;
    db::query!("UPDATE users SET suspended_at = clock_timestamp() WHERE id = {uid}")
        .update()
        .await?;
    app.get("/api/v1/files")
        .header("authorization", &bearer)
        .await
        .assert_status(401);

    db::query!("UPDATE users SET suspended_at = NULL WHERE id = {uid}")
        .update()
        .await?;

    // Token listing never exposes secret; stranger cannot revoke another user's token.
    let tokens_list = app.get("/account/api-tokens").acting_as(&user).await;
    tokens_list.assert_ok();
    assert!(tokens_list.json()["data"][0].get("token_hash").is_none());

    app.delete(format!("/account/api-tokens/{token_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    app.delete(format!("/account/api-tokens/{token_id}"))
        .acting_as(&user)
        .await
        .assert_ok();

    app.get("/api/v1/files")
        .header("authorization", &bearer)
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn webhooks_block_ssrf_sign_hmac_payloads_and_record_delivery_history(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let created = app
        .post("/account/api-tokens")
        .acting_as(&user)
        .json(json!({ "name": "Webhook Token", "scopes": ["webhooks:write"] }))
        .await;
    created.assert_created();
    let bearer = format!("Bearer {}", created.json()["plain_text_token"].as_str().unwrap());

    // Reject HTTP, loopback, metadata, and RFC1918 SSRF webhook targets.
    for bad_url in [
        "http://hooks.example.com/events",
        "https://localhost/hook",
        "https://127.0.0.1/hook",
        "https://169.254.169.254/latest/meta-data",
        "https://10.0.0.5/internal",
    ] {
        app.post("/api/v1/webhooks")
            .header("authorization", &bearer)
            .json(json!({
                "name": "Bad Hook",
                "target_url": bad_url,
                "events": ["file.created"]
            }))
            .await
            .assert_status(422);
    }

    let hook = app
        .post("/api/v1/webhooks")
        .header("authorization", &bearer)
        .json(json!({
            "name": "Production Hook",
            "target_url": "https://hooks.example.org/roxifile",
            "events": ["transfer.completed", "file.created"],
            "max_retries": 5
        }))
        .await;
    hook.assert_created();
    let hook_id = hook.json()["subscription"]["id"].as_str().unwrap().to_owned();
    let signing_secret = hook.json()["signing_secret"].as_str().unwrap().to_owned();
    assert!(signing_secret.starts_with("whsec_"));

    let list_hooks = app.get("/api/v1/webhooks").header("authorization", &bearer).await;
    list_hooks.assert_ok();
    assert!(list_hooks.json()["data"][0].get("signing_secret").is_none());

    let payload = json!({ "file_id": "42", "action": "uploaded" });
    let delivery = app
        .post(format!("/api/v1/webhooks/{hook_id}/test"))
        .header("authorization", &bearer)
        .json(json!({ "event_type": "file.created", "payload": payload }))
        .await;
    delivery.assert_status(202);
    let ts = delivery.json()["timestamp_unix"].as_i64().unwrap();
    let sig = delivery.json()["signature"].as_str().unwrap().to_owned();
    let expected_sig = test_hmac_sha256_hex(&signing_secret, &format!("{ts}.{}", serde_json::to_string(&payload)?));
    assert_eq!(sig, expected_sig);

    let history = app
        .get(format!("/api/v1/webhooks/{hook_id}/deliveries"))
        .header("authorization", &bearer)
        .await;
    history.assert_ok();
    assert_eq!(history.json()["data"].as_array().unwrap().len(), 1);

    app.delete(format!("/api/v1/webhooks/{hook_id}"))
        .header("authorization", &bearer)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn webhook_worker_dispatches_signed_http_retries_and_fails_terminally(app: Application) -> laravel::Result<()> {
    use app::domains::identity::webhooks::{self, ClaimedWebhookDelivery, WebhookDispatchReport};
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    let user = User::factory().create().await?;
    let created = app
        .post("/account/api-tokens")
        .acting_as(&user)
        .json(json!({ "name": "Worker Token", "scopes": ["webhooks:write"] }))
        .await;
    created.assert_created();
    let bearer = format!("Bearer {}", created.json()["plain_text_token"].as_str().unwrap());

    let hook = app
        .post("/api/v1/webhooks")
        .header("authorization", &bearer)
        .json(json!({
            "name": "Delivery Worker Hook",
            "target_url": "https://hooks.example.org/worker-test",
            "events": ["file.created", "transfer.completed"],
            "max_retries": 1
        }))
        .await;
    hook.assert_created();
    let hook_id = hook.json()["subscription"]["id"].as_str().unwrap().to_owned();
    let signing_secret = hook.json()["signing_secret"].as_str().unwrap().to_owned();

    // Enqueue two deliveries: #1 will succeed over real local HTTP, #2 will fail then exhaust retries.
    let d1 = app
        .post(format!("/api/v1/webhooks/{hook_id}/test"))
        .header("authorization", &bearer)
        .json(json!({ "event_type": "file.created", "payload": { "file_id": "101" } }))
        .await;
    d1.assert_status(202);
    let d1_id: i64 = d1.json()["id"].as_str().unwrap().parse().unwrap();

    // Start local HTTP receiver to verify exact headers and HMAC signature on the wire.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock webhook receiver");
    let receiver_addr = listener.local_addr().unwrap();
    type CapturedRequest = (HashMap<String, String>, String);
    let captured: Arc<Mutex<Vec<CapturedRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_bg = Arc::clone(&captured);
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut header_end = None;
            let mut content_length = 0usize;
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if header_end.is_none()
                            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            for line in String::from_utf8_lossy(&buf[..pos]).lines().skip(1) {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(end) = header_end
                            && buf.len() >= end + content_length
                        {
                            break;
                        }
                    }
                }
            }
            if let Some(end) = header_end {
                let mut headers = HashMap::new();
                for line in String::from_utf8_lossy(&buf[..end]).lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                    }
                }
                let body = String::from_utf8_lossy(&buf[end..end + content_length]).to_string();
                captured_bg.lock().unwrap().push((headers, body));
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                let _ = stream.flush();
            }
        }
    });

    let receiver_url = format!("http://{receiver_addr}/hook");
    let report = webhooks::dispatch_due_deliveries_with(10, |delivery| {
        let headers = webhooks::webhook_request_headers(delivery);
        let url = receiver_url.clone();
        let body = delivery.payload_json.clone();
        async move {
            let client = reqwest::Client::builder().no_proxy().build().map_err(|_| None)?;
            let mut req = client.post(url).body(body);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            match req.send().await {
                Ok(res) if res.status().is_success() => Ok(res.status().as_u16()),
                Ok(res) => Err(Some(res.status().as_u16())),
                Err(_) => Err(None),
            }
        }
    })
    .await?;

    assert_eq!(
        report,
        WebhookDispatchReport {
            delivered: 1,
            retrying: 0,
            failed: 0,
        }
    );

    {
        let received = captured.lock().unwrap();
        assert_eq!(received.len(), 1);
        let (ref hdrs, ref body) = received[0];
        assert_eq!(hdrs.get("x-roxifile-event").map(String::as_str), Some("file.created"));
        assert_eq!(
            hdrs.get("x-roxifile-delivery").map(String::as_str),
            Some(d1_id.to_string().as_str())
        );
        let ts = hdrs.get("x-roxifile-timestamp").unwrap();
        let expected_sig = format!(
            "sha256={}",
            test_hmac_sha256_hex(&signing_secret, &format!("{ts}.{body}"))
        );
        assert_eq!(hdrs.get("x-roxifile-signature"), Some(&expected_sig));
    }

    app.assert_database_has(
        "webhook_deliveries",
        json!({ "id": d1_id, "status": "delivered", "last_http_status": 200 }),
    )
    .await;

    // Live deliver_http refuses local/SSRF targets cleanly without panicking.
    let ssrf_probe = ClaimedWebhookDelivery {
        id: d1_id,
        subscription_id: hook_id.parse().unwrap(),
        target_url: "https://127.0.0.1/blocked".to_owned(),
        event_type: "file.created".to_owned(),
        payload_json: "{}".to_owned(),
        signature: "0".repeat(64),
        timestamp_unix: 1,
        attempts: 1,
        max_retries: 1,
    };
    assert_eq!(webhooks::deliver_http(&ssrf_probe).await, Err(None));

    // Enqueue delivery #2 and test retry -> backoff -> terminal failure when max_retries = 1 is exhausted.
    let d2 = app
        .post(format!("/api/v1/webhooks/{hook_id}/test"))
        .header("authorization", &bearer)
        .json(json!({ "event_type": "transfer.completed", "payload": { "transfer_id": "99" } }))
        .await;
    d2.assert_status(202);
    let d2_id: i64 = d2.json()["id"].as_str().unwrap().parse().unwrap();

    // Attempt 1 fails with 503 -> transitions to 'retrying' (attempts=2) with next_retry_at set.
    let r1 = webhooks::dispatch_due_deliveries_with(10, |_| async { Err(Some(503)) }).await?;
    assert_eq!(
        r1,
        WebhookDispatchReport {
            delivered: 0,
            retrying: 1,
            failed: 0,
        }
    );
    app.assert_database_has(
        "webhook_deliveries",
        json!({ "id": d2_id, "status": "retrying", "attempts": 2, "last_http_status": 503 }),
    )
    .await;

    // Before backoff elapses, claiming returns 0 deliveries.
    let premature = webhooks::dispatch_due_deliveries_with(10, |_| async { Ok(200) }).await?;
    assert_eq!(premature, WebhookDispatchReport::default());

    // Fast-forward due window in DB; Attempt 2 fails with 500 -> attempts (2) > max_retries (1) => 'failed'.
    db::query!(
        "UPDATE webhook_deliveries SET next_retry_at = clock_timestamp() - interval '1 second' WHERE id = {d2_id}"
    )
    .update()
    .await?;
    let r2 = webhooks::dispatch_due_deliveries_with(10, |_| async { Err(Some(500)) }).await?;
    assert_eq!(
        r2,
        WebhookDispatchReport {
            delivered: 0,
            retrying: 0,
            failed: 1,
        }
    );
    app.assert_database_has(
        "webhook_deliveries",
        json!({ "id": d2_id, "status": "failed", "attempts": 2, "last_http_status": 500 }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn bearer_api_v1_enforces_dynamic_per_plan_and_override_rate_limits(app: Application) -> laravel::Result<()> {
    let free_user = User::factory().create().await?;
    let override_user = User::factory().create().await?;
    let pro_user = User::factory().create().await?;

    let free_uid = i64::try_from(free_user.id)?;
    let override_uid = i64::try_from(override_user.id)?;
    let pro_uid = i64::try_from(pro_user.id)?;

    db::query!("UPDATE users SET plan_id = (SELECT id FROM user_plans WHERE slug = 'free') WHERE id = {free_uid}")
        .update()
        .await?;
    db::query!("UPDATE users SET plan_id = (SELECT id FROM user_plans WHERE slug = 'pro') WHERE id = {pro_uid}")
        .update()
        .await?;
    db::query!("INSERT INTO user_limit_overrides (user_id, max_concurrent_uploads) VALUES ({override_uid}, 1)")
        .insert()
        .await?;

    let issue_token = |user: &User| {
        let app = app.clone();
        let user = user.clone();
        async move {
            let res = app
                .post("/account/api-tokens")
                .acting_as(&user)
                .json(json!({ "name": "Throttle Token", "scopes": ["files:read"] }))
                .await;
            res.assert_created();
            format!("Bearer {}", res.json()["plain_text_token"].as_str().unwrap())
        }
    };

    let free_bearer = issue_token(&free_user).await;
    let override_bearer = issue_token(&override_user).await;
    let pro_bearer = issue_token(&pro_user).await;

    // Pro plan gets 120 requests/min.
    let pro_res = app.get("/api/v1/files").header("authorization", &pro_bearer).await;
    pro_res.assert_ok();
    assert_eq!(pro_res.header("x-ratelimit-limit"), Some("120"));

    // Override with max_concurrent_uploads = 1 gets 10 requests/min and rejects the 11th with 429.
    for i in 0..10 {
        let res = app.get("/api/v1/files").header("authorization", &override_bearer).await;
        res.assert_ok();
        if i == 0 {
            assert_eq!(res.header("x-ratelimit-limit"), Some("10"));
        }
    }
    app.get("/api/v1/files")
        .header("authorization", &override_bearer)
        .await
        .assert_status(429);

    // Free plan gets 30 requests/min and rejects the 31st with 429 without being blocked by override_user's bucket.
    for i in 0..30 {
        let res = app.get("/api/v1/files").header("authorization", &free_bearer).await;
        res.assert_ok();
        if i == 0 {
            assert_eq!(res.header("x-ratelimit-limit"), Some("30"));
        }
    }
    app.get("/api/v1/files")
        .header("authorization", &free_bearer)
        .await
        .assert_status(429);

    Ok(())
}

async fn seed_api_verified_file(owner: i64, name: &str, size_bytes: i64) -> laravel::Result<i64> {
    let session = match db::query!(
        "SELECT id FROM telegram_sessions WHERE user_id = {owner} AND telegram_account_id = {owner} LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => db::query!(
            "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
             VALUES({owner},'personal','authorized',{owner},'synthetic')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .unwrap()
        .try_get::<i64>("id")?,
    };

    let pub_key = format!("api-v1-fixture-{owner}-{name}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},{size_bytes},{size_bytes},{size_bytes},{size_bytes},1,1,'completed',{pub_key},'synthetic',decode(repeat('11',32),'hex'),decode(repeat('11',32),'hex'),{size_bytes},clock_timestamp(),'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO telegram_upload_bindings(transfer_id,user_id,session_id,account_id,dc_id)
         VALUES({transfer},{owner},{session},{owner},2)"
    )
    .insert()
    .await?;

    let mime = if name.ends_with(".mp3") {
        "audio/mpeg"
    } else {
        "text/plain"
    };
    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,{mime}
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         VALUES({owner},{transfer},NULL,{name})
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(file_id)
}

#[laravel::test]
async fn bearer_api_v1_sharing_workspaces_playlists_and_playback_sync_end_to_end(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let peer = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let peer_id = i64::try_from(peer.id)?;

    let spec = app.get("/api/v1/openapi.json").await;
    spec.assert_ok();
    let paths = spec.json()["paths"].clone();
    for required_path in [
        "/sharing/links/{id}/save",
        "/sharing/requests",
        "/sharing/encrypted-grants",
        "/sharing/devices",
        "/sharing/trusted-recipients",
        "/workspaces/{id}/invitations",
        "/media/playlists",
        "/media/playlists/discover",
        "/sync/playback",
    ] {
        assert!(
            paths.get(required_path).is_some(),
            "missing openapi path {required_path}"
        );
    }

    // Issue read-only token and full mobile token for owner, plus sharing/workspaces/media token for peer.
    let ro_tok = app
        .post("/account/api-tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "RO Token",
            "scopes": ["sharing:read", "workspaces:read", "media:read", "sync:read"]
        }))
        .await;
    ro_tok.assert_created();
    let ro_bearer = format!("Bearer {}", ro_tok.json()["plain_text_token"].as_str().unwrap());

    let rw_tok = app
        .post("/account/api-tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Mobile Full",
            "scopes": [
                "files:read", "sharing:read", "sharing:write",
                "workspaces:read", "workspaces:write",
                "media:read", "media:write",
                "sync:read", "sync:write"
            ]
        }))
        .await;
    rw_tok.assert_created();
    let owner_bearer = format!("Bearer {}", rw_tok.json()["plain_text_token"].as_str().unwrap());

    let peer_tok = app
        .post("/account/api-tokens")
        .acting_as(&peer)
        .json(json!({
            "name": "Peer Mobile",
            "scopes": [
                "sharing:read", "sharing:write",
                "workspaces:read", "workspaces:write",
                "media:read", "media:write"
            ]
        }))
        .await;
    peer_tok.assert_created();
    let peer_bearer = format!("Bearer {}", peer_tok.json()["plain_text_token"].as_str().unwrap());

    let file_id = seed_api_verified_file(owner_id, "mobile-shared.txt", 128).await?;
    let chat = app
        .post("/media/chats")
        .acting_as(&owner)
        .json(json!({
            "peer_kind": "channel",
            "external_chat_id": "-10099887766",
            "title": "Protected Channel"
        }))
        .await;
    chat.assert_created();
    let chat_id = chat.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/media/chats/{chat_id}/sync"))
        .acting_as(&owner)
        .json(json!({
            "tracks": [{
                "external_message_id": 1,
                "title": "vault_track.roxif",
                "artist": "Vault Artist",
                "duration_seconds": 120,
                "size_bytes": 2048,
                "mime_type": "application/x-roxifile-encrypted"
            }]
        }))
        .await
        .assert_ok();
    let protected_track_id = app.get("/media/tracks").acting_as(&owner).await.json()["data"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();

    // Read-only token must fail closed with 403 on all new write scopes.
    app.post("/api/v1/sharing/links")
        .header("authorization", &ro_bearer)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "recipient",
            "recipient_user_id": peer_id
        }))
        .await
        .assert_status(403);
    app.post("/api/v1/workspaces")
        .header("authorization", &ro_bearer)
        .json(json!({ "name": "Denied WS" }))
        .await
        .assert_status(403);
    app.post("/api/v1/media/playlists")
        .header("authorization", &ro_bearer)
        .json(json!({ "name": "Denied PL" }))
        .await
        .assert_status(403);
    app.put("/api/v1/sync/playback")
        .header("authorization", &ro_bearer)
        .json(json!({ "position_ms": 1000 }))
        .await
        .assert_status(403);

    // Sharing links + incoming + Save to Library + revoke.
    let link_res = app
        .post("/api/v1/sharing/links")
        .header("authorization", &owner_bearer)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "recipient",
            "recipient_user_id": peer_id,
            "allow_download": true
        }))
        .await;
    link_res.assert_created();
    let link_id = link_res.json()["link"]["id"].as_str().unwrap().to_owned();

    app.get("/api/v1/sharing/incoming")
        .header("authorization", &peer_bearer)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    let saved = app
        .post(format!("/api/v1/sharing/links/{link_id}/save"))
        .header("authorization", &peer_bearer)
        .json(json!({ "copied_name": "saved-copy.txt" }))
        .await;
    saved.assert_created();
    assert_eq!(saved.json()["copied_name"].as_str(), Some("saved-copy.txt"));

    app.delete(format!("/api/v1/sharing/links/{link_id}"))
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();

    // File requests + encrypted grants + devices + trusted recipients.
    let req_res = app
        .post("/api/v1/sharing/requests")
        .header("authorization", &owner_bearer)
        .json(json!({ "name": "Drop Photos Here", "max_submissions": 5 }))
        .await;
    req_res.assert_created();
    let req_id = req_res.json()["request"]["id"].as_str().unwrap().to_owned();

    app.get("/api/v1/sharing/requests")
        .header("authorization", &owner_bearer)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.delete(format!("/api/v1/sharing/requests/{req_id}"))
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();

    app.get("/api/v1/sharing/encrypted-grants")
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();
    app.get("/api/v1/sharing/devices")
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();
    app.get("/api/v1/sharing/trusted-recipients")
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();

    // Workspaces full flow: create -> invite -> accept -> update role -> comment -> mark read -> show.
    let ws = app
        .post("/api/v1/workspaces")
        .header("authorization", &owner_bearer)
        .json(json!({ "name": "Family Mobile", "description": "Shared albums" }))
        .await;
    ws.assert_created();
    let ws_id = ws.json()["id"].as_str().unwrap().to_owned();

    let invite = app
        .post(format!("/api/v1/workspaces/{ws_id}/invitations"))
        .header("authorization", &owner_bearer)
        .json(json!({ "email": peer.email, "role": "uploader" }))
        .await;
    invite.assert_created();
    let invite_token = invite.json()["token"].as_str().unwrap().to_owned();

    app.post(format!("/api/v1/workspaces/invitations/{invite_token}/accept"))
        .header("authorization", &peer_bearer)
        .await
        .assert_ok();

    app.patch(format!("/api/v1/workspaces/{ws_id}/members/{peer_id}"))
        .header("authorization", &owner_bearer)
        .json(json!({ "role": "editor" }))
        .await
        .assert_ok();

    app.post(format!("/api/v1/workspaces/{ws_id}/comments"))
        .header("authorization", &peer_bearer)
        .json(json!({ "body": "Uploaded the trip photos!" }))
        .await
        .assert_created();

    app.post(format!("/api/v1/workspaces/{ws_id}/read"))
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();

    let detail = app
        .get(format!("/api/v1/workspaces/{ws_id}"))
        .header("authorization", &owner_bearer)
        .await;
    detail.assert_ok();
    assert_eq!(detail.json()["members"].as_array().unwrap().len(), 2);
    assert_eq!(detail.json()["comments"].as_array().unwrap().len(), 1);
    assert_eq!(detail.json()["unread_count"].as_i64(), Some(0));

    // Playlists & Discover full flow.
    let pl = app
        .post("/api/v1/media/playlists")
        .header("authorization", &owner_bearer)
        .json(json!({
            "name": "Tehran Night Drive",
            "description": "Public collaborative mix",
            "visibility": "public",
            "collaborative": true
        }))
        .await;
    pl.assert_created();
    let pl_id = pl.json()["id"].as_str().unwrap().to_owned();

    app.get("/api/v1/media/playlists/discover?q=Tehran")
        .header("authorization", &peer_bearer)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    app.post(format!("/api/v1/media/playlists/{pl_id}/members"))
        .header("authorization", &owner_bearer)
        .json(json!({ "email": peer.email, "role": "contributor" }))
        .await
        .assert_ok();

    let follow = app
        .post(format!("/api/v1/media/playlists/{pl_id}/follow"))
        .header("authorization", &peer_bearer)
        .await;
    follow.assert_ok();
    assert_eq!(follow.json()["active"].as_bool(), Some(true));

    let like = app
        .post(format!("/api/v1/media/playlists/{pl_id}/like"))
        .header("authorization", &peer_bearer)
        .await;
    like.assert_ok();
    assert_eq!(like.json()["active"].as_bool(), Some(true));

    let pl_detail = app
        .get(format!("/api/v1/media/playlists/{pl_id}"))
        .header("authorization", &peer_bearer)
        .await;
    pl_detail.assert_ok();
    assert_eq!(pl_detail.json()["followed_by_actor"].as_bool(), Some(true));
    assert_eq!(pl_detail.json()["liked_by_actor"].as_bool(), Some(true));

    app.delete(format!("/api/v1/media/playlists/{pl_id}/members/{peer_id}"))
        .header("authorization", &owner_bearer)
        .await
        .assert_ok();

    // A public playlist stops being eligible for recommendations if a protected track is added.
    app.get("/api/v1/media/recommendations")
        .header("authorization", &peer_bearer)
        .await
        .assert_ok()
        .assert_json_count_at("curator_playlists", 1);
    app.post(format!("/api/v1/media/playlists/{pl_id}/tracks"))
        .header("authorization", &owner_bearer)
        .json(json!({"op":"add","track_ids":[protected_track_id]}))
        .await
        .assert_ok();
    app.get("/api/v1/media/recommendations")
        .header("authorization", &peer_bearer)
        .await
        .assert_ok()
        .assert_json_count_at("curator_playlists", 0);

    // Cross-device playback-resume sync: empty -> rev 1 -> rev 2 -> stale rev 1 (409) -> protected track (422).
    let pb0 = app
        .get("/api/v1/sync/playback")
        .header("authorization", &owner_bearer)
        .await;
    pb0.assert_ok();
    assert!(pb0.json()["state"].is_null());

    let pb1 = app
        .put("/api/v1/sync/playback")
        .header("authorization", &owner_bearer)
        .json(json!({
            "track_identity": "trk:alpha:1",
            "playlist_id": pl_id.parse::<i64>().unwrap(),
            "position_ms": 42000,
            "queue_identities": ["trk:alpha:1", "trk:beta:2"],
            "device_label": "Pixel 9",
            "expected_revision": 0
        }))
        .await;
    pb1.assert_ok();
    assert_eq!(pb1.json()["state"]["revision"].as_i64(), Some(1));
    assert_eq!(pb1.json()["state"]["position_ms"].as_i64(), Some(42000));

    let pb2 = app
        .put("/api/v1/sync/playback")
        .header("authorization", &owner_bearer)
        .json(json!({
            "track_identity": "trk:beta:2",
            "position_ms": 15000,
            "queue_identities": ["trk:beta:2"],
            "device_label": "Web Browser",
            "expected_revision": 1
        }))
        .await;
    pb2.assert_ok();
    assert_eq!(pb2.json()["state"]["revision"].as_i64(), Some(2));

    app.put("/api/v1/sync/playback")
        .header("authorization", &owner_bearer)
        .json(json!({
            "track_identity": "trk:stale:0",
            "position_ms": 500,
            "expected_revision": 1
        }))
        .await
        .assert_status(409);

    app.put("/api/v1/sync/playback")
        .header("authorization", &owner_bearer)
        .json(json!({
            "track_id": protected_track_id,
            "position_ms": 5000
        }))
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn bearer_api_v1_three_layer_music_recommendations_enforce_consent_and_protect_roxif001(
    app: Application,
) -> laravel::Result<()> {
    let listener = User::factory().create().await?;
    let curator = User::factory().create().await?;

    let l_tok = app
        .post("/account/api-tokens")
        .acting_as(&listener)
        .json(json!({ "name": "Rec Token", "scopes": ["media:read", "media:write"] }))
        .await;
    l_tok.assert_created();
    let listener_bearer = format!("Bearer {}", l_tok.json()["plain_text_token"].as_str().unwrap());

    let ro_tok = app
        .post("/account/api-tokens")
        .acting_as(&listener)
        .json(json!({ "name": "Rec RO", "scopes": ["media:read"] }))
        .await;
    ro_tok.assert_created();
    let ro_bearer = format!("Bearer {}", ro_tok.json()["plain_text_token"].as_str().unwrap());

    // Seed public curator playlist (Layer 3 must work even with taste consent OFF — zero privacy penalty).
    let pl = app
        .post("/media/playlists")
        .acting_as(&curator)
        .json(json!({
            "name": "Ambient Horizons",
            "description": "Public ambient curation",
            "visibility": "public",
            "collaborative": false,
            "allow_contributor_copy": true
        }))
        .await;
    pl.assert_created();

    // Verify OpenAPI advertises the recommendation routes.
    let spec = app.get("/api/v1/openapi.json").await;
    spec.assert_ok();
    assert!(spec.json()["paths"].get("/media/recommendations").is_some());
    assert!(
        spec.json()["paths"]
            .get("/media/recommendations/taste-signals")
            .is_some()
    );

    let read = "/api/v1/media/recommendations";
    let write = "/api/v1/media/recommendations/taste-signals";
    let consent = "/account/consent-center/purposes/music_taste_insights";
    let signal = |label: &str| {
        json!({
            "fingerprint_hex": roxifile_core::music::taste_fingerprint(label),
            "play_weight": 5, "completion_ratio_bp": 9500
        })
    };
    let payload = json!({"signals": [signal("ambient")]});
    app.get(read).await.assert_status(401);
    app.post(write).json(&payload).await.assert_status(401);
    app.delete(write).await.assert_status(401);
    app.post(write)
        .header("authorization", &ro_bearer)
        .json(&payload)
        .await
        .assert_status(403);
    app.delete(write)
        .header("authorization", &ro_bearer)
        .await
        .assert_status(403);
    app.post("/media/playlists")
        .acting_as(&curator)
        .json(json!({"name":"Private collection","visibility":"private"}))
        .await
        .assert_created();
    let off = app.get(read).header("authorization", &listener_bearer).await;
    off.assert_ok()
        .assert_json_count_at("collaborative_clusters", 0)
        .assert_json_count_at("curator_playlists", 1);
    assert_eq!(off.json()["taste_consent_granted"], false);
    assert_eq!(off.json()["curator_playlists"][0]["match_score"], 0);
    app.post(write)
        .header("authorization", &listener_bearer)
        .json(&payload)
        .await
        .assert_status(403);
    app.put(consent)
        .acting_as(&listener)
        .json(json!({"granted":true,"policy_version":1}))
        .await
        .assert_ok();

    for bad in [
        json!([]),
        json!([{"fingerprint_hex":"secret.roxif","play_weight":1,"completion_ratio_bp":1000}]),
        json!([{"genre":"private tag","artist_normalized":"private@example.org","play_weight":1,"completion_ratio_bp":0}]),
        json!([signal("ambient"), signal("ambient")]),
        json!([{"fingerprint_hex":"a".repeat(64),"play_weight":0,"completion_ratio_bp":1}]),
        json!([{"fingerprint_hex":"a".repeat(64),"play_weight":1,"completion_ratio_bp":10001}]),
    ] {
        app.post(write)
            .header("authorization", &listener_bearer)
            .json(json!({"signals":bad}))
            .await
            .assert_status(422);
    }

    for _ in 0..2 {
        let synced = app
            .post(write)
            .header("authorization", &listener_bearer)
            .json(&payload)
            .await;
        synced.assert_ok();
        assert_eq!(synced.json(), json!({"consent_granted":true,"signal_count":1}));
    }
    let mine = app.get(read).header("authorization", &ro_bearer).await;
    mine.assert_ok().assert_json_count_at("collaborative_clusters", 0);
    assert_eq!(mine.json()["taste_signal_count"], 1);
    assert_eq!(mine.json()["curator_playlists"][0]["match_score"], 50);
    assert!(!mine.text().contains("fingerprint_hex"));

    let withdrawn = app.delete(write).header("authorization", &listener_bearer).await;
    withdrawn.assert_ok();
    assert_eq!(withdrawn.json(), json!({"consent_granted":false,"signal_count":0}));
    app.post(write)
        .header("authorization", &listener_bearer)
        .json(&payload)
        .await
        .assert_status(403);
    let after = app.get(read).header("authorization", &listener_bearer).await;
    after.assert_ok().assert_json_count_at("curator_playlists", 1);
    assert_eq!(after.json()["taste_consent_granted"], false);
    assert_eq!(after.json()["curator_playlists"][0]["match_score"], 0);
    app.assert_database_count("mobile_music_taste_signals", 0).await;
    Ok(())
}

#[laravel::test]
async fn mobile_music_matches_only_public_interests_shared_by_three_active_peers(
    app: Application,
) -> laravel::Result<()> {
    let path = "/api/v1/media/recommendations";
    let consent = "/account/consent-center/purposes/music_taste_insights";
    let mut listeners = Vec::new();
    for index in 0..4 {
        let user = User::factory().create().await?;
        app.put(consent)
            .acting_as(&user)
            .json(json!({"granted":true}))
            .await
            .assert_ok();
        let token = app
            .post("/account/api-tokens")
            .acting_as(&user)
            .json(json!({"name":"Mobile", "scopes":["media:read","media:write"]}))
            .await;
        token.assert_created();
        let bearer = format!("Bearer {}", token.json()["plain_text_token"].as_str().unwrap());
        let mut labels = vec!["ambient", "house"];
        if index != 0 {
            labels.extend(["jazz", "private label"]);
        }
        let signals: Vec<_> = labels
            .iter()
            .map(|label| {
                json!({
                    "fingerprint_hex":roxifile_core::music::taste_fingerprint(label),
                    "play_weight":2, "completion_ratio_bp":0
                })
            })
            .collect();
        app.post(format!("{path}/taste-signals"))
            .header("authorization", &bearer)
            .json(json!({"signals":signals}))
            .await
            .assert_ok();
        listeners.push((user, bearer));
    }
    let (listener, bearer) = &listeners[0];
    app.post("/media/playlists")
        .acting_as(listener)
        .json(json!({"name":"Jazz club","visibility":"public"}))
        .await
        .assert_created();
    let response = app.get(path).header("authorization", bearer).await;
    response.assert_ok().assert_json_count_at("collaborative_clusters", 1);
    assert_eq!(
        response.json()["collaborative_clusters"][0],
        json!({"label":"Jazz","contributor_count":3})
    );
    assert_eq!(response.json()["curator_playlists"][0]["match_score"], 25);
    for (peer, _) in &listeners[1..] {
        assert!(!response.text().contains(&peer.email));
        assert!(!response.text().contains(&peer.name));
    }
    app.put(consent)
        .acting_as(&listeners[1].0)
        .json(json!({"granted":false}))
        .await
        .assert_ok();
    let after = app.get(path).header("authorization", bearer).await;
    after.assert_ok().assert_json_count_at("collaborative_clusters", 0);
    assert_eq!(after.json()["taste_signal_count"], 2);
    assert_eq!(after.json()["curator_playlists"][0]["match_score"], 0);
    app.assert_database_count("mobile_music_taste_signals", 10).await;
    Ok(())
}

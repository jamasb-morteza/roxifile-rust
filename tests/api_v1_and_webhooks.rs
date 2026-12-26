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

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

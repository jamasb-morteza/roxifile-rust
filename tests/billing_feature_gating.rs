use app::domains::protection::dto::devices::{compute_device_proof_digest, encode_hex};
use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{Application, db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};

fn enforced_billing_app() -> Application {
    app::testing::configure()
        .with_envs([("ROXIFILE_BILLING_ENFORCE_GATES", "true")])
        .create()
}

async fn create_api_token(app: &Application, user: &User, scopes: &[&str]) -> laravel::Result<String> {
    let res = app
        .post("/account/api-tokens")
        .acting_as(user)
        .json(json!({
            "name": "Feature Gate Client",
            "scopes": scopes,
        }))
        .await;
    res.assert_created();
    Ok(res.json()["plain_text_token"].as_str().unwrap().to_owned())
}

async fn create_verified_file(owner: i64, name: &str, size_bytes: i64, seq: i64) -> laravel::Result<i64> {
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

    let pub_key = format!("gate-fixture-{owner}-{seq}");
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

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,'text/plain'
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

fn synthetic_spki(seed: u8) -> (String, String) {
    let mut spki = vec![0x30u8; 390];
    spki[1] = seed;
    spki[389] = seed.wrapping_mul(5);
    let b64 = STANDARD.encode(&spki);
    let fp = encode_hex(&Sha256::digest(&spki));
    (b64, fp)
}

async fn register_and_verify_protection_device(
    app: &Application,
    user: &User,
    seed: u8,
) -> laravel::Result<(i64, String)> {
    let user_id = i64::try_from(user.id)?;
    let (spki, fp) = synthetic_spki(seed);
    let dev = app
        .post("/protection/devices")
        .acting_as(user)
        .json(json!({ "name": format!("Device {seed}"), "fingerprint": fp, "public_key_spki": spki }))
        .await;
    dev.assert_created();
    let dev_id: i64 = dev.json()["id"].as_str().unwrap().parse().unwrap();
    let nonce = dev.json()["challenge_nonce"].as_str().unwrap().to_owned();
    app.post(format!("/protection/devices/{dev_id}/verify"))
        .acting_as(user)
        .json(json!({ "proof_digest": compute_device_proof_digest(user_id, &fp, &nonce) }))
        .await
        .assert_ok();
    Ok((dev_id, fp))
}

async fn pair_mesh_device(app: &Application, owner: &User) -> laravel::Result<String> {
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(owner)
        .json(json!({ "label": "Gate Test NAS", "platform": "linux" }))
        .await;
    pairing.assert_created();
    let pairing_code = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({
            "pairing_code": pairing_code,
            "device_name": "Linux Box",
            "agent_version": "0.3.0",
            "iroh_node_id": "a".repeat(64),
        }))
        .await;
    paired.assert_created();
    Ok(paired.json()["auth_token"].as_str().unwrap().to_owned())
}

#[laravel::test]
async fn free_launch_mode_allows_all_features_by_default(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let file_id = create_verified_file(owner_id, "launch.txt", 128, 1).await?;
    let token = create_api_token(
        &app,
        &owner,
        &[
            "billing:read",
            "sync:read",
            "sync:write",
            "tts:synthesize",
            "media:write",
        ],
    )
    .await?;

    let ent = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    ent.assert_ok();
    assert_eq!(ent.json()["effective_tier"], "free");
    assert_eq!(ent.json()["gates_enforced"], false);
    assert_eq!(ent.json()["free_launch_mode"], true);

    // Smart playlist & snapshot allowed in Free Launch Mode.
    let smart = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Free Launch Smart", "kind": "smart", "smart_rules": { "genre": "Rock" } }))
        .await;
    smart.assert_created();
    let smart_id = smart.json()["id"].as_str().unwrap().to_owned();

    app.post(format!("/media/playlists/{smart_id}/snapshots"))
        .acting_as(&owner)
        .json(json!({ "label": "v1" }))
        .await
        .assert_created();

    // Permanent passworded share link allowed in Free Launch Mode.
    app.post("/sharing/links")
        .acting_as(&owner)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "public",
            "password": "launch-password",
            "max_downloads": 5,
        }))
        .await
        .assert_created();

    // Sync changes & playback resume allowed in Free Launch Mode.
    app.get("/api/v1/sync/changes?since=0&limit=10")
        .header("authorization", format!("Bearer {token}"))
        .await
        .assert_ok();

    app.put("/api/v1/sync/playback")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "track_identity": "local-track-1",
            "position_ms": 15000,
            "queue_identities": ["local-track-1"],
            "device_label": "Android",
        }))
        .await
        .assert_ok();

    // Hosted TTS allowed in Free Launch Mode.
    app.post("/api/v1/tts?metadata=true")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "text": "Free launch voice check" }))
        .await
        .assert_ok();

    // AI/MCP token allowed in Free Launch Mode once consent is explicitly granted.
    app.put("/account/consent-center/purposes/ai_processing")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1, "scope_json": { "mode": "per_task" } }))
        .await
        .assert_ok();
    app.post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Free Launch AI Task",
            "access_mode": "ai_per_task",
            "expires_in_days": 7,
        }))
        .await
        .assert_created();

    Ok(())
}

#[laravel::test(app = enforced_billing_app)]
async fn enforced_gates_enforce_tiers_and_credits_while_preserving_trust_14_zero_privacy_penalty(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let user = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let user_id = i64::try_from(user.id)?;
    let recipient_id = i64::try_from(recipient.id)?;

    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let file_id = create_verified_file(user_id, "gate-doc.bin", 256, 1).await?;
    let (user_dev_id, _) = register_and_verify_protection_device(&app, &user, 11).await?;
    let (rec_dev_id, rec_fp) = register_and_verify_protection_device(&app, &recipient, 22).await?;
    let _ = user_dev_id;

    app.post("/protection/trusted-recipients")
        .acting_as(&user)
        .json(json!({
            "recipient_user_id": recipient_id,
            "recipient_device_id": rec_dev_id,
            "verified_fingerprint": rec_fp,
        }))
        .await
        .assert_created();

    let mesh_token = pair_mesh_device(&app, &user).await?;
    let token = create_api_token(
        &app,
        &user,
        &[
            "billing:read",
            "sync:read",
            "sync:write",
            "tts:synthesize",
            "media:write",
        ],
    )
    .await?;

    let ent = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    ent.assert_ok();
    assert_eq!(ent.json()["effective_tier"], "free");
    assert_eq!(ent.json()["gates_enforced"], true);
    assert_eq!(ent.json()["free_launch_mode"], false);

    // ROXI-TRUST.14 invariants: zero consents still allow core local/privacy/basic features on Free.
    let manual_pl = app
        .post("/media/playlists")
        .acting_as(&user)
        .json(json!({ "name": "Free Personal Mix", "kind": "manual", "visibility": "public" }))
        .await;
    manual_pl.assert_created();
    let manual_pl_id = manual_pl.json()["id"].as_str().unwrap().to_owned();

    app.post("/sharing/links")
        .acting_as(&user)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "public",
            "expires_in_seconds": 7 * 86_400,
        }))
        .await
        .assert_created();

    app.get("/account/consent-center").acting_as(&user).await.assert_ok();
    app.get("/account/data-export").acting_as(&user).await.assert_ok();

    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {mesh_token}"))
        .json(json!({ "connection_type": "lan" }))
        .await
        .assert_ok();

    // Paid features return 402 on Free when gates are enforced.
    app.post("/media/playlists")
        .acting_as(&user)
        .json(json!({ "name": "Blocked Smart", "kind": "smart", "smart_rules": { "genre": "Jazz" } }))
        .await
        .assert_status(402);

    app.post(format!("/media/playlists/{manual_pl_id}/snapshots"))
        .acting_as(&user)
        .json(json!({ "label": "blocked-snap" }))
        .await
        .assert_status(402);

    app.post(format!("/api/v1/media/playlists/{manual_pl_id}/members"))
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "email": recipient.email, "role": "editor" }))
        .await
        .assert_status(402);

    for bad_share in [
        json!({ "target_kind": "file", "target_id": file_id, "audience": "public" }),
        json!({ "target_kind": "file", "target_id": file_id, "audience": "public", "expires_in_seconds": 8 * 86_400 }),
        json!({ "target_kind": "file", "target_id": file_id, "audience": "public", "expires_in_seconds": 3600, "password": "secret-pw" }),
        json!({ "target_kind": "file", "target_id": file_id, "audience": "public", "expires_in_seconds": 3600, "max_downloads": 5 }),
    ] {
        app.post("/sharing/links")
            .acting_as(&user)
            .json(bad_share)
            .await
            .assert_status(402);
    }

    let header_b64 = STANDARD.encode([9u8; 64]);
    let envelope = json!({
        "version": 1,
        "algorithm": "RSA-OAEP-256",
        "wrappedKey": STANDARD.encode([4u8; 384]),
    });
    app.post("/sharing/encrypted-grants")
        .acting_as(&user)
        .json(json!({
            "file_id": file_id,
            "recipient_user_id": recipient_id,
            "recipient_device_id": rec_dev_id,
            "recipient_fingerprint": rec_fp,
            "header_b64": header_b64,
            "wrapped_key_envelope": envelope,
        }))
        .await
        .assert_status(402);

    app.get("/api/v1/sync/changes?since=0&limit=10")
        .header("authorization", format!("Bearer {token}"))
        .await
        .assert_status(402);

    app.put("/api/v1/sync/playback")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "track_identity": "local-track-1",
            "position_ms": 5000,
            "queue_identities": ["local-track-1"],
            "device_label": "Android",
        }))
        .await
        .assert_status(402);

    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {mesh_token}"))
        .json(json!({
            "connection_type": "lan",
            "iroh_node_id": "a".repeat(64),
            "relay_url": "https://relay.example.test",
        }))
        .await
        .assert_status(402);

    app.post("/workspaces")
        .acting_as(&user)
        .json(json!({ "name": "Blocked Enc WS", "encrypted": true }))
        .await
        .assert_status(402);

    let free_ws = app
        .post("/workspaces")
        .acting_as(&user)
        .json(json!({ "name": "Solo WS" }))
        .await;
    free_ws.assert_created();
    let free_ws_id = free_ws.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/workspaces/{free_ws_id}/invitations"))
        .acting_as(&user)
        .json(json!({ "email": recipient.email, "role": "viewer" }))
        .await
        .assert_status(402);

    app.post("/api/v1/tts?metadata=true")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "text": "Should require Pro or credits" }))
        .await
        .assert_status(402);

    app.put("/account/consent-center/purposes/ai_processing")
        .acting_as(&user)
        .json(json!({ "granted": true, "policy_version": 1, "scope_json": { "mode": "per_task" } }))
        .await
        .assert_ok();

    app.post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&user)
        .json(json!({
            "name": "Blocked Free AI",
            "access_mode": "ai_per_task",
            "expires_in_days": 7,
        }))
        .await
        .assert_status(402);

    // Grant 2 AI credits on Free -> TTS consumes 1 (balance -> 1) and AI/MCP token creation unlocks.
    app.post(format!("/admin/users/{user_id}/entitlements"))
        .acting_as(&admin)
        .json(json!({
            "ai_credits_delta": 2,
            "reason": "credit pack test",
            "password": "password",
        }))
        .await
        .assert_ok();

    app.post("/api/v1/tts?metadata=true")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "text": "Unlocked via credit" }))
        .await
        .assert_ok();

    let after_tts = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    after_tts.assert_ok();
    assert_eq!(after_tts.json()["capabilities"]["ai_credits_balance"], 1);

    app.post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&user)
        .json(json!({
            "name": "Credit-unlocked AI Task",
            "access_mode": "ai_per_task",
            "expires_in_days": 7,
        }))
        .await
        .assert_created();

    // Privacy revocation remains free and ungated.
    app.post("/account/consent-center/revoke-all")
        .acting_as(&user)
        .await
        .assert_ok();

    // Upgrade to Plus/Pro -> unlocks Music Pro, Sharing Pro, Sync, WAN Relay, and AI without credits;
    // encrypted workspace still requires Workspaces tier (402).
    app.post(format!("/admin/users/{user_id}/entitlements"))
        .acting_as(&admin)
        .json(json!({
            "plan_tier": "plus_pro",
            "duration_days": 30,
            "reason": "pro test",
            "password": "password",
        }))
        .await
        .assert_ok();

    let pro_smart = app
        .post("/media/playlists")
        .acting_as(&user)
        .json(json!({ "name": "Pro Smart", "kind": "smart", "smart_rules": { "genre": "Rock" } }))
        .await;
    pro_smart.assert_created();
    let pro_smart_id = pro_smart.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/media/playlists/{pro_smart_id}/snapshots"))
        .acting_as(&user)
        .json(json!({ "label": "pro-snap" }))
        .await
        .assert_created();

    app.post("/sharing/links")
        .acting_as(&user)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "public",
            "password": "pro-password",
            "max_downloads": 5,
        }))
        .await
        .assert_created();

    app.post("/sharing/encrypted-grants")
        .acting_as(&user)
        .json(json!({
            "file_id": file_id,
            "recipient_user_id": recipient_id,
            "recipient_device_id": rec_dev_id,
            "recipient_fingerprint": rec_fp,
            "header_b64": header_b64,
            "wrapped_key_envelope": envelope,
        }))
        .await
        .assert_created();

    app.get("/api/v1/sync/changes?since=0&limit=10")
        .header("authorization", format!("Bearer {token}"))
        .await
        .assert_ok();

    app.put("/api/v1/sync/playback")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "track_identity": "local-track-1",
            "position_ms": 9000,
            "queue_identities": ["local-track-1"],
            "device_label": "Android",
        }))
        .await
        .assert_ok();

    app.post("/api/v1/mesh/heartbeat")
        .header("authorization", format!("Bearer {mesh_token}"))
        .json(json!({
            "connection_type": "lan",
            "iroh_node_id": "a".repeat(64),
            "relay_url": "https://relay.example.test",
        }))
        .await
        .assert_ok();

    app.post("/api/v1/tts?metadata=true")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "text": "Pro does not burn credits" }))
        .await
        .assert_ok();

    let after_pro_tts = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    after_pro_tts.assert_ok();
    assert_eq!(after_pro_tts.json()["capabilities"]["ai_credits_balance"], 1);

    app.post("/workspaces")
        .acting_as(&user)
        .json(json!({ "name": "Still Blocked Enc WS", "encrypted": true }))
        .await
        .assert_status(402);

    // Upgrade to Workspaces -> unlocks encrypted workspace creation and multi-seat invitations.
    app.post(format!("/admin/users/{user_id}/entitlements"))
        .acting_as(&admin)
        .json(json!({
            "plan_tier": "workspaces",
            "seat_count": 5,
            "duration_days": 30,
            "reason": "workspaces test",
            "password": "password",
        }))
        .await
        .assert_ok();

    let enc_ws = app
        .post("/workspaces")
        .acting_as(&user)
        .json(json!({ "name": "Encrypted Studio", "encrypted": true }))
        .await;
    enc_ws.assert_created();
    let enc_ws_id = enc_ws.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/workspaces/{enc_ws_id}/invitations"))
        .acting_as(&user)
        .json(json!({ "email": recipient.email, "role": "editor" }))
        .await
        .assert_created();

    Ok(())
}

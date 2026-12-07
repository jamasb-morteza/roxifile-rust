use app::domains::protection::dto::devices::{compute_device_proof_digest, encode_hex};
use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};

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

    let pub_key = format!("share-fixture-{owner}-{seq}");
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

#[laravel::test]
async fn share_links_audience_password_expiry_revocation_and_atomic_download_limits(
    app: Application,
) -> laravel::Result<()> {
    let owner_user = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let other = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let owner_id = i64::try_from(owner_user.id)?;

    let file_id = create_verified_file(owner_id, "shared-spec.pdf", 256, 1).await?;

    // Unverified recipient cannot receive a direct recipient share link.
    app.post("/sharing/links")
        .acting_as(&owner_user)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "recipient",
            "recipient_user_id": i64::try_from(unverified.id)?,
        }))
        .await
        .assert_status(422);

    // Public password-protected link with max_downloads = 1.
    let pub_create = app
        .post("/sharing/links")
        .acting_as(&owner_user)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "public",
            "password": "secret-pass",
            "max_downloads": 1,
            "expires_in_seconds": 3600,
        }))
        .await;
    pub_create.assert_created();
    let pub_token = pub_create.json()["token"].as_str().unwrap().to_owned();
    let pub_id: i64 = pub_create.json()["link"]["id"].as_str().unwrap().parse().unwrap();

    // Missing/wrong password returns 403.
    app.post(format!("/sharing/public/links/{pub_token}/access"))
        .json(json!({ "password": "wrong", "consume_download": false }))
        .await
        .assert_status(403);

    // Guest view without download works, count stays 0.
    app.post(format!("/sharing/public/links/{pub_token}/access"))
        .json(json!({ "password": "secret-pass", "consume_download": false }))
        .await
        .assert_ok()
        .assert_json_path("download_count", 0)
        .assert_json_path("downloaded", false);

    // First download succeeds atomically (count = 1).
    app.post(format!("/sharing/public/links/{pub_token}/access"))
        .json(json!({ "password": "secret-pass", "consume_download": true }))
        .await
        .assert_ok()
        .assert_json_path("download_count", 1)
        .assert_json_path("downloaded", true);

    // Second download hits limit -> 410 Gone.
    app.post(format!("/sharing/public/links/{pub_token}/access"))
        .json(json!({ "password": "secret-pass", "consume_download": true }))
        .await
        .assert_status(410);

    // Private link requires authentication; Recipient link restricts to verified recipient.
    let priv_create = app
        .post("/sharing/links")
        .acting_as(&owner_user)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "private",
        }))
        .await;
    priv_create.assert_created();
    let priv_token = priv_create.json()["token"].as_str().unwrap().to_owned();

    app.post(format!("/sharing/public/links/{priv_token}/access"))
        .json(json!({}))
        .await
        .assert_status(401);

    app.post(format!("/sharing/public/links/{priv_token}/access"))
        .acting_as(&other)
        .json(json!({}))
        .await
        .assert_ok();

    let rec_create = app
        .post("/sharing/links")
        .acting_as(&owner_user)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "recipient",
            "recipient_user_id": i64::try_from(recipient.id)?,
        }))
        .await;
    rec_create.assert_created();
    let rec_token = rec_create.json()["token"].as_str().unwrap().to_owned();
    let rec_id: i64 = rec_create.json()["link"]["id"].as_str().unwrap().parse().unwrap();

    // Shared by me vs Shared with me.
    app.get("/sharing/links")
        .acting_as(&owner_user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 3);
    app.get("/sharing/incoming")
        .acting_as(&recipient)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    // Other user blocked from recipient link (403); recipient allowed (200).
    app.post(format!("/sharing/public/links/{rec_token}/access"))
        .acting_as(&other)
        .json(json!({}))
        .await
        .assert_status(403);
    app.post(format!("/sharing/public/links/{rec_token}/access"))
        .acting_as(&recipient)
        .json(json!({}))
        .await
        .assert_ok();

    // Revocation invalidates recipient link and removes it from incoming list; foreign revoke fails (404).
    app.delete(format!("/sharing/links/{rec_id}"))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.delete(format!("/sharing/links/{rec_id}"))
        .acting_as(&owner_user)
        .await
        .assert_ok();
    app.post(format!("/sharing/public/links/{rec_token}/access"))
        .acting_as(&recipient)
        .json(json!({}))
        .await
        .assert_status(410);
    app.get("/sharing/incoming")
        .acting_as(&recipient)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    // Backdated expiration also fails closed (410).
    db::query!("UPDATE sharing_links SET expires_at = clock_timestamp() - interval '1 minute' WHERE id = {pub_id}")
        .update()
        .await?;
    app.post(format!("/sharing/public/links/{pub_token}/access"))
        .json(json!({ "password": "secret-pass" }))
        .await
        .assert_status(410);

    Ok(())
}

#[laravel::test]
async fn file_requests_password_quota_submission_limits_and_private_receipts(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    let req_resp = app
        .post("/sharing/requests")
        .acting_as(&owner)
        .json(json!({
            "name": "Tax receipts dropbox",
            "password": "drop-password",
            "max_submissions": 2,
            "max_total_bytes": 1000,
            "expires_in_seconds": 3600,
        }))
        .await;
    req_resp.assert_created();
    let token = req_resp.json()["token"].as_str().unwrap().to_owned();
    let req_id: i64 = req_resp.json()["request"]["id"].as_str().unwrap().parse().unwrap();

    // Wrong password fails with 403.
    app.post(format!("/sharing/public/requests/{token}/submit"))
        .json(json!({
            "filename": "doc1.pdf",
            "size_bytes": 400,
            "sha256": "a".repeat(64),
            "password": "bad",
        }))
        .await
        .assert_status(403);

    // Valid upload returns opaque private receipt token.
    let sub1 = app
        .post(format!("/sharing/public/requests/{token}/submit"))
        .json(json!({
            "filename": "doc1.pdf",
            "size_bytes": 600,
            "sha256": "a".repeat(64),
            "password": "drop-password",
        }))
        .await;
    sub1.assert_created();
    let receipt1 = sub1.json()["receipt_token"].as_str().unwrap().to_owned();
    assert!(receipt1.len() >= 16);

    // Over-quota upload fails with 507 without consuming submission count.
    app.post(format!("/sharing/public/requests/{token}/submit"))
        .json(json!({
            "filename": "too-large.pdf",
            "size_bytes": 500,
            "sha256": "b".repeat(64),
            "password": "drop-password",
        }))
        .await
        .assert_status(507);

    // Second within-quota upload succeeds (count hits 2).
    app.post(format!("/sharing/public/requests/{token}/submit"))
        .json(json!({
            "filename": "doc2.pdf",
            "size_bytes": 300,
            "sha256": "c".repeat(64),
            "password": "drop-password",
        }))
        .await
        .assert_created();

    // Third upload blocked by max_submissions -> 410.
    app.post(format!("/sharing/public/requests/{token}/submit"))
        .json(json!({
            "filename": "doc3.pdf",
            "size_bytes": 10,
            "sha256": "d".repeat(64),
            "password": "drop-password",
        }))
        .await
        .assert_status(410);

    // Owner sees tracked submissions; foreign user gets 404.
    app.get(format!("/sharing/requests/{req_id}/submissions"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(format!("/sharing/requests/{req_id}/submissions"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    // Revoking blocks further access/list expectations cleanly.
    app.delete(format!("/sharing/requests/{req_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get("/sharing/requests")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    Ok(())
}

#[laravel::test]
async fn save_shared_file_enforces_source_destination_ownership_and_quota(app: Application) -> laravel::Result<()> {
    let source_owner = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let src_owner_id = i64::try_from(source_owner.id)?;
    let recipient_id = i64::try_from(recipient.id)?;

    let file_id = create_verified_file(src_owner_id, "annual-report.pdf", 5000, 2).await?;

    // Recipient creates own folder; stranger creates foreign folder.
    let dest_dir = app
        .post("/directories")
        .acting_as(&recipient)
        .json(json!({ "name": "Saved Inbox", "parent_id": null }))
        .await;
    dest_dir.assert_created();
    let dest_dir_id: i64 = dest_dir.json()["id"].as_str().unwrap().parse().unwrap();

    let stranger_dir = app
        .post("/directories")
        .acting_as(&stranger)
        .json(json!({ "name": "Foreign", "parent_id": null }))
        .await;
    stranger_dir.assert_created();
    let stranger_dir_id: i64 = stranger_dir.json()["id"].as_str().unwrap().parse().unwrap();

    let share = app
        .post("/sharing/links")
        .acting_as(&source_owner)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "recipient",
            "recipient_user_id": recipient_id,
        }))
        .await;
    share.assert_created();
    let share_id: i64 = share.json()["link"]["id"].as_str().unwrap().parse().unwrap();

    // Non-recipient fails with 403.
    app.post(format!("/sharing/links/{share_id}/save"))
        .acting_as(&stranger)
        .json(json!({ "destination_directory_id": stranger_dir_id, "copied_name": "stolen.pdf" }))
        .await
        .assert_status(403);

    // Recipient saving into foreign folder fails with 404.
    app.post(format!("/sharing/links/{share_id}/save"))
        .acting_as(&recipient)
        .json(json!({ "destination_directory_id": stranger_dir_id, "copied_name": "copy.pdf" }))
        .await
        .assert_not_found();

    // Recipient quota below 5000 bytes fails with 507.
    db::query!(
        "INSERT INTO storage_quota_limits(user_id, limit_bytes) VALUES({recipient_id}, 1024)
         ON CONFLICT (user_id) DO UPDATE SET limit_bytes = 1024"
    )
    .insert()
    .await?;
    app.post(format!("/sharing/links/{share_id}/save"))
        .acting_as(&recipient)
        .json(json!({ "destination_directory_id": dest_dir_id, "copied_name": "copy.pdf" }))
        .await
        .assert_status(507);

    // Sufficient quota succeeds and preserves verified digest & ownership separation.
    db::query!("UPDATE storage_quota_limits SET limit_bytes = 100000 WHERE user_id = {recipient_id}")
        .update()
        .await?;
    let saved = app
        .post(format!("/sharing/links/{share_id}/save"))
        .acting_as(&recipient)
        .json(json!({ "destination_directory_id": dest_dir_id, "copied_name": "Annual Copy.pdf" }))
        .await;
    saved.assert_created();
    assert_eq!(saved.json()["source_owner_id"], src_owner_id.to_string());
    assert_eq!(saved.json()["size_bytes"], "5000");
    assert_eq!(saved.json()["expected_sha256"], "11".repeat(32));

    Ok(())
}

#[laravel::test]
async fn encrypted_sharing_grants_enforce_device_trust_replay_protection_and_revocation(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let recipient_id = i64::try_from(recipient.id)?;

    let file_id = create_verified_file(owner_id, "vault-doc.bin", 128, 3).await?;

    // Recipient registers and verifies sharing device.
    let (spki, fp) = synthetic_spki(77);
    let dev = app
        .post("/protection/devices")
        .acting_as(&recipient)
        .json(json!({ "name": "Recipient Key", "fingerprint": fp, "public_key_spki": spki }))
        .await;
    dev.assert_created();
    let dev_id: i64 = dev.json()["id"].as_str().unwrap().parse().unwrap();
    let nonce = dev.json()["challenge_nonce"].as_str().unwrap().to_owned();
    app.post(format!("/protection/devices/{dev_id}/verify"))
        .acting_as(&recipient)
        .json(json!({ "proof_digest": compute_device_proof_digest(recipient_id, &fp, &nonce) }))
        .await
        .assert_ok();

    let header_b64 = STANDARD.encode([9u8; 64]);
    let envelope = json!({
        "version": 1,
        "algorithm": "RSA-OAEP-256",
        "wrappedKey": STANDARD.encode([4u8; 384]),
    });

    // Without trusted-recipient pinning, encrypted grant creation fails (403).
    app.post("/sharing/encrypted-grants")
        .acting_as(&owner)
        .json(json!({
            "file_id": file_id,
            "recipient_user_id": recipient_id,
            "recipient_device_id": dev_id,
            "recipient_fingerprint": fp,
            "header_b64": header_b64,
            "wrapped_key_envelope": envelope,
        }))
        .await
        .assert_status(403);

    // Owner pins trusted recipient device.
    app.post("/protection/trusted-recipients")
        .acting_as(&owner)
        .json(json!({
            "recipient_user_id": recipient_id,
            "recipient_device_id": dev_id,
            "verified_fingerprint": fp,
        }))
        .await
        .assert_created();

    let created = app
        .post("/sharing/encrypted-grants")
        .acting_as(&owner)
        .json(json!({
            "file_id": file_id,
            "recipient_user_id": recipient_id,
            "recipient_device_id": dev_id,
            "recipient_fingerprint": fp,
            "header_b64": header_b64,
            "wrapped_key_envelope": envelope,
            "expires_in_seconds": 3600,
        }))
        .await;
    created.assert_created();
    let grant_id: i64 = created.json()["id"].as_str().unwrap().parse().unwrap();
    let first_nonce = created.json()["replay_nonce"].as_str().unwrap().to_owned();

    // Consuming rotates the replay nonce atomically.
    let consumed = app
        .post(format!("/sharing/encrypted-grants/{grant_id}/consume"))
        .acting_as(&recipient)
        .json(json!({ "replay_nonce": first_nonce }))
        .await;
    consumed.assert_ok();
    let second_nonce = consumed.json()["next_replay_nonce"].as_str().unwrap().to_owned();
    assert_ne!(first_nonce, second_nonce);

    // Replaying first nonce fails closed with 409.
    app.post(format!("/sharing/encrypted-grants/{grant_id}/consume"))
        .acting_as(&recipient)
        .json(json!({ "replay_nonce": first_nonce }))
        .await
        .assert_status(409);

    // Revoking immediately blocks consumption with 410 and hides from incoming grants.
    app.delete(format!("/sharing/encrypted-grants/{grant_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.post(format!("/sharing/encrypted-grants/{grant_id}/consume"))
        .acting_as(&recipient)
        .json(json!({ "replay_nonce": second_nonce }))
        .await
        .assert_status(410);
    app.get("/sharing/encrypted-grants")
        .acting_as(&recipient)
        .await
        .assert_ok()
        .assert_json_count_at("incoming", 0);

    Ok(())
}

#[laravel::test]
async fn sharing_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/sharing").await.assert_status(401);
    app.get("/sharing")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/sharing")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Sharing/Index");

    Ok(())
}

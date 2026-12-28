use app::domains::protection::dto::devices::{compute_device_proof_digest, encode_hex};
use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

fn synthetic_spki(seed: u8) -> (String, String) {
    let mut spki = vec![0x30u8; 390];
    spki[1] = seed;
    spki[389] = seed.wrapping_mul(3);
    let b64 = STANDARD.encode(&spki);
    let fp = encode_hex(&Sha256::digest(&spki));
    (b64, fp)
}

#[laravel::test]
async fn device_registration_proof_of_possession_rotation_and_revocation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;

    app.get("/protection/devices")
        .header("Accept", "application/json")
        .await
        .assert_status(401);

    let (spki1, fp1) = synthetic_spki(11);

    // Mismatched fingerprint fails closed with 422.
    app.post("/protection/devices")
        .acting_as(&user)
        .json(json!({
            "name": "Laptop",
            "fingerprint": "0".repeat(64),
            "public_key_spki": spki1,
        }))
        .await
        .assert_status(422);

    // PEM private key marker fails closed with 422.
    app.post("/protection/devices")
        .acting_as(&user)
        .json(json!({
            "name": "Bad Key",
            "fingerprint": fp1,
            "public_key_spki": format!("-----BEGIN PRIVATE KEY-----{}", "A".repeat(320)),
        }))
        .await
        .assert_status(422);

    let reg = app
        .post("/protection/devices")
        .acting_as(&user)
        .json(json!({
            "name": "Primary Laptop",
            "fingerprint": fp1,
            "public_key_spki": spki1,
        }))
        .await;
    reg.assert_created();
    let d1_id = reg.json()["id"].as_str().unwrap().to_owned();
    let nonce1 = reg.json()["challenge_nonce"].as_str().unwrap().to_owned();
    assert_eq!(reg.json()["status"], "pending_proof");

    // Wrong proof fails closed.
    app.post(format!("/protection/devices/{d1_id}/verify"))
        .acting_as(&user)
        .json(json!({ "proof_digest": "f".repeat(64) }))
        .await
        .assert_status(422);

    // Foreign user cannot verify another account's device.
    let valid_digest1 = compute_device_proof_digest(owner, &fp1, &nonce1);
    app.post(format!("/protection/devices/{d1_id}/verify"))
        .acting_as(&other)
        .json(json!({ "proof_digest": valid_digest1 }))
        .await
        .assert_not_found();

    // Valid proof promotes device to active and clears challenge_nonce.
    let verified = app
        .post(format!("/protection/devices/{d1_id}/verify"))
        .acting_as(&user)
        .json(json!({ "proof_digest": valid_digest1 }))
        .await;
    verified.assert_ok();
    assert_eq!(verified.json()["status"], "active");
    assert!(verified.json()["challenge_nonce"].is_null());

    // Rotate active device to a new keypair.
    let (spki2, fp2) = synthetic_spki(22);
    let rotated = app
        .post(format!("/protection/devices/{d1_id}/rotate"))
        .acting_as(&user)
        .json(json!({
            "name": "Replacement Workstation",
            "fingerprint": fp2,
            "public_key_spki": spki2,
        }))
        .await;
    rotated.assert_created();
    let d2_id = rotated.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(rotated.json()["status"], "pending_proof");
    assert_eq!(rotated.json()["rotated_from_device_id"], d1_id);

    // Confirm old device became rotated and new one is listed.
    let listed = app.get("/protection/devices").acting_as(&user).await;
    listed.assert_ok().assert_json_count_at("data", 2);
    let data = listed.json()["data"].as_array().unwrap().clone();
    assert_eq!(data[0]["id"], d2_id);
    assert_eq!(data[0]["status"], "pending_proof");
    assert_eq!(data[1]["id"], d1_id);
    assert_eq!(data[1]["status"], "rotated");

    // Revoke device 2; foreign user cannot revoke it.
    app.delete(format!("/protection/devices/{d2_id}"))
        .acting_as(&other)
        .await
        .assert_not_found();

    let revoked = app
        .delete(format!("/protection/devices/{d2_id}"))
        .acting_as(&user)
        .await;
    revoked.assert_ok();
    assert_eq!(revoked.json()["status"], "revoked");

    Ok(())
}

#[laravel::test]
async fn trusted_recipients_pin_exact_fingerprint_and_cascade_on_device_revocation(
    app: Application,
) -> laravel::Result<()> {
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;
    let bob_id = i64::try_from(bob.id)?;

    let (alice_spki, alice_fp) = synthetic_spki(31);
    let alice_reg = app
        .post("/protection/devices")
        .acting_as(&alice)
        .json(json!({
            "name": "Alice Phone",
            "fingerprint": alice_fp,
            "public_key_spki": alice_spki,
        }))
        .await;
    alice_reg.assert_created();
    let alice_dev_id: i64 = alice_reg.json()["id"].as_str().unwrap().parse().unwrap();
    let alice_nonce = alice_reg.json()["challenge_nonce"].as_str().unwrap().to_owned();
    app.post(format!("/protection/devices/{alice_dev_id}/verify"))
        .acting_as(&alice)
        .json(json!({ "proof_digest": compute_device_proof_digest(alice_id, &alice_fp, &alice_nonce) }))
        .await
        .assert_ok();

    let (bob_spki, bob_fp) = synthetic_spki(44);
    let bob_reg = app
        .post("/protection/devices")
        .acting_as(&bob)
        .json(json!({
            "name": "Bob Tablet",
            "fingerprint": bob_fp,
            "public_key_spki": bob_spki,
        }))
        .await;
    bob_reg.assert_created();
    let bob_dev_id: i64 = bob_reg.json()["id"].as_str().unwrap().parse().unwrap();
    let bob_nonce = bob_reg.json()["challenge_nonce"].as_str().unwrap().to_owned();

    // Cannot trust unverified pending_proof device.
    app.post("/protection/trusted-recipients")
        .acting_as(&alice)
        .json(json!({
            "recipient_user_id": bob_id,
            "recipient_device_id": bob_dev_id,
            "verified_fingerprint": bob_fp,
        }))
        .await
        .assert_status(409);

    // Bob verifies his device.
    app.post(format!("/protection/devices/{bob_dev_id}/verify"))
        .acting_as(&bob)
        .json(json!({ "proof_digest": compute_device_proof_digest(bob_id, &bob_fp, &bob_nonce) }))
        .await
        .assert_ok();

    // Self-trust fails with 422.
    app.post("/protection/trusted-recipients")
        .acting_as(&alice)
        .json(json!({
            "recipient_user_id": alice_id,
            "recipient_device_id": alice_dev_id,
            "verified_fingerprint": alice_fp,
        }))
        .await
        .assert_status(422);

    // Wrong pinned fingerprint fails with 409.
    app.post("/protection/trusted-recipients")
        .acting_as(&alice)
        .json(json!({
            "recipient_user_id": bob_id,
            "recipient_device_id": bob_dev_id,
            "verified_fingerprint": "a".repeat(64),
        }))
        .await
        .assert_status(409);

    // Valid trust succeeds.
    let trust = app
        .post("/protection/trusted-recipients")
        .acting_as(&alice)
        .json(json!({
            "recipient_user_id": bob_id,
            "recipient_device_id": bob_dev_id,
            "verified_fingerprint": bob_fp,
            "label": "Bob verified device",
        }))
        .await;
    trust.assert_created();
    assert_eq!(trust.json()["public_key_spki"], bob_spki);
    let trust_id = trust.json()["id"].as_str().unwrap().to_owned();

    app.get("/protection/trusted-recipients")
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.verified_fingerprint", &bob_fp)
        .assert_json_path("data.0.public_key_spki", &bob_spki);

    // Bob revokes his device -> Alice's active trusted list drops to 0.
    app.delete(format!("/protection/devices/{bob_dev_id}"))
        .acting_as(&bob)
        .await
        .assert_ok();

    app.get("/protection/trusted-recipients")
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    // Revoking already cascade-revoked entry returns 404.
    app.delete(format!("/protection/trusted-recipients/{trust_id}"))
        .acting_as(&alice)
        .await
        .assert_not_found();

    Ok(())
}

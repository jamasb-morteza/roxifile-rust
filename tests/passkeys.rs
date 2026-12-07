use app::models::User;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::{Application, db, testing::prelude::*};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::json;
use sha2::{Digest, Sha256};

fn build_auth_data(sign_count: u32) -> Vec<u8> {
    let mut auth_data = vec![0u8; 37];
    auth_data[32] = 0x05; // UP + UV
    auth_data[33..37].copy_from_slice(&sign_count.to_be_bytes());
    auth_data
}

#[laravel::test]
async fn webauthn_passkey_registration_authentication_replay_and_counter_rollback_work(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Unauthenticated passkey inventory fails closed.
    app.get("/account/passkeys").await.assert_status(401);

    // Wrong current password rejects registration challenge creation -> 403.
    app.post("/account/passkeys/register/options")
        .acting_as(&user)
        .json(json!({ "current_password": "wrong" }))
        .await
        .assert_status(403);

    // Valid password issues registration options with Base64URL challenge.
    let reg_opts = app
        .post("/account/passkeys/register/options")
        .acting_as(&user)
        .json(json!({ "current_password": "password" }))
        .await;
    reg_opts.assert_created();
    let reg_challenge = reg_opts.json()["challenge"].as_str().unwrap().to_owned();

    // Generate real ECDSA P-256 keypair simulating hardware / platform passkey.
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let pub_b64 = URL_SAFE_NO_PAD.encode(key_pair.public_key().as_ref());
    let credential_id = URL_SAFE_NO_PAD.encode(b"passkey-cred-id-001");

    let reg_client_data = json!({
        "type": "webauthn.create",
        "challenge": reg_challenge,
        "origin": "http://localhost:8000"
    })
    .to_string();
    let registered = app
        .post("/account/passkeys/register")
        .acting_as(&user)
        .json(json!({
            "label": "Linux NitroKey",
            "challenge": reg_challenge,
            "credential_id": credential_id,
            "public_key_spki_b64": pub_b64,
            "client_data_b64": URL_SAFE_NO_PAD.encode(reg_client_data.as_bytes()),
            "transports": ["usb"]
        }))
        .await;
    registered.assert_created();
    let passkey_id = registered.json()["data"]["id"].as_str().unwrap().to_owned();

    // Sign-in assertion options return challenge + registered allow_credentials.
    let auth_opts = app
        .post("/auth/passkey/options")
        .json(json!({ "email": user.email }))
        .await;
    auth_opts.assert_ok();
    let auth_challenge = auth_opts.json()["challenge"].as_str().unwrap().to_owned();
    assert_eq!(
        auth_opts.json()["allow_credentials"][0]["id"].as_str(),
        Some(credential_id.as_str())
    );

    let auth_client_data = json!({
        "type": "webauthn.get",
        "challenge": auth_challenge,
        "origin": "http://localhost:8000"
    })
    .to_string();
    let auth_data = build_auth_data(10);
    let mut signed = auth_data.clone();
    signed.extend_from_slice(&Sha256::digest(auth_client_data.as_bytes()));
    let sig = key_pair.sign(&rng, &signed).unwrap();

    // Tampered signature must fail -> 403.
    let mut bad_sig = sig.as_ref().to_vec();
    bad_sig[0] ^= 0xff;
    let bad_opts = app
        .post("/auth/passkey/options")
        .json(json!({ "email": user.email }))
        .await;
    let bad_ch = bad_opts.json()["challenge"].as_str().unwrap().to_owned();
    let bad_client = json!({
        "type": "webauthn.get",
        "challenge": bad_ch,
        "origin": "http://localhost:8000"
    })
    .to_string();
    let mut bad_signed = auth_data.clone();
    bad_signed.extend_from_slice(&Sha256::digest(bad_client.as_bytes()));
    let bad_real_sig = key_pair.sign(&rng, &bad_signed).unwrap();
    let mut corrupted = bad_real_sig.as_ref().to_vec();
    if let Some(last) = corrupted.last_mut() {
        *last ^= 0x55;
    }
    app.post("/auth/passkey/verify")
        .json(json!({
            "challenge": bad_ch,
            "credential_id": credential_id,
            "client_data_b64": URL_SAFE_NO_PAD.encode(bad_client.as_bytes()),
            "authenticator_data_b64": URL_SAFE_NO_PAD.encode(&auth_data),
            "signature_b64": URL_SAFE_NO_PAD.encode(&corrupted),
        }))
        .await
        .assert_status(403);

    // Valid signature authenticates the user and logs them in.
    let verified = app
        .post("/auth/passkey/verify")
        .json(json!({
            "challenge": auth_challenge,
            "credential_id": credential_id,
            "client_data_b64": URL_SAFE_NO_PAD.encode(auth_client_data.as_bytes()),
            "authenticator_data_b64": URL_SAFE_NO_PAD.encode(&auth_data),
            "signature_b64": URL_SAFE_NO_PAD.encode(sig.as_ref()),
        }))
        .await;
    verified.assert_ok().assert_authenticated_as(&user);
    assert_eq!(verified.json()["authenticated"].as_bool(), Some(true));

    // Replaying the consumed challenge fails closed -> 403.
    app.post("/auth/passkey/verify")
        .json(json!({
            "challenge": auth_challenge,
            "credential_id": credential_id,
            "client_data_b64": URL_SAFE_NO_PAD.encode(auth_client_data.as_bytes()),
            "authenticator_data_b64": URL_SAFE_NO_PAD.encode(&auth_data),
            "signature_b64": URL_SAFE_NO_PAD.encode(sig.as_ref()),
        }))
        .await
        .assert_status(403);

    // Log back out and verify sign_count rollback (<= 10) is rejected.
    app.post("/logout")
        .with_cookies_from(&verified)
        .await
        .assert_redirect()
        .assert_guest();
    let rollback_opts = app
        .post("/auth/passkey/options")
        .json(json!({ "email": user.email }))
        .await;
    let rollback_ch = rollback_opts.json()["challenge"].as_str().unwrap().to_owned();
    let rollback_client = json!({
        "type": "webauthn.get",
        "challenge": rollback_ch,
        "origin": "http://localhost:8000"
    })
    .to_string();
    let rollback_auth = build_auth_data(5);
    let mut rollback_signed = rollback_auth.clone();
    rollback_signed.extend_from_slice(&Sha256::digest(rollback_client.as_bytes()));
    let rollback_sig = key_pair.sign(&rng, &rollback_signed).unwrap();
    app.post("/auth/passkey/verify")
        .json(json!({
            "challenge": rollback_ch,
            "credential_id": credential_id,
            "client_data_b64": URL_SAFE_NO_PAD.encode(rollback_client.as_bytes()),
            "authenticator_data_b64": URL_SAFE_NO_PAD.encode(&rollback_auth),
            "signature_b64": URL_SAFE_NO_PAD.encode(rollback_sig.as_ref()),
        }))
        .await
        .assert_status(403);

    // Suspended user cannot authenticate even with valid passkey assertion.
    let uid = i64::try_from(user.id)?;
    db::query!("UPDATE users SET suspended_at = clock_timestamp() WHERE id = {uid}")
        .update()
        .await?;
    let susp_opts = app.post("/auth/passkey/options").json(json!({})).await;
    let susp_ch = susp_opts.json()["challenge"].as_str().unwrap().to_owned();
    let susp_client = json!({
        "type": "webauthn.get",
        "challenge": susp_ch,
        "origin": "http://localhost:8000"
    })
    .to_string();
    let susp_auth = build_auth_data(11);
    let mut susp_signed = susp_auth.clone();
    susp_signed.extend_from_slice(&Sha256::digest(susp_client.as_bytes()));
    let susp_sig = key_pair.sign(&rng, &susp_signed).unwrap();
    app.post("/auth/passkey/verify")
        .json(json!({
            "challenge": susp_ch,
            "credential_id": credential_id,
            "client_data_b64": URL_SAFE_NO_PAD.encode(susp_client.as_bytes()),
            "authenticator_data_b64": URL_SAFE_NO_PAD.encode(&susp_auth),
            "signature_b64": URL_SAFE_NO_PAD.encode(susp_sig.as_ref()),
        }))
        .await
        .assert_status(403);

    // Unsuspend and delete passkey with password confirmation.
    db::query!("UPDATE users SET suspended_at = NULL WHERE id = {uid}")
        .update()
        .await?;
    app.delete(format!("/account/passkeys/{passkey_id}"))
        .acting_as(&user)
        .json(json!({ "current_password": "password" }))
        .await
        .assert_ok();

    Ok(())
}

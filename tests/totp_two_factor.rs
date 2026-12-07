use app::domains::identity::totp::{base32_decode, compute_totp_code};
use app::models::User;
use laravel::{Application, testing::prelude::*};
use serde_json::json;

fn now_totp(secret_base32: &str) -> String {
    let secret = base32_decode(secret_base32).expect("valid base32 secret");
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    compute_totp_code(&secret, now_secs.div_euclid(30))
}

#[laravel::test]
async fn totp_two_factor_setup_confirm_replay_protection_recovery_and_disable_work(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Unauthenticated status check fails closed.
    app.get("/account/two-factor").await.assert_status(401);

    let initial = app.get("/account/two-factor").acting_as(&user).await;
    initial.assert_ok();
    assert_eq!(initial.json()["enabled"].as_bool(), Some(false));

    // Wrong current password refuses enrollment setup.
    app.post("/account/two-factor/setup")
        .acting_as(&user)
        .json(json!({ "current_password": "wrong-password" }))
        .await
        .assert_status(403);

    // Setup returns Base32 secret and otpauth URI while staying pending until confirmed.
    let setup = app
        .post("/account/two-factor/setup")
        .acting_as(&user)
        .json(json!({ "current_password": "password" }))
        .await;
    setup.assert_created();
    let secret = setup.json()["secret_base32"].as_str().unwrap().to_owned();
    let uri = setup.json()["otpauth_uri"].as_str().unwrap().to_owned();
    assert!(uri.starts_with("otpauth://totp/"));
    assert!(uri.contains(&secret));

    // Invalid code refuses confirmation.
    app.post("/account/two-factor/confirm")
        .acting_as(&user)
        .json(json!({ "code": "000000" }))
        .await
        .assert_status(422);

    // Valid TOTP code confirms enrollment and issues 8 recovery codes once.
    let valid_code = now_totp(&secret);
    let confirmed = app
        .post("/account/two-factor/confirm")
        .acting_as(&user)
        .json(json!({ "code": valid_code }))
        .await;
    confirmed.assert_ok();
    assert_eq!(confirmed.json()["enabled"].as_bool(), Some(true));
    let recovery_codes: Vec<String> = confirmed.json()["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(recovery_codes.len(), 8);

    // Replaying the same TOTP code within the same 30s step fails closed.
    app.post("/account/two-factor/verify")
        .acting_as(&user)
        .json(json!({ "code": valid_code }))
        .await
        .assert_status(422);

    // Single-use recovery code verifies cleanly once and decrements remaining count.
    let rec_code = &recovery_codes[0];
    let rec_verify = app
        .post("/account/two-factor/verify")
        .acting_as(&user)
        .json(json!({ "code": rec_code }))
        .await;
    rec_verify.assert_ok();
    assert_eq!(rec_verify.json()["verified"].as_bool(), Some(true));
    assert_eq!(rec_verify.json()["method"].as_str(), Some("recovery"));
    assert_eq!(rec_verify.json()["recovery_codes_remaining"].as_i64(), Some(7));

    // Same recovery code cannot be replayed -> 422.
    app.post("/account/two-factor/verify")
        .acting_as(&user)
        .json(json!({ "code": rec_code }))
        .await
        .assert_status(422);

    // Password login requires a valid TOTP/recovery code while 2FA is active.
    app.post("/login")
        .json(json!({ "email": user.email, "password": "password" }))
        .await
        .assert_status(422)
        .assert_guest();
    app.post("/login")
        .json(json!({ "email": user.email, "password": "password", "totp_code": "000000" }))
        .await
        .assert_status(422)
        .assert_guest();
    app.post("/login")
        .json(json!({ "email": user.email, "password": "password", "totp_code": recovery_codes[2] }))
        .await
        .assert_redirect_to("/files")
        .assert_authenticated_as(&user);
    // Consumed recovery code cannot be replayed on subsequent login.
    app.post("/login")
        .json(json!({ "email": user.email, "password": "password", "totp_code": recovery_codes[2] }))
        .await
        .assert_status(422)
        .assert_guest();

    // Disabling requires both valid password and second recovery/TOTP code.
    app.delete("/account/two-factor")
        .acting_as(&user)
        .json(json!({ "current_password": "wrong", "code": recovery_codes[1] }))
        .await
        .assert_status(403);

    let disabled = app
        .delete("/account/two-factor")
        .acting_as(&user)
        .json(json!({ "current_password": "password", "code": recovery_codes[1] }))
        .await;
    disabled.assert_ok();
    assert_eq!(disabled.json()["enabled"].as_bool(), Some(false));

    Ok(())
}

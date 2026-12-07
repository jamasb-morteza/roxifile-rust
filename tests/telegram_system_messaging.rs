use app::domains::identity::system_messaging;
use app::models::User;
use laravel::{Application, db, testing::prelude::*};
use serde_json::json;

fn admin_messaging_app_without_bot() -> Application {
    app::testing::configure()
        .with_envs([
            ("TELEGRAM_LOGIN_BOT_USERNAME", ""),
            ("TELEGRAM_LOGIN_BOT_TOKEN", ""),
            ("TELEGRAM_SYSTEM_MESSAGING_TRANSPORT", "auto"),
            ("TELEGRAM_ADMIN_SESSION_ID", "0"),
        ])
        .create()
}

fn extract_six_digit_code(message: &str) -> String {
    message
        .split(|c: char| !c.is_ascii_digit())
        .find(|token| token.len() == 6)
        .expect("6-digit verification code in message")
        .to_owned()
}

#[laravel::test(app = admin_messaging_app_without_bot)]
async fn admin_can_configure_administration_telegram_account_and_send_otp_without_bot(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let ordinary = User::factory().create().await?;

    let admin_id = i64::try_from(admin.id)?;
    let ordinary_id = i64::try_from(ordinary.id)?;

    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;

    // Create one authorized admin Telegram session, one pending admin session, and one ordinary user's authorized session.
    let authorized_admin_sid = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, state, telegram_account_id, encrypted_snapshot)
         VALUES ({admin_id}, 'personal', 'authorized', 900111222, 'test-snapshot-admin')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    let pending_admin_sid = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, state)
         VALUES ({admin_id}, 'personal', 'pending')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    let ordinary_sid = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, state, telegram_account_id, encrypted_snapshot)
         VALUES ({ordinary_id}, 'personal', 'authorized', 800111222, 'test-snapshot-ordinary')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    // Link ordinary user's Telegram username/ID for login.
    db::query!(
        "INSERT INTO account_telegram_identities (telegram_user_id, user_id, username, first_name)
         VALUES (77001122, {ordinary_id}, 'roxi_client', 'Client')"
    )
    .insert()
    .await?;

    // Initially no bot & no admin session selected -> disabled & OTP not enabled.
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("telegram_bot_username", serde_json::Value::Null)
        .equals("telegram_code_enabled", false);

    app.post("/auth/telegram/code/request")
        .json(json!({ "identifier": "@roxi_client" }))
        .await
        .assert_status(503);

    // Non-admin cannot change Telegram messaging config -> 403.
    app.patch("/admin/telegram-messaging")
        .acting_as(&ordinary)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": authorized_admin_sid.to_string(),
            "password": "password",
        }))
        .await
        .assert_status(403);

    // Wrong admin password -> 403.
    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": authorized_admin_sid.to_string(),
            "password": "wrong-password",
        }))
        .await
        .assert_status(403);

    // Pending or non-admin session is rejected with 422.
    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": pending_admin_sid.to_string(),
            "password": "password",
        }))
        .await
        .assert_status(422);

    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": ordinary_sid.to_string(),
            "password": "password",
        }))
        .await
        .assert_status(422);

    // Selecting 'bot' when bot credentials are not configured -> 422.
    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "bot",
            "password": "password",
        }))
        .await
        .assert_status(422);

    // Selecting 'admin_account' with authorized admin session succeeds!
    let updated = app
        .patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": authorized_admin_sid.to_string(),
            "password": "password",
        }))
        .await;
    updated.assert_ok();
    assert_eq!(
        updated.json()["telegram_messaging"]["transport"].as_str(),
        Some("admin_account")
    );
    assert_eq!(
        updated.json()["telegram_messaging"]["admin_telegram_session_id"].as_str(),
        Some(authorized_admin_sid.to_string().as_str())
    );
    assert_eq!(
        updated.json()["telegram_messaging"]["effective_ready"].as_bool(),
        Some(true)
    );

    // Audit log records configuration change.
    app.assert_database_has(
        "account_security_audit_logs",
        json!({ "event_type": "telegram_messaging_updated", "actor_user_id": admin_id }),
    )
    .await;

    // Dashboard exposes telegram_messaging settings to the verified admin.
    app.get("/admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Admin/Dashboard")
        .equals("telegram_messaging.transport", "admin_account")
        .equals("telegram_messaging.effective_ready", true);

    // Login page now advertises OTP availability without needing any Bot username!
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("telegram_bot_username", serde_json::Value::Null)
        .equals("telegram_code_enabled", true);

    // Request OTP code: enqueued in telegram_system_messages for admin_account direct DM delivery.
    app.post("/auth/telegram/code/request")
        .json(json!({ "identifier": "@roxi_client" }))
        .await
        .assert_redirect();

    app.assert_database_has(
        "telegram_system_messages",
        json!({
            "user_id": ordinary_id,
            "recipient_telegram_user_id": 77001122,
            "recipient_username": "roxi_client",
            "transport": "admin_account",
            "purpose": "login_otp",
            "status": "queued",
            "admin_telegram_session_id": authorized_admin_sid,
        }),
    )
    .await;

    // Admin can also enqueue a direct system notice test message.
    let test_msg = app
        .post("/admin/telegram-messaging/test")
        .acting_as(&admin)
        .json(json!({ "recipient": "@roxi_client", "message": "System notice test" }))
        .await;
    test_msg.assert_ok();

    // Drain queued messages via simulated MTProto worker callback.
    let mut delivered: Vec<(Option<i64>, Option<String>, String)> = Vec::new();
    let (sent_count, failed_count) = system_messaging::drain_admin_messages_with(10, |msg| {
        let entry = (
            msg.recipient_telegram_user_id,
            msg.recipient_username.clone(),
            msg.body.clone(),
        );
        delivered.push(entry);
        async { Ok(()) }
    })
    .await?;

    assert_eq!(sent_count, 2);
    assert_eq!(failed_count, 0);
    assert_eq!(delivered.len(), 2);

    let otp_code = extract_six_digit_code(&delivered[0].2);
    app.post("/auth/telegram/code/verify")
        .json(json!({ "identifier": "@roxi_client", "code": otp_code }))
        .await
        .assert_redirect_to("/files")
        .assert_authenticated_as(&ordinary);

    // Switching back to disabled disables OTP login cleanly.
    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "disabled",
            "password": "password",
        }))
        .await
        .assert_ok();

    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("telegram_code_enabled", false);

    app.post("/auth/telegram/code/request")
        .json(json!({ "identifier": "@roxi_client" }))
        .await
        .assert_status(503);

    Ok(())
}

#[laravel::test(app = admin_messaging_app_without_bot)]
async fn botless_telegram_link_otp_and_password_recovery_work_end_to_end(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    let admin_id = i64::try_from(admin.id)?;
    let user_id = i64::try_from(user.id)?;

    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;
    let admin_sid = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, state, telegram_account_id, encrypted_snapshot)
         VALUES ({admin_id}, 'personal', 'authorized', 900222333, 'test-snapshot-admin-2')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": admin_sid.to_string(),
            "password": "password",
        }))
        .await
        .assert_ok();

    // User without a linked Telegram account sees OTP linking available in /account.
    app.get("/account")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("telegram_code_enabled", true)
        .equals("telegram_identity", serde_json::Value::Null);

    // Request link verification code for @botless_handle (no numeric Telegram ID needed).
    app.post("/account/telegram/link-code/request")
        .acting_as(&user)
        .json(json!({ "recipient": "@Botless_Handle" }))
        .await
        .assert_redirect();

    let mut sent_messages = Vec::new();
    let (sent, failed) = system_messaging::drain_admin_messages_with(10, |msg| {
        sent_messages.push((msg.recipient_username.clone(), msg.body.clone()));
        async { Ok(()) }
    })
    .await?;
    assert_eq!((sent, failed), (1, 0));
    assert_eq!(sent_messages[0].0.as_deref(), Some("Botless_Handle"));

    let link_code = extract_six_digit_code(&sent_messages[0].1);

    // Verify link code -> binds username directly to user.
    app.post("/account/telegram/link-code/verify")
        .acting_as(&user)
        .json(json!({ "recipient": "@Botless_Handle", "code": link_code }))
        .await
        .assert_redirect();

    app.assert_database_has(
        "account_telegram_identities",
        json!({ "user_id": user_id, "username": "Botless_Handle" }),
    )
    .await;

    // Another user cannot request linking the same @username -> 409.
    app.post("/account/telegram/link-code/request")
        .acting_as(&stranger)
        .json(json!({ "recipient": "@botless_handle" }))
        .await
        .assert_status(409);

    // /account reflects the linked Telegram username even when telegram_user_id is null.
    app.get("/account")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("telegram_identity.telegram_user_id", serde_json::Value::Null)
        .equals("telegram_identity.username", "Botless_Handle");

    // Password recovery page exposes telegram_code_enabled = true.
    app.get("/forgot-password")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("mode", "forgot")
        .equals("telegram_code_enabled", true);

    // Request password recovery code via Telegram.
    app.post("/auth/telegram/recovery/request")
        .json(json!({ "identifier": "@botless_handle" }))
        .await
        .assert_redirect();

    sent_messages.clear();
    let (sent_rec, failed_rec) = system_messaging::drain_admin_messages_with(10, |msg| {
        sent_messages.push((msg.recipient_username.clone(), msg.body.clone()));
        async { Ok(()) }
    })
    .await?;
    assert_eq!((sent_rec, failed_rec), (1, 0));
    let recovery_code = extract_six_digit_code(&sent_messages[0].1);

    // Reset password using Telegram recovery code.
    app.post("/auth/telegram/recovery/reset")
        .json(json!({
            "identifier": "@botless_handle",
            "code": recovery_code,
            "password": "new-strong-password-123",
            "password_confirmation": "new-strong-password-123",
        }))
        .await
        .assert_redirect_to("/login");

    // Replay of recovery code is rejected -> 403.
    app.post("/auth/telegram/recovery/reset")
        .json(json!({
            "identifier": "@botless_handle",
            "code": recovery_code,
            "password": "another-password-123",
            "password_confirmation": "another-password-123",
        }))
        .await
        .assert_status(403);

    // Old password no longer works; new password authenticates cleanly.
    app.post("/login")
        .json(json!({ "email": user.email, "password": "password" }))
        .await
        .assert_status(422)
        .assert_guest();
    app.post("/login")
        .json(json!({ "email": user.email, "password": "new-strong-password-123" }))
        .await
        .assert_redirect_to("/files")
        .assert_authenticated_as(&user);

    Ok(())
}

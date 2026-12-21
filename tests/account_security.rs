use app::{
    domains::telegram::registry::{self, ConnectionKind},
    models::{User, UserPolicy},
};
use laravel::auth::{ResetPasswordEmail, VerificationEmail};
use laravel::{db, mail, testing::prelude::*};
use serde_json::{Value, json};

const PASSWORD: &str = "Synthetic-password-42!";
const NEW_PASSWORD: &str = "Replacement-password-42!";

fn database_session_app() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

#[laravel::test]
async fn registration_cannot_assign_admin_and_can_log_out(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let response = app
        .post("/register")
        .json(json!({
            "name":"Synthetic User", "email":"SYNTHETIC@example.test",
            "password":PASSWORD,"password_confirmation":PASSWORD,"is_admin":true
        }))
        .await;
    response.assert_redirect_to("/verify-account").assert_authenticated();
    let user = User::query()
        .filter(User::email.eq("synthetic@example.test"))
        .first_or_fail()
        .await?;
    app.assert_database_count("account_administrators", 0).await;
    assert!(user.email_verified_at.is_none());
    assert_eq!(mail.queued::<VerificationEmail>().len(), 1);
    app.post("/logout")
        .with_cookies_from(&response)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    Ok(())
}

#[laravel::test]
async fn login_and_password_confirmed_session_revocation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    first.assert_redirect_to("/files").assert_authenticated_as(&user);
    let second = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    second.assert_authenticated_as(&user);
    app.post("/account/revoke-other-sessions")
        .with_cookies_from(&second)
        .json(json!({"password":"wrong"}))
        .await
        .assert_status(422);
    let revoked = app
        .post("/account/revoke-other-sessions")
        .with_cookies_from(&second)
        .form([("password", "password")])
        .await;
    revoked.assert_redirect().assert_authenticated_as(&user);
    app.get("/account")
        .with_cookies_from(&first)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    app.get("/account").with_cookies_from(&revoked).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn password_change_requires_current_proof_and_invalidates_other_sessions(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    let second = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    let confirmed = app
        .post("/account/confirm-password")
        .with_cookies_from(&second)
        .form([("password", "password")])
        .await;
    confirmed.assert_redirect();
    app.put("/account/password")
        .with_cookies_from(&confirmed)
        .json(json!({"current_password":"wrong","password":NEW_PASSWORD,"password_confirmation":NEW_PASSWORD}))
        .await
        .assert_status(422);
    app.put("/account/password")
        .with_cookies_from(&confirmed)
        .json(json!({"current_password":"password","password":NEW_PASSWORD,"password_confirmation":"different"}))
        .await
        .assert_status(422);
    let unchanged = User::find_or_fail(user.id).await?;
    assert_eq!(unchanged.password.as_str(), user.password.as_str());
    let changed = app
        .put("/account/password")
        .with_cookies_from(&confirmed)
        .form([
            ("current_password", "password"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await;
    changed.assert_redirect().assert_authenticated_as(&user);
    app.get("/account")
        .with_cookies_from(&first)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    app.get("/account").with_cookies_from(&changed).await.assert_ok();
    app.get("/account/confirmation")
        .with_cookies_from(&changed)
        .await
        .assert_status(403);
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", NEW_PASSWORD)])
        .await
        .assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn account_access_and_cross_site_mutation_are_denied(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    app.get("/account")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("session_inventory_supported", false)
        .has_count("sessions", 0);
    app.get("/account")
        .header("accept", "application/json")
        .await
        .assert_status(401);
    app.post("/logout")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .header("accept", "application/json")
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");
    app.patch("/account/profile")
        .acting_as(&user)
        .json(json!({"name":"New Name","id":other.id,"is_admin":true}))
        .await
        .assert_redirect();
    let updated = User::find_or_fail(user.id).await?;
    assert_eq!(updated.name, "New Name");
    app.assert_database_count("account_administrators", 0).await;
    assert_eq!(User::find_or_fail(other.id).await?.name, other.name);
    assert!(!UserPolicy::administer(&updated, &other).await?);
    assert!(!UserPolicy::view(&updated, &other));
    assert!(UserPolicy::view(&updated, &updated));
    Ok(())
}

#[laravel::test]
async fn login_is_rate_limited(app: Application) {
    for _ in 0..5 {
        app.post("/login")
            .json(json!({"email":"missing@example.test","password":"wrong"}))
            .await
            .assert_status(422);
    }
    app.post("/login")
        .json(json!({"email":"missing@example.test","password":"wrong"}))
        .await
        .assert_status(429);
}

#[laravel::test]
async fn signed_verification_is_bound_to_the_recipient(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let other = User::factory().unverified().create().await?;
    app.post("/verify-account").acting_as(&user).await.assert_redirect();
    let emails = mail.queued::<VerificationEmail>();
    let link = &emails[0].mailable().url;
    app.get(link).acting_as(&other).await.assert_status(403);
    app.get(link).acting_as(&user).await.assert_redirect_to("/files");
    assert!(User::find_or_fail(user.id).await?.email_verified_at.is_some());
    assert!(User::find_or_fail(other.id).await?.email_verified_at.is_none());
    Ok(())
}

#[laravel::test]
async fn expired_password_reset_cannot_change_credentials(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect();
    let emails = mail.queued::<ResetPasswordEmail>();
    let token = &emails[0].mailable().token;
    app.travel(61.minutes());
    app.post("/reset-password")
        .json(json!({"token":token,"email":user.email,"password":NEW_PASSWORD,"password_confirmation":NEW_PASSWORD}))
        .await
        .assert_status(422);
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn administrator_membership_is_explicit_and_verification_is_required(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let ordinary = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let id = i64::try_from(admin.id).unwrap();
    let unverified_id = i64::try_from(unverified.id).unwrap();
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({id}),({unverified_id})")
        .insert()
        .await?;
    assert!(UserPolicy::administer(&admin, &ordinary).await?);
    assert!(!UserPolicy::administer(&admin, &admin).await?);
    assert!(!UserPolicy::administer(&ordinary, &admin).await?);
    assert!(!UserPolicy::administer(&unverified, &ordinary).await?);
    let response = app.get("/account").acting_as(&ordinary).await;
    response.assert_ok();
    Ok(())
}

#[laravel::test]
async fn password_confirmation_is_bound_to_session_and_expires(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    let other_login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    app.get("/account/confirmation")
        .with_cookies_from(&login)
        .await
        .assert_status(403);
    app.post("/account/confirm-password")
        .with_cookies_from(&login)
        .json(json!({"password":"wrong"}))
        .await
        .assert_status(422);
    let confirmed = app
        .post("/account/confirm-password")
        .with_cookies_from(&login)
        .form([("password", "password")])
        .await;
    confirmed.assert_redirect();
    app.get("/account/confirmation")
        .with_cookies_from(&confirmed)
        .await
        .assert_status(204);
    app.get("/account/confirmation")
        .with_cookies_from(&other_login)
        .await
        .assert_status(403);
    app.travel(5.minutes());
    app.get("/account/confirmation")
        .with_cookies_from(&confirmed)
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn browser_redirects_and_protocol_unauthorized_status_are_distinct(app: Application) {
    app.get("/files")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");
    app.get("/files").await.assert_status(401);
    app.get("/directories").await.assert_status(401);
    app.post("/tus")
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await
        .assert_status(401);
    app.post("/tus")
        .header("accept", "text/html")
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await
        .assert_status(401);
}

#[laravel::test]
async fn reset_token_is_single_use_and_revokes_prior_sessions(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_authenticated_as(&user);
    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect();
    let emails = mail.queued::<ResetPasswordEmail>();
    let token = &emails[0].mailable().token;
    let body = json!({"email":user.email,"token":token,"password":NEW_PASSWORD,"password_confirmation":NEW_PASSWORD});
    app.post("/reset-password")
        .json(&body)
        .await
        .assert_redirect_to("/login");
    app.post("/reset-password").json(&body).await.assert_status(422);
    app.get("/account")
        .with_cookies_from(&login)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", NEW_PASSWORD)])
        .await
        .assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn login_rotates_session_and_csrf_tokens(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let guest = app.get("/login").await;
    let session_cookie = app
        .config()
        .section::<laravel::config::session::Session>()
        .cookie
        .clone();
    let guest_session = guest.cookie(&session_cookie).unwrap();
    let guest_csrf = guest.cookie("XSRF-TOKEN").unwrap();
    let login = app
        .post("/login")
        .with_cookies_from(&guest)
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_authenticated_as(&user);
    assert!(
        login
            .cookie(&session_cookie)
            .is_some_and(|cookie| cookie != guest_session)
    );
    assert!(login.cookie("XSRF-TOKEN").is_some_and(|cookie| cookie != guest_csrf));
    app.get("/account")
        .with_cookies_from(&guest)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    Ok(())
}

#[laravel::test]
async fn session_cookie_security_follows_app_url_and_explicit_override(_app: Application) {
    let https = app::testing::configure()
        .with_env("APP_URL", "https://localhost")
        .with_env("SESSION_DRIVER", "cookie")
        .create();
    let session_cookie = https
        .config()
        .section::<laravel::config::session::Session>()
        .cookie
        .clone();
    let response = https.get("/login").await;
    let header = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with(&format!("{session_cookie}=")))
        .expect("login emits the session cookie");
    assert!(header.contains("; Secure"));
    assert!(header.contains("; HttpOnly"));
    assert!(header.contains("; SameSite=Lax"));

    let local_http = app::testing::configure()
        .with_env("APP_URL", "http://localhost:8000")
        .with_env("SESSION_DRIVER", "cookie")
        .create();
    let session_cookie = local_http
        .config()
        .section::<laravel::config::session::Session>()
        .cookie
        .clone();
    let response = local_http.get("/login").await;
    let header = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with(&format!("{session_cookie}=")))
        .expect("login emits the session cookie");
    assert!(!header.contains("; Secure"));
    assert!(header.contains("; HttpOnly"));

    let forced_secure = app::testing::configure()
        .with_env("APP_URL", "http://localhost:8000")
        .with_env("SESSION_DRIVER", "cookie")
        .with_env("SESSION_SECURE_COOKIE", "true")
        .create();
    let session_cookie = forced_secure
        .config()
        .section::<laravel::config::session::Session>()
        .cookie
        .clone();
    let response = forced_secure.get("/login").await;
    let header = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with(&format!("{session_cookie}=")))
        .expect("login emits the session cookie");
    assert!(header.contains("; Secure"));
}

#[laravel::test]
async fn remember_me_restores_expired_session_and_opt_out_stays_temporary(app: Application) -> laravel::Result<()> {
    let remembered = User::factory().create().await?;
    let remembered_login = app
        .post("/login")
        .form([
            ("email", remembered.email.as_str()),
            ("password", "password"),
            ("remember", "true"),
        ])
        .await;
    remembered_login
        .assert_redirect_to("/files")
        .assert_authenticated_as(&remembered);
    let remember_cookie = remembered_login
        .cookie("remember_web")
        .expect("remembered login sets a persistent remember cookie");
    let cookie_header = remembered_login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("remember_web="))
        .expect("remember cookie header");
    assert!(cookie_header.contains("Max-Age=34560000"));
    assert!(User::find_or_fail(remembered.id).await?.remember_token.is_some());

    let temporary = User::factory().create().await?;
    let temporary_login = app
        .post("/login")
        .form([("email", temporary.email.as_str()), ("password", "password")])
        .await;
    temporary_login
        .assert_redirect_to("/files")
        .assert_authenticated_as(&temporary);
    assert!(temporary_login.cookie("remember_web").is_none());
    assert!(User::find_or_fail(temporary.id).await?.remember_token.is_none());

    app.travel(121.minutes());
    app.get("/account")
        .cookie("remember_web", remember_cookie)
        .await
        .assert_ok()
        .assert_authenticated_as(&remembered);
    Ok(())
}

#[laravel::test(app = database_session_app)]
async fn account_session_inventory_hides_identifiers_and_revoke_others_expires_remembered_devices(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let remembered = app
        .post("/login")
        .header("user-agent", "Firefox test device")
        .form([
            ("email", user.email.as_str()),
            ("password", "password"),
            ("remember", "true"),
        ])
        .await;
    remembered.assert_authenticated_as(&user);
    let remembered_cookie = remembered.cookie("remember_web").expect("remember cookie");
    let current = app
        .post("/login")
        .header("user-agent", "Safari current device")
        .form([
            ("email", user.email.as_str()),
            ("password", "password"),
            ("remember", "true"),
        ])
        .await;
    current.assert_authenticated_as(&user);
    let other_login = app
        .post("/login")
        .header("user-agent", "Other account device")
        .form([("email", other.email.as_str()), ("password", "password")])
        .await;
    other_login.assert_authenticated_as(&other);

    let page = app.get("/account").with_cookies_from(&current).await;
    page.assert_ok().assert_authenticated_as(&user);
    page.assert_inertia()
        .component("Auth/AccountSettings")
        .equals("session_inventory_supported", true)
        .satisfies("sessions", |sessions: Vec<Value>| {
            sessions.len() == 2
                && sessions.iter().filter(|session| session["current"] == true).count() == 1
                && sessions
                    .iter()
                    .all(|session| session.get("id").is_none() && session.get("payload").is_none())
                && sessions
                    .iter()
                    .any(|session| session["user_agent"] == "Safari current device" && session["current"] == true)
        });

    let revoked = app
        .post("/account/revoke-other-sessions")
        .with_cookies_from(&current)
        .form([("password", "password")])
        .await;
    revoked.assert_redirect().assert_authenticated_as(&user);
    let owner = i64::try_from(user.id).unwrap();
    let other_owner = i64::try_from(other.id).unwrap();
    assert_eq!(
        db::query!("SELECT count(*) FROM sessions WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM sessions WHERE user_id={other_owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    app.get("/account")
        .cookie("remember_web", remembered_cookie)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    app.get("/account")
        .with_cookies_from(&revoked)
        .await
        .assert_ok()
        .assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test]
async fn account_settings_lists_only_owned_telegram_connections_without_secrets(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let other_owner = i64::try_from(other.id).unwrap();
    let pending = registry::create(owner, ConnectionKind::Personal).await?;
    let authorized = registry::create(owner, ConnectionKind::Bot).await?;
    let foreign = registry::create(other_owner, ConnectionKind::Personal).await?;
    let account_id = 700_000_000 + owner;
    let foreign_account_id = 800_000_000 + other_owner;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account_id},verified_home_dc=4,encrypted_snapshot='synthetic-test-only' WHERE id={authorized}")
        .update()
        .await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={foreign_account_id},verified_home_dc=3,encrypted_snapshot='synthetic-test-only' WHERE id={foreign}")
        .update()
        .await?;

    let authorized_text = authorized.to_string();
    let account_id_text = account_id.to_string();
    let pending_text = pending.to_string();
    let foreign_account_id_text = foreign_account_id.to_string();

    app.get("/account")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AccountSettings")
        .satisfies("telegram_connections", |connections: Vec<Value>| {
            connections.len() == 2
                && connections.iter().any(|connection| {
                    connection["id"] == authorized_text.as_str()
                        && connection["kind"] == "bot"
                        && connection["state"] == "authorized"
                        && connection["account_id"] == account_id_text.as_str()
                        && connection["home_dc"] == 4
                        && connection["in_use"] == false
                })
                && connections
                    .iter()
                    .any(|connection| connection["id"] == pending_text.as_str() && connection["state"] == "pending")
                && connections.iter().all(|connection| {
                    connection.get("encrypted_snapshot").is_none()
                        && connection.get("owner_token").is_none()
                        && connection["account_id"] != foreign_account_id_text.as_str()
                })
        });
    // A quarantined sender is still owned until joined shutdown; show the
    // invalid-session status without exposing the retained ciphertext.
    let lease = registry::acquire(owner, authorized).await?;
    app::domains::telegram::rpc::record_invalid_session(owner, authorized).await?;
    app.get("/account")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AccountSettings")
        .satisfies("telegram_connections", |connections: Vec<Value>| {
            connections.len() == 2
                && connections.iter().any(|c| {
                    c["id"] == authorized_text.as_str()
                        && c["state"] == "invalid_session"
                        && c["in_use"] == true
                        && c.get("encrypted_snapshot").is_none()
                        && c.get("owner_token").is_none()
                })
        });
    registry::release(&lease).await?;
    app.get("/account")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/AccountSettings")
        .satisfies("telegram_connections", |connections: Vec<Value>| {
            connections.len() == 2
                && connections.iter().any(|c| {
                    c["id"] == authorized_text.as_str()
                        && c["state"] == "invalidated"
                        && c["in_use"] == false
                        && c["home_dc"].is_null()
                })
        });
    Ok(())
}

#[laravel::test]
async fn google_verified_identity_is_bound_to_provider_subject(app: Application) -> laravel::Result<()> {
    use laravel::auth::social::{self, Provider};
    let _fake = social::fake().with(
        Provider::GOOGLE,
        social::User::fake("synthetic-google-subject")
            .name("Synthetic Google")
            .verified_email("google@example.test"),
    );
    app.get("/auth/google/redirect").await.assert_redirect();
    let response = app.get("/auth/google/callback").await;
    response.assert_redirect_to("/files").assert_authenticated();
    let user = User::query()
        .filter(User::email.eq("google@example.test"))
        .first_or_fail()
        .await?;
    assert!(user.email_verified_at.is_some());
    app.get("/auth/google/callback").await.assert_authenticated_as(&user);
    app.assert_database_count("account_google_identities", 1).await;
    Ok(())
}

#[laravel::test]
async fn google_never_claims_an_existing_local_account_by_email(app: Application) -> laravel::Result<()> {
    use laravel::auth::social::{self, Provider};
    let user = User::factory().unverified().create().await?;
    let _fake = social::fake().with(
        Provider::GOOGLE,
        social::User::fake("unlinked-subject").verified_email(&user.email),
    );
    app.get("/auth/google/callback").await.assert_status(409).assert_guest();
    app.assert_database_count("account_google_identities", 0).await;
    Ok(())
}

#[laravel::test]
async fn google_unverified_email_is_denied(app: Application) -> laravel::Result<()> {
    use laravel::auth::social::{self, Provider};
    let _fake = social::fake().with(
        Provider::GOOGLE,
        social::User::fake("unverified-subject").unverified_email("unverified@example.test"),
    );
    app.get("/auth/google/callback").await.assert_status(403).assert_guest();
    app.assert_database_count("account_google_identities", 0).await;
    Ok(())
}

#[laravel::test]
async fn offline_owner_identity_is_authenticated_and_uses_decimal_string(app: Application) -> laravel::Result<()> {
    let first = User::factory().create().await?;
    let second = User::factory().create().await?;
    app.get("/files/offline-owner")
        .acting_as(&first)
        .await
        .assert_ok()
        .assert_json_path("owner", first.id.to_string());
    app.get("/files/offline-owner")
        .acting_as(&second)
        .await
        .assert_ok()
        .assert_json_path("owner", second.id.to_string());
    app.get("/files/offline-owner").await.assert_status(401);
    Ok(())
}

#[laravel::test]
async fn administrator_cli_bootstrap_and_promote(app: Application) -> laravel::Result<()> {
    app.command("user:create-admin")
        .expects_question("Name", "Test Administrator")
        .expects_question("Email", "TEST-ADMIN@example.test")
        .expects_password("Password (at least 12 characters)", PASSWORD)
        .expects_password("Repeat password", PASSWORD)
        .expects_confirmation("Create a verified administrator?", true)
        .await
        .assert_successful();
    let admin = User::query()
        .filter(User::email.eq("test-admin@example.test"))
        .first_or_fail()
        .await?;
    assert!(admin.email_verified_at.is_some());
    assert!(laravel::hash::check(PASSWORD, &admin.password).await);
    let ordinary = User::factory().unverified().create().await?;
    assert!(UserPolicy::administer(&admin, &ordinary).await?);
    let command = format!("user:promote-admin {}", ordinary.email);
    app.command(&command).await.assert_failed();
    app.command(&format!("{command} --confirm")).await.assert_failed();
    app.command(&format!("{command} --verify --confirm"))
        .await
        .assert_successful();
    app.command(&format!("{command} --verify --confirm"))
        .await
        .assert_successful();
    let promoted = User::find_or_fail(ordinary.id).await?;
    assert!(promoted.email_verified_at.is_some());
    assert!(UserPolicy::administer(&promoted, &admin).await?);
    app.assert_database_count("account_administrators", 2).await;
    Ok(())
}

#[laravel::test]
async fn administrator_web_management_requires_membership_verification_and_password(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let ordinary = User::factory().unverified().create().await?;
    let other_admin = User::factory().create().await?;
    let id = i64::try_from(admin.id)?;
    let other_id = i64::try_from(other_admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({id}),({other_id})")
        .insert()
        .await?;
    app.get("/admin/users").acting_as(&ordinary).await.assert_status(403);
    app.get("/admin/users")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Admin/Users")
        .satisfies("users", |rows: Vec<Value>| {
            rows.len() == 3 && rows.iter().all(|r| r.get("password").is_none())
        });
    app.get("/account")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("administrator", true);
    app.get("/account")
        .acting_as(&ordinary)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("administrator", false);
    app.get("/files")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("administrator", true);
    let path = format!("/admin/users/{}", ordinary.id);
    let update = json!({"name":"Manually verified","verify":true,"password":"password","administrator":true});
    app.patch(&path)
        .acting_as(&ordinary)
        .json(update.clone())
        .await
        .assert_status(403);
    app.patch(&path)
        .acting_as(&admin)
        .json(json!({"name":"wrong","verify":true,"password":"bad"}))
        .await
        .assert_status(403);
    app.patch(format!("/admin/users/{}", admin.id))
        .acting_as(&admin)
        .json(update.clone())
        .await
        .assert_status(403);
    app.patch(format!("/admin/users/{}", other_admin.id))
        .acting_as(&admin)
        .json(update.clone())
        .await
        .assert_status(403);
    app.patch(&path).acting_as(&admin).json(update).await.assert_redirect();
    let target = User::find_or_fail(ordinary.id).await?;
    assert_eq!(target.name, "Manually verified");
    assert!(target.email_verified_at.is_some());
    app.assert_database_count("account_administrators", 2).await;
    Ok(())
}

#[laravel::test]
async fn verified_owner_can_create_one_pending_personal_connection(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    app.post("/account/connections")
        .acting_as(&unverified)
        .json(json!({}))
        .await
        .assert_status(403);
    app.post("/account/connections")
        .acting_as(&owner)
        .json(json!({"user_id":other.id,"state":"authorized","kind":"bot"}))
        .await
        .assert_redirect();
    app.post("/account/connections")
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    app.assert_database_count("telegram_sessions", 1).await;
    let owner_id = i64::try_from(owner.id)?;
    assert_eq!(
        db::query!(
            "SELECT count(*) FROM telegram_sessions WHERE user_id={owner_id} AND kind='personal' AND state='pending'"
        )
        .scalar::<i64>()
        .await?,
        Some(1)
    );
    app.get("/account")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("telegram_connections", |rows: Vec<Value>| rows.is_empty());
    Ok(())
}

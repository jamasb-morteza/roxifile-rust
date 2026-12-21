use app::models::User;
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use laravel::{Application, db, testing::prelude::*};
use ring::{
    hmac,
    rand::SystemRandom,
    signature::{RSA_PKCS1_SHA256, RsaKeyPair},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const TEST_GOOGLE_CLIENT_ID: &str = "test-google-client-id.apps.googleusercontent.com";
const TEST_GOOGLE_CLIENT_SECRET: &str = "GOCSPX-test-secret-never-leak";
const TEST_BOT_USERNAME: &str = "roxi_login_test_bot";
const TEST_BOT_TOKEN: &str = "99887766:AAFakeTestBotTokenSecretDoNotLeak";

// Synthetic ephemeral RSA-2048 test key generated solely for unit/integration tests.
const TEST_RSA_N_B64: &str = "nbcsT14FmYtss9p0Qo3IgcZIh-tr88r0eRblKG9cmyvejC9FlfKZGYDqJLDJymfGDlj9qg_Dt4mgabdi5XV5Ffp-yZXLOBAoIw78fhpEQG_hEEcIHeD1-rChCYZTb4ZB19NMwxFyJQebC2FX9A5Ts90jCn8V0-WtCrCJ0nyjompQAgRMIUYY0Xkg1E-pk4dHUQIf-pahBX9xmtD8pNeJgAGGTg0pLgpsgWyISVfPgLtdvJ-TQNU58UkEhO3U4_LLHle_8hFMS8ClSjweds9Hg5svMMyWeAgrCPHDMNunyHcw8426hxNsz6HZzZa1d_9QLWoY0enrvZQTdch0572F1Q";
const TEST_RSA_E_B64: &str = "AQAB";
const TEST_RSA_PKCS8_DER_B64: &str = "MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQCdtyxPXgWZi2yz2nRCjciBxkiH62vzyvR5FuUob1ybK96ML0WV8pkZgOoksMnKZ8YOWP2qD8O3iaBpt2LldXkV+n7Jlcs4ECgjDvx+GkRAb+EQRwgd4PX6sKEJhlNvhkHX00zDEXIlB5sLYVf0DlOz3SMKfxXT5a0KsInSfKOialACBEwhRhjReSDUT6mTh0dRAh/6lqEFf3Ga0Pyk14mAAYZODSkuCmyBbIhJV8+Au128n5NA1TnxSQSE7dTj8sseV7/yEUxLwKVKPB52z0eDmy8wzJZ4CCsI8cMw26fIdzDzjbqHE2zPodnNlrV3/1AtahjR6eu9lBN1yHTnvYXVAgMBAAECggEAAUkiOxZm4MjObsvn2TgLK6WoZzU/2MmtgwQxA4qe3GP36TgkbtO+tELFBd4MExKT/n9yt+1veMJONLZqP7kcrtVvLakDMlaNYTXI0KVZq5XN5aJSml3AW5YPhgKakQTs6fu+uzNb9RnSBX56Z1Krk4KIu9fr32GWrsjgIr9h3RvR+QYLHfGyoltiV3UUaQ7aaUiLNqff4411KKrff0zc3ddy7dcFqj/cUPwooSASndhxIfwK8K56pgh398VwGnclBKR3LXgRe9K4dUNiqBgJsNuGDoTMjqO2217LIrS/jj/qhmfuprgdXSedA9egEbZz5cccDDo7D3ATsyQ4GQIA4QKBgQDXIU3V6XlBZ3noHwYJoFBdShEHAsaRKque1QxxU9Povmg4dOzOgMDNitiNwgHayXBOuW2BeRixE9MK+vUiDQiBUCmdX/GTNao3h+xYPQNitx2nDc8rQyFszqdyO4c9lebyq/7brlvYRcKXColYqJ4/RHtG+IorJVCe3Zdni4dZYQKBgQC7rY2LbW/X/J271r9yH2l7ZEhtznELN73MuQ3mKDtAlV0Jqqtuyr6g1YbdwwQj9D2IR4OQxjfDrZtZnmGyxBvFakeeHCDxj7NYFYYUV2mGsNW9yLv5jS3nCXZHIqrmi3bVyNYe3SRQPyGqSQjaT+hha76gVRuSRgTbZJll5ip89QKBgDfixfaZBU/xUqDzVj0v8VCayhuZI/5YKGdFj0rtbPJcbHSmI1Jt7ig3NpR03sh4Zf19fC4TSE/QB5YlpYKoAhqduYHRh88nNMXiQIqXpwaA7WoVU0k40jkS4jrxretYwrst5TIqdF+Vl7xnF1D51Mo4vxGrxTD6K5xpkkhq3clhAoGASrAhsUgHB3x3xUYMAD2x+7IIBPLwF9fCB9PpTRvboLMQSIWMHdY/kMAJIP24Cxrq1e4n1JidnpjbRwn5tWvH5YOLJsfo8FkQtVAzgKrcywZauWFGNWTSzKv+Twbj3kXIMAHx/GxjRDArlJnmFQNR5ls7jJDyHP8SdcEOLvgvFnUCgYAnPo6LCWnHDvrAY74yzDuae4K6rWeBF+q07BamR33/9mNKXLSwwUomK8pkbp76sJWZ0GBHjXb7qjZab3oCCI6eePgnJI3O5arsMFdR1SOblGyTwzR1pS+5nUS45RYhcec0cX0nwxCPlWEuL7h4Ibqn+Qt86tHKWJ0wC7u/5DzsTA==";

struct MockAuthServers {
    base_url: String,
    bot_messages: Arc<Mutex<Vec<(i64, String)>>>,
    webhook_calls: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
}

fn mock_servers() -> &'static MockAuthServers {
    static INSTANCE: OnceLock<MockAuthServers> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock auth server");
        let addr = listener.local_addr().expect("mock auth server local addr");
        let messages = Arc::new(Mutex::new(Vec::new()));
        let webhook_calls = Arc::new(Mutex::new(Vec::new()));
        let messages_bg = Arc::clone(&messages);
        let webhook_bg = Arc::clone(&webhook_calls);

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle_mock_connection(stream, &messages_bg, &webhook_bg);
            }
        });

        MockAuthServers {
            base_url: format!("http://{addr}"),
            bot_messages: messages,
            webhook_calls,
        }
    })
}

fn handle_mock_connection(
    mut stream: std::net::TcpStream,
    messages: &Arc<Mutex<Vec<(i64, String)>>>,
    webhook_calls: &Arc<Mutex<Vec<(String, serde_json::Value)>>>,
) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_length = 0usize;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buffer.extend_from_slice(&chunk[..n]);
                if header_end.is_none()
                    && let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let end = pos + 4;
                    header_end = Some(end);
                    let headers_text = String::from_utf8_lossy(&buffer[..pos]);
                    for line in headers_text.lines().skip(1) {
                        if let Some((name, val)) = line.split_once(':')
                            && name.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_length = val.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buffer.len() >= end + content_length
                {
                    break;
                }
            }
            Err(_) => return,
        }
    }

    let Some(end) = header_end else {
        return;
    };
    let request_line = String::from_utf8_lossy(&buffer[..end])
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    let body = &buffer[end..buffer.len().min(end + content_length)];

    let (status, response_body) = if request_line.starts_with("GET /jwks ") {
        let jwks = json!({
            "keys": [{
                "kid": "test-kid-1",
                "kty": "RSA",
                "alg": "RS256",
                "use": "sig",
                "n": TEST_RSA_N_B64,
                "e": TEST_RSA_E_B64,
            }]
        })
        .to_string();
        ("200 OK", jwks)
    } else if request_line.starts_with(&format!("POST /bot{TEST_BOT_TOKEN}/sendMessage ")) {
        if let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(body)
            && let (Some(chat_id), Some(text)) = (parsed["chat_id"].as_i64(), parsed["text"].as_str())
        {
            messages.lock().expect("lock messages").push((chat_id, text.to_owned()));
        }
        ("200 OK", r#"{"ok":true,"result":{"message_id":1}}"#.to_owned())
    } else if request_line.starts_with(&format!("POST /bot{TEST_BOT_TOKEN}/setWebhook ")) {
        let parsed = serde_json::from_slice::<serde_json::Value>(body).unwrap_or_default();
        webhook_calls
            .lock()
            .expect("lock webhook calls")
            .push(("setWebhook".to_owned(), parsed));
        ("200 OK", r#"{"ok":true,"result":true}"#.to_owned())
    } else if request_line.starts_with(&format!("POST /bot{TEST_BOT_TOKEN}/deleteWebhook ")) {
        let parsed = serde_json::from_slice::<serde_json::Value>(body).unwrap_or_default();
        webhook_calls
            .lock()
            .expect("lock webhook calls")
            .push(("deleteWebhook".to_owned(), parsed));
        ("200 OK", r#"{"ok":true,"result":true}"#.to_owned())
    } else {
        ("404 Not Found", r#"{"error":"not_found"}"#.to_owned())
    };

    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
        response_body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn social_auth_app() -> Application {
    let server = mock_servers();
    app::testing::configure()
        .with_envs([
            ("GOOGLE_CLIENT_ID", TEST_GOOGLE_CLIENT_ID),
            ("GOOGLE_CLIENT_SECRET", TEST_GOOGLE_CLIENT_SECRET),
            ("GOOGLE_JWKS_URL", &format!("{}/jwks", server.base_url)),
            ("TELEGRAM_LOGIN_BOT_USERNAME", TEST_BOT_USERNAME),
            ("TELEGRAM_LOGIN_BOT_TOKEN", TEST_BOT_TOKEN),
            ("TELEGRAM_LOGIN_BOT_WEBHOOK_SECRET", "test_webhook_secret_01"),
            ("TELEGRAM_BOT_API_URL", &server.base_url),
        ])
        .create()
}

fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_secs() as i64
}

fn sign_google_jwt(claims: serde_json::Value, kid: &str, alg: &str) -> String {
    let header_b64 = URL_SAFE_NO_PAD.encode(
        json!({
            "alg": alg,
            "typ": "JWT",
            "kid": kid,
        })
        .to_string()
        .as_bytes(),
    );
    let payload_b64 = URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes());
    let signing_input = format!("{header_b64}.{payload_b64}");

    let der = STANDARD.decode(TEST_RSA_PKCS8_DER_B64).expect("decode test rsa pkcs8");
    let key_pair = RsaKeyPair::from_pkcs8(&der).expect("parse rsa key");
    let rng = SystemRandom::new();
    let mut signature = vec![0u8; key_pair.public().modulus_len()];
    key_pair
        .sign(&RSA_PKCS1_SHA256, &rng, signing_input.as_bytes(), &mut signature)
        .expect("sign rsa jwt");
    let sig_b64 = URL_SAFE_NO_PAD.encode(&signature);
    format!("{signing_input}.{sig_b64}")
}

fn sign_telegram_widget(
    id: i64,
    first_name: &str,
    last_name: Option<&str>,
    username: Option<&str>,
    auth_date: i64,
) -> serde_json::Value {
    let mut fields: Vec<(&str, String)> = vec![
        ("auth_date", auth_date.to_string()),
        ("first_name", first_name.to_owned()),
        ("id", id.to_string()),
    ];
    if let Some(last) = last_name {
        fields.push(("last_name", last.to_owned()));
    }
    if let Some(user) = username {
        fields.push(("username", user.to_owned()));
    }
    fields.sort_by(|a, b| a.0.cmp(b.0));
    let data_check_string = fields
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");

    let secret_key = Sha256::digest(TEST_BOT_TOKEN.as_bytes());
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret_key);
    let tag = hmac::sign(&key, data_check_string.as_bytes());
    let mut hash_hex = String::with_capacity(64);
    for byte in tag.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(hash_hex, "{byte:02x}");
    }

    json!({
        "id": id,
        "first_name": first_name,
        "last_name": last_name,
        "username": username,
        "auth_date": auth_date,
        "hash": hash_hex,
    })
}

fn extract_six_digit_code(message: &str) -> String {
    message
        .split(|c: char| !c.is_ascii_digit())
        .find(|token| token.len() == 6)
        .expect("6-digit verification code in message")
        .to_owned()
}

#[laravel::test(app = social_auth_app)]
async fn login_page_exposes_google_and_telegram_public_props_without_secrets(app: Application) -> laravel::Result<()> {
    let page = app.get("/login").await;
    page.assert_ok();
    page.assert_inertia()
        .component("Auth/AccountForm")
        .equals("mode", "login")
        .equals("google", true)
        .equals("google_client_id", TEST_GOOGLE_CLIENT_ID)
        .equals("telegram_bot_username", TEST_BOT_USERNAME);

    let html = page.text();
    assert!(!html.contains(TEST_GOOGLE_CLIENT_SECRET));
    assert!(!html.contains(TEST_BOT_TOKEN));
    Ok(())
}

#[laravel::test(app = social_auth_app)]
async fn google_one_tap_verifies_id_token_and_enforces_account_guards(app: Application) -> laravel::Result<()> {
    let now = now_unix();
    let valid_token = sign_google_jwt(
        json!({
            "iss": "https://accounts.google.com",
            "aud": TEST_GOOGLE_CLIENT_ID,
            "sub": "google-onetap-sub-1",
            "email": "OneTap@Example.test",
            "email_verified": true,
            "name": "One Tap User",
            "iat": now - 10,
            "exp": now + 600,
        }),
        "test-kid-1",
        "RS256",
    );

    let first_login = app
        .post("/auth/google/one-tap")
        .json(json!({ "credential": valid_token }))
        .await;
    first_login.assert_redirect_to("/files").assert_authenticated();

    let created_user = User::query()
        .filter(User::email.eq("onetap@example.test"))
        .first_or_fail()
        .await?;
    assert!(created_user.email_verified_at.is_some());
    app.assert_database_count("account_google_identities", 1).await;

    // Second login with same subject reuses the same user record.
    let second_login = app
        .post("/auth/google/one-tap")
        .json(json!({ "credential": valid_token }))
        .await;
    second_login
        .assert_redirect_to("/files")
        .assert_authenticated_as(&created_user);

    // Existing local user with same email cannot be claimed without explicit link -> 409.
    let local_user = User::factory().create().await?;
    let collision = sign_google_jwt(
        json!({
            "iss": "https://accounts.google.com",
            "aud": TEST_GOOGLE_CLIENT_ID,
            "sub": "google-onetap-collision",
            "email": local_user.email,
            "email_verified": true,
            "iat": now - 10,
            "exp": now + 600,
        }),
        "test-kid-1",
        "RS256",
    );
    app.post("/auth/google/one-tap")
        .json(json!({ "credential": collision }))
        .await
        .assert_status(409)
        .assert_guest();

    // Suspended Google user is denied -> 403.
    let uid = i64::try_from(created_user.id)?;
    db::query!("UPDATE users SET suspended_at = clock_timestamp() WHERE id = {uid}")
        .update()
        .await?;
    app.post("/auth/google/one-tap")
        .json(json!({ "credential": valid_token }))
        .await
        .assert_status(403)
        .assert_guest();

    Ok(())
}

#[laravel::test(app = social_auth_app)]
async fn google_one_tap_rejects_invalid_signatures_and_claims(app: Application) -> laravel::Result<()> {
    let now = now_unix();
    let valid_token = sign_google_jwt(
        json!({
            "iss": "https://accounts.google.com",
            "aud": TEST_GOOGLE_CLIENT_ID,
            "sub": "google-onetap-sub-sig",
            "email": "sig-check@example.test",
            "email_verified": true,
            "iat": now - 10,
            "exp": now + 600,
        }),
        "test-kid-1",
        "RS256",
    );

    // Tampered signature fails with 403.
    let mut tampered = valid_token;
    let replacement = if tampered.ends_with('a') { "b" } else { "a" };
    tampered.pop();
    tampered.push_str(replacement);
    app.post("/auth/google/one-tap")
        .json(json!({ "credential": tampered }))
        .await
        .assert_status(403)
        .assert_guest();

    // Wrong audience fails with 403.
    let wrong_aud = sign_google_jwt(
        json!({
            "iss": "https://accounts.google.com",
            "aud": "other-client-id",
            "sub": "google-onetap-sub-2",
            "email": "wrong-aud@example.test",
            "email_verified": true,
            "iat": now - 10,
            "exp": now + 600,
        }),
        "test-kid-1",
        "RS256",
    );
    app.post("/auth/google/one-tap")
        .json(json!({ "credential": wrong_aud }))
        .await
        .assert_status(403)
        .assert_guest();

    // Expired token fails with 403.
    let expired = sign_google_jwt(
        json!({
            "iss": "https://accounts.google.com",
            "aud": TEST_GOOGLE_CLIENT_ID,
            "sub": "google-onetap-sub-3",
            "email": "expired@example.test",
            "email_verified": true,
            "iat": now - 1200,
            "exp": now - 60,
        }),
        "test-kid-1",
        "RS256",
    );
    app.post("/auth/google/one-tap")
        .json(json!({ "credential": expired }))
        .await
        .assert_status(403)
        .assert_guest();

    // Unverified email fails with 403.
    let unverified = sign_google_jwt(
        json!({
            "iss": "https://accounts.google.com",
            "aud": TEST_GOOGLE_CLIENT_ID,
            "sub": "google-onetap-sub-4",
            "email": "unverified@example.test",
            "email_verified": false,
            "iat": now - 10,
            "exp": now + 600,
        }),
        "test-kid-1",
        "RS256",
    );
    app.post("/auth/google/one-tap")
        .json(json!({ "credential": unverified }))
        .await
        .assert_status(403)
        .assert_guest();

    app.assert_database_count("account_google_identities", 0).await;
    Ok(())
}

#[laravel::test(app = social_auth_app)]
async fn telegram_widget_creates_updates_and_validates_hmac(app: Application) -> laravel::Result<()> {
    let now = now_unix();
    let payload = sign_telegram_widget(551001, "Roxi", Some("Tester"), Some("roxi_tg"), auth_date_now(now));

    let first = app.post("/auth/telegram/callback").json(payload).await;
    first.assert_redirect_to("/files").assert_authenticated();

    let created = User::query()
        .filter(User::email.eq("tg-551001@telegram.roxifile.invalid"))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "account_telegram_identities",
        json!({ "telegram_user_id": 551001, "username": "roxi_tg" }),
    )
    .await;

    // Repeat login updates Telegram profile without creating another user.
    let updated_payload = sign_telegram_widget(551001, "RoxiUpdated", None, Some("roxi_new"), auth_date_now(now));
    app.post("/auth/telegram/callback")
        .json(updated_payload)
        .await
        .assert_redirect_to("/files")
        .assert_authenticated_as(&created);
    app.assert_database_has(
        "account_telegram_identities",
        json!({ "telegram_user_id": 551001, "first_name": "RoxiUpdated", "username": "roxi_new" }),
    )
    .await;

    // Invalid hash -> 403.
    let mut bad_hash = sign_telegram_widget(551002, "Fake", None, None, now);
    bad_hash["hash"] = json!("0".repeat(64));
    app.post("/auth/telegram/callback")
        .json(bad_hash)
        .await
        .assert_status(403)
        .assert_guest();

    // Expired auth_date -> 403.
    let stale = sign_telegram_widget(551003, "Old", None, None, now - 3600);
    app.post("/auth/telegram/callback")
        .json(stale)
        .await
        .assert_status(403)
        .assert_guest();

    // Suspended Telegram user -> 403.
    let uid = i64::try_from(created.id)?;
    db::query!("UPDATE users SET suspended_at = clock_timestamp() WHERE id = {uid}")
        .update()
        .await?;
    let active_payload = sign_telegram_widget(551001, "RoxiUpdated", None, Some("roxi_new"), now);
    app.post("/auth/telegram/callback")
        .json(active_payload)
        .await
        .assert_status(403)
        .assert_guest();

    Ok(())
}

fn auth_date_now(now: i64) -> i64 {
    now
}

#[laravel::test(app = social_auth_app)]
async fn authenticated_user_can_link_telegram_and_sign_in_with_bot_code(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let now = now_unix();

    let link_payload = sign_telegram_widget(777001, "Alice", None, Some("Alice_TG"), now);
    app.post("/account/telegram/link")
        .acting_as(&owner)
        .json(link_payload.clone())
        .await
        .assert_redirect();

    app.assert_database_has(
        "account_telegram_identities",
        json!({ "telegram_user_id": 777001, "user_id": i64::try_from(owner.id)? }),
    )
    .await;

    // Another user cannot claim the same Telegram account -> 409.
    app.post("/account/telegram/link")
        .acting_as(&other)
        .json(link_payload)
        .await
        .assert_status(409);

    // Account page exposes linked identity & public bot username.
    let account_page = app.get("/account").acting_as(&owner).await;
    account_page.assert_ok();
    account_page
        .assert_inertia()
        .component("Auth/AccountSettings")
        .equals("telegram_bot_username", TEST_BOT_USERNAME)
        .equals("telegram_identity.telegram_user_id", "777001")
        .equals("telegram_identity.username", "Alice_TG");

    // Unknown identifier returns generic redirect without calling Telegram Bot API.
    let before_count = mock_servers().bot_messages.lock().expect("lock").len();
    app.post("/auth/telegram/code/request")
        .json(json!({ "identifier": "@does_not_exist_tg" }))
        .await
        .assert_redirect();
    assert_eq!(mock_servers().bot_messages.lock().expect("lock").len(), before_count);

    // Known Telegram username dispatches 6-digit OTP via Bot API.
    app.post("/auth/telegram/code/request")
        .json(json!({ "identifier": "@alice_tg" }))
        .await
        .assert_redirect();

    let code = {
        let messages = mock_servers().bot_messages.lock().expect("lock");
        let (chat_id, text) = messages
            .iter()
            .rev()
            .find(|(id, _)| *id == 777001)
            .expect("delivered bot message");
        assert_eq!(*chat_id, 777001);
        extract_six_digit_code(text)
    };

    // Wrong OTP -> 403.
    app.post("/auth/telegram/code/verify")
        .json(json!({ "identifier": "@alice_tg", "code": "000000" }))
        .await
        .assert_status(403)
        .assert_guest();

    // Correct OTP -> authenticates owner and redirects to /files.
    app.post("/auth/telegram/code/verify")
        .json(json!({ "identifier": "@alice_tg", "code": code }))
        .await
        .assert_redirect_to("/files")
        .assert_authenticated_as(&owner);

    // Replaying the same OTP is denied (single-use) -> 403.
    app.post("/auth/telegram/code/verify")
        .json(json!({ "identifier": "@alice_tg", "code": code }))
        .await
        .assert_status(403)
        .assert_guest();

    Ok(())
}

fn to_persian_digits(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x06F0 + (c as u32 - '0' as u32)).unwrap(),
            other => other,
        })
        .collect()
}

fn extract_verify_nonce(deep_link: &str) -> String {
    deep_link
        .split_once("?start=verify_")
        .expect("deep link with verify nonce")
        .1
        .to_owned()
}

#[laravel::test(app = social_auth_app)]
async fn telegram_bot_verification_flow_enforces_secret_persists_attempts_and_links_uniquely(
    app: Application,
) -> laravel::Result<()> {
    let user1 = User::factory().unverified().create().await?;
    let user2 = User::factory().unverified().create().await?;
    let user1_id = i64::try_from(user1.id)?;
    let user2_id = i64::try_from(user2.id)?;

    let login1 = app
        .post("/login")
        .form([("email", user1.email.as_str()), ("password", "password")])
        .await;
    login1.assert_redirect_to("/files").assert_authenticated_as(&user1);

    app.get("/verify-email")
        .with_cookies_from(&login1)
        .await
        .assert_redirect_to("/verify-account");

    let first_page = app.get("/verify-account").with_cookies_from(&login1).await;
    first_page.assert_ok();
    first_page.assert_inertia().equals("email_verification_enabled", false);
    app.post("/verify-account")
        .with_cookies_from(&login1)
        .await
        .assert_status(503);
    let link1 = first_page
        .assert_inertia()
        .prop("telegram_verification.deep_link")
        .and_then(|value| value.as_str())
        .expect("deep_link")
        .to_owned();
    assert!(link1.starts_with(&format!("https://t.me/{TEST_BOT_USERNAME}?start=verify_")));
    let nonce1 = extract_verify_nonce(&link1);

    // Reloading reuses the same active challenge within the session.
    let second_page = app.get("/verify-account").with_cookies_from(&login1).await;
    second_page.assert_ok();
    assert_eq!(
        second_page
            .assert_inertia()
            .prop("telegram_verification.deep_link")
            .and_then(|value| value.as_str()),
        Some(link1.as_str())
    );

    let webhook_body = |tg_id: i64, username: &str, text: &str| {
        json!({
            "update_id": 1001,
            "message": {
                "message_id": 10,
                "from": { "id": tg_id, "is_bot": false, "first_name": "Sara", "username": username },
                "chat": { "id": tg_id, "type": "private" },
                "text": text
            }
        })
    };

    // Missing or wrong secret token -> 403.
    app.post("/api/webhooks/telegram-bot")
        .json(webhook_body(
            880001,
            "sara_bot_test",
            &format!("/start verify_{nonce1}"),
        ))
        .await
        .assert_status(403);
    app.post("/api/webhooks/telegram-bot")
        .header("X-Telegram-Bot-Api-Secret-Token", "wrong_secret")
        .json(webhook_body(
            880001,
            "sara_bot_test",
            &format!("/start verify_{nonce1}"),
        ))
        .await
        .assert_status(403);

    // Valid secret delivers 6-digit code via mock Bot API.
    app.post("/api/webhooks/telegram-bot")
        .header("X-Telegram-Bot-Api-Secret-Token", "test_webhook_secret_01")
        .json(webhook_body(
            880001,
            "sara_bot_test",
            &format!("/start verify_{nonce1}"),
        ))
        .await
        .assert_ok();

    let code = {
        let messages = mock_servers().bot_messages.lock().expect("lock");
        let (chat_id, text) = messages
            .iter()
            .rev()
            .find(|(id, _)| *id == 880001)
            .expect("bot verification code message");
        assert_eq!(*chat_id, 880001);
        extract_six_digit_code(text)
    };

    // Wrong code -> 422 AND persists attempts increment.
    let wrong_code = if code == "000000" { "111111" } else { "000000" };
    app.post("/verify-account/telegram/verify")
        .with_cookies_from(&login1)
        .json(json!({ "code": wrong_code }))
        .await
        .assert_status(422);
    let attempts = db::query!(
        "SELECT attempts FROM account_telegram_bot_verifications WHERE user_id = {user1_id} ORDER BY id DESC LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    assert_eq!(attempts, Some(1));

    // Correct code entered with Persian digits verifies & links account 1-to-1.
    app.post("/verify-account/telegram/verify")
        .with_cookies_from(&login1)
        .json(json!({ "code": to_persian_digits(&code) }))
        .await
        .assert_redirect_to("/files");

    assert!(User::find_or_fail(user1.id).await?.email_verified_at.is_some());
    app.assert_database_has(
        "account_telegram_identities",
        json!({ "user_id": user1_id, "telegram_user_id": 880001, "username": "sara_bot_test" }),
    )
    .await;

    // Second unverified user cannot reuse the already-linked Telegram account.
    let login2 = app
        .post("/login")
        .form([("email", user2.email.as_str()), ("password", "password")])
        .await;
    login2.assert_redirect_to("/files").assert_authenticated_as(&user2);
    let user2_page = app.get("/verify-account").with_cookies_from(&login2).await;
    user2_page.assert_ok();
    let link2 = user2_page
        .assert_inertia()
        .prop("telegram_verification.deep_link")
        .and_then(|value| value.as_str())
        .expect("deep_link 2")
        .to_owned();
    let nonce2 = extract_verify_nonce(&link2);

    let msg_before = mock_servers().bot_messages.lock().expect("lock").len();
    app.post("/api/webhooks/telegram-bot")
        .header("X-Telegram-Bot-Api-Secret-Token", "test_webhook_secret_01")
        .json(webhook_body(
            880001,
            "sara_bot_test",
            &format!("/start verify_{nonce2}"),
        ))
        .await
        .assert_ok();
    {
        let messages = mock_servers().bot_messages.lock().expect("lock");
        assert_eq!(messages.len(), msg_before + 1);
        assert!(messages.last().unwrap().1.contains("already linked"));
    }
    let user2_code_hash = db::query!(
        "SELECT code_hash FROM account_telegram_bot_verifications WHERE user_id = {user2_id} ORDER BY id DESC LIMIT 1"
    )
    .scalar::<Option<String>>()
    .await?
    .flatten();
    assert!(user2_code_hash.is_none());

    app.post("/verify-account/telegram/verify")
        .with_cookies_from(&login2)
        .json(json!({ "code": code }))
        .await
        .assert_status(422);
    assert!(User::find_or_fail(user2.id).await?.email_verified_at.is_none());

    // Refreshing user2's link invalidates the old nonce.
    let refreshed = app
        .post("/verify-account/telegram/link")
        .with_cookies_from(&login2)
        .await;
    refreshed.assert_redirect();
    let user2_new_page = app.get("/verify-account").with_cookies_from(&login2).await;
    let new_link2 = user2_new_page
        .assert_inertia()
        .prop("telegram_verification.deep_link")
        .and_then(|value| value.as_str())
        .expect("refreshed deep_link 2")
        .to_owned();
    assert_ne!(new_link2, link2);

    let before_expired = mock_servers().bot_messages.lock().expect("lock").len();
    app.post("/api/webhooks/telegram-bot")
        .header("X-Telegram-Bot-Api-Secret-Token", "test_webhook_secret_01")
        .json(webhook_body(880002, "new_user_tg", &format!("/start verify_{nonce2}")))
        .await
        .assert_ok();
    {
        let messages = mock_servers().bot_messages.lock().expect("lock");
        assert_eq!(messages.len(), before_expired + 1);
        assert!(messages.last().unwrap().1.contains("expired"));
    }

    // Webhook setup/delete helpers send expected Bot API requests.
    let base = mock_servers().base_url.as_str();
    let hook_calls_before = mock_servers().webhook_calls.lock().expect("lock").len();
    app::domains::identity::telegram_auth::set_telegram_bot_webhook(
        base,
        TEST_BOT_TOKEN,
        "https://example.test/api/webhooks/telegram-bot",
        "test_webhook_secret_01",
    )
    .await?;
    app::domains::identity::telegram_auth::delete_telegram_bot_webhook(base, TEST_BOT_TOKEN).await?;
    let calls = mock_servers().webhook_calls.lock().expect("lock");
    assert_eq!(calls.len(), hook_calls_before + 2);
    assert_eq!(calls[hook_calls_before].0, "setWebhook");
    assert_eq!(
        calls[hook_calls_before].1["secret_token"].as_str(),
        Some("test_webhook_secret_01")
    );
    assert_eq!(calls[hook_calls_before + 1].0, "deleteWebhook");

    Ok(())
}

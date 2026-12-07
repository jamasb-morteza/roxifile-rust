use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};

fn envelope(seed: u8) -> Value {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    json!({
        "version": 1,
        "salt": STANDARD.encode([seed; 16]),
        "iterations": 600000,
        "password": { "iv": STANDARD.encode([seed; 12]), "ciphertext": STANDARD.encode([seed; 48]) },
        "recovery": { "iv": STANDARD.encode([seed + 1; 12]), "ciphertext": STANDARD.encode([seed + 1; 48]) },
    })
}

async fn authorized_session(owner: u64) -> laravel::Result<i64> {
    let owner = i64::try_from(owner)?;
    db::query!(
        "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
         VALUES({owner},'personal','authorized',{owner},'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")
}

#[laravel::test]
async fn vault_envelopes_are_opaque_owner_scoped_and_replaceable_after_password_confirmation(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let session = authorized_session(user.id).await?;
    let other_session = authorized_session(other.id).await?;

    app.get("/protection/vaults")
        .header("Accept", "application/json")
        .await
        .assert_status(401);

    let listed = app.get("/protection/vaults").acting_as(&user).await;
    listed.assert_ok();
    assert_eq!(listed.json()["data"].as_array().unwrap().len(), 1);
    assert!(listed.json()["data"][0]["envelope"].is_null());

    // Malformed, extra-field and plaintext-secret payloads fail closed.
    let mut bad = envelope(3);
    bad["iterations"] = json!(1000);
    app.post(format!("/protection/vaults/{session}"))
        .acting_as(&user)
        .json(bad)
        .await
        .assert_status(422);
    let mut leaky = envelope(3);
    leaky["rawKey"] = json!("AAAA");
    app.post(format!("/protection/vaults/{session}"))
        .acting_as(&user)
        .json(leaky)
        .await
        .assert_status(422);

    // Cannot create a vault on another account's connection.
    app.post(format!("/protection/vaults/{other_session}"))
        .acting_as(&user)
        .json(envelope(3))
        .await
        .assert_status(404);

    app.post(format!("/protection/vaults/{session}"))
        .acting_as(&user)
        .json(envelope(3))
        .await
        .assert_created();
    app.post(format!("/protection/vaults/{session}"))
        .acting_as(&user)
        .json(envelope(5))
        .await
        .assert_status(409);

    let listed = app.get("/protection/vaults").acting_as(&user).await;
    assert_eq!(listed.json()["data"][0]["envelope"], envelope(3));
    let foreign = app.get("/protection/vaults").acting_as(&other).await;
    assert!(foreign.json()["data"][0]["envelope"].is_null());

    // Replacement requires a recent password confirmation.
    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    app.put(format!("/protection/vaults/{session}"))
        .with_cookies_from(&login)
        .json(envelope(7))
        .await
        .assert_status(403);
    let confirmed = app
        .post("/account/confirm-password")
        .with_cookies_from(&login)
        .form([("password", "password")])
        .await;
    confirmed.assert_redirect();
    app.put(format!("/protection/vaults/{session}"))
        .with_cookies_from(&confirmed)
        .json(envelope(7))
        .await
        .assert_ok();
    let listed = app.get("/protection/vaults").acting_as(&user).await;
    assert_eq!(listed.json()["data"][0]["envelope"], envelope(7));

    Ok(())
}

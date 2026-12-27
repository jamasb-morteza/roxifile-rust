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
    assert_eq!(listed.json()["data"][0]["scope"], "connection");
    assert_eq!(listed.json()["data"][0]["envelope"], envelope(7));

    Ok(())
}

#[laravel::test]
async fn managed_telegram_drive_vault_envelopes_are_owner_scoped_isolated_and_password_confirmed(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::{
            actions::{managed_channels, managed_groups, pairings},
            dto::managed_groups::GroupProof,
        },
    };

    let admin = User::factory().create().await?;
    let owner = User::factory().create().await?;
    let grantee = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;

    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    let created = app
        .post("/account/telegram-connections")
        .acting_as(&admin)
        .json(json!({ "kind": "personal", "label": "Vault Service" }))
        .await;
    created.assert_created();
    let session_id: i64 = created.json()["id"].as_str().unwrap().parse()?;
    let service_tg_id = 910_000_001_i64;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id={service_tg_id}, verified_home_dc=2,
             encrypted_snapshot='synthetic-fixture', shared_enabled=FALSE
         WHERE id={session_id}"
    )
    .update()
    .await?;
    let proxy = proxy_registry::create(
        admin_id,
        "Vault test proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2082")?,
    )
    .await?;
    proxy_registry::assign(admin_id, session_id, Some(proxy)).await?;

    let registered = app
        .put(format!("/admin/managed-telegram-accounts/{session_id}"))
        .acting_as(&admin)
        .await;
    registered.assert_created();
    let managed_id: i64 = registered.json()["id"].as_str().unwrap().parse()?;
    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(&admin)
        .json(json!({
            "label": "RoxiFile Vault Service",
            "username": "roxi_vault_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_channel_drives": true,
            "allow_group_drives": true
        }))
        .await
        .assert_ok();
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    // Owner pairs Quick Drive.
    let owner_peer = 810_000_011_i64;
    let start = app.post("/account/telegram-pairings").acting_as(&owner).await;
    start.assert_created();
    let pairing_id: i64 = start.json()["id"].as_str().unwrap().parse()?;
    let pairing_code = start.json()["code"].as_str().unwrap().to_owned();
    assert!(pairings::observe(session_id, service_tg_id, owner_peer, &pairing_code).await?);
    let confirmed = app
        .post(format!("/account/telegram-pairings/{pairing_id}/confirm"))
        .acting_as(&owner)
        .json(json!({ "peer_id": owner_peer.to_string() }))
        .await;
    confirmed.assert_ok();
    let quick_drive_id: i64 = confirmed.json()["drive_id"].as_str().unwrap().parse()?;

    // Owner adds a Private Channel Drive.
    let ch_start = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(&owner)
        .json(json!({ "label": "Vault Channel" }))
        .await;
    ch_start.assert_created();
    let ch_cid: i64 = ch_start.json()["id"].as_str().unwrap().parse()?;
    let ch_code = ch_start.json()["code"].as_str().unwrap().to_owned();
    let ch_chat_id = -1_009_911_100_001_i64;
    assert!(
        managed_channels::observe(
            session_id,
            service_tg_id,
            ch_chat_id,
            "Vault Channel",
            owner_peer,
            &ch_code,
            managed_channels::ChannelProof {
                owner_verified: true,
                service_rights_verified: true,
                channel_private_verified: true,
            },
        )
        .await?
    );
    let ch_confirmed = app
        .post(format!("/account/telegram-channel-drives/challenges/{ch_cid}/confirm"))
        .acting_as(&owner)
        .json(json!({ "channel_chat_id": ch_chat_id.to_string() }))
        .await;
    ch_confirmed.assert_ok();
    let channel_drive_id: i64 = ch_confirmed.json()["id"].as_str().unwrap().parse()?;

    // Owner adds a Private Group Drive and grants uploader access to grantee.
    let grp_start = app
        .post("/account/telegram-group-drives/challenges")
        .acting_as(&owner)
        .json(json!({ "label": "Family Vault Group", "deletion_policy": "retain_telegram" }))
        .await;
    grp_start.assert_created();
    let grp_cid: i64 = grp_start.json()["id"].as_str().unwrap().parse()?;
    let grp_code = grp_start.json()["code"].as_str().unwrap().to_owned();
    let grp_chat_id = -1_009_911_100_002_i64;
    assert!(
        managed_groups::observe(
            session_id,
            service_tg_id,
            grp_chat_id,
            "Family Vault Group",
            owner_peer,
            &grp_code,
            GroupProof::complete(),
        )
        .await?
    );
    let grp_confirmed = app
        .post(format!("/account/telegram-group-drives/challenges/{grp_cid}/confirm"))
        .acting_as(&owner)
        .json(json!({ "group_chat_id": grp_chat_id.to_string() }))
        .await;
    grp_confirmed.assert_ok();
    let group_drive_id: i64 = grp_confirmed.json()["id"].as_str().unwrap().parse()?;

    app.post(format!("/account/telegram-group-drives/{group_drive_id}/grants"))
        .acting_as(&owner)
        .json(json!({
            "email": grantee.email,
            "scope": "family",
            "role": "uploader"
        }))
        .await
        .assert_created();

    // Owner adds and immediately revokes another Group Drive to confirm revoked drives are excluded.
    let rev_start = app
        .post("/account/telegram-group-drives/challenges")
        .acting_as(&owner)
        .json(json!({ "label": "Revoked Vault Group", "deletion_policy": "retain_telegram" }))
        .await;
    rev_start.assert_created();
    let rev_cid: i64 = rev_start.json()["id"].as_str().unwrap().parse()?;
    let rev_code = rev_start.json()["code"].as_str().unwrap().to_owned();
    let rev_chat_id = -1_009_911_100_003_i64;
    assert!(
        managed_groups::observe(
            session_id,
            service_tg_id,
            rev_chat_id,
            "Revoked Vault Group",
            owner_peer,
            &rev_code,
            GroupProof::complete(),
        )
        .await?
    );
    let rev_confirmed = app
        .post(format!("/account/telegram-group-drives/challenges/{rev_cid}/confirm"))
        .acting_as(&owner)
        .json(json!({ "group_chat_id": rev_chat_id.to_string() }))
        .await;
    rev_confirmed.assert_ok();
    let revoked_drive_id: i64 = rev_confirmed.json()["id"].as_str().unwrap().parse()?;
    app.delete(format!("/account/telegram-group-drives/{revoked_drive_id}"))
        .acting_as(&owner)
        .await
        .assert_status(204);

    // Listing exposes only owner's usable managed drives with zero internal/admin IDs.
    let owner_list = app.get("/protection/vaults").acting_as(&owner).await;
    owner_list.assert_ok();
    let raw_body = owner_list.text();
    for forbidden in [
        "service_session_id",
        "peer_id",
        "destination_chat_id",
        "managed_account_id",
        &owner_peer.to_string(),
        &ch_chat_id.to_string(),
        &grp_chat_id.to_string(),
    ] {
        assert!(
            !raw_body.contains(forbidden),
            "vault listing must not leak {forbidden}: {raw_body}"
        );
    }
    let entries = owner_list.json()["data"].as_array().unwrap().clone();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["scope"], "managed_drive");
    assert_eq!(entries[0]["drive_id"], quick_drive_id.to_string());
    assert_eq!(entries[0]["destination_kind"], "direct_user");
    assert_eq!(entries[0]["drive_state"], "active");
    assert!(entries[0]["envelope"].is_null());
    assert_eq!(entries[1]["drive_id"], channel_drive_id.to_string());
    assert_eq!(entries[1]["destination_kind"], "channel");
    assert_eq!(entries[2]["drive_id"], group_drive_id.to_string());
    assert_eq!(entries[2]["destination_kind"], "group");

    // Grantee and stranger see zero managed drive vaults and receive 404 on writes.
    assert_eq!(
        app.get("/protection/vaults").acting_as(&grantee).await.json()["data"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        app.get("/protection/vaults").acting_as(&stranger).await.json()["data"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    app.post(format!("/protection/managed-vaults/{quick_drive_id}"))
        .header("Accept", "application/json")
        .json(envelope(11))
        .await
        .assert_status(401);

    let mut bad = envelope(11);
    bad["iterations"] = json!(1000);
    app.post(format!("/protection/managed-vaults/{quick_drive_id}"))
        .acting_as(&owner)
        .json(bad)
        .await
        .assert_status(422);

    let mut leaky = envelope(11);
    leaky["rawKey"] = json!("SECRET");
    app.post(format!("/protection/managed-vaults/{quick_drive_id}"))
        .acting_as(&owner)
        .json(leaky)
        .await
        .assert_status(422);

    for (actor, target_id) in [
        (&grantee, group_drive_id),
        (&stranger, quick_drive_id),
        (&owner, revoked_drive_id),
    ] {
        app.post(format!("/protection/managed-vaults/{target_id}"))
            .acting_as(actor)
            .json(envelope(11))
            .await
            .assert_status(404);
    }

    app.post(format!("/protection/managed-vaults/{quick_drive_id}"))
        .acting_as(&owner)
        .json(envelope(11))
        .await
        .assert_created();
    app.post(format!("/protection/managed-vaults/{quick_drive_id}"))
        .acting_as(&owner)
        .json(envelope(13))
        .await
        .assert_status(409);

    // Replacement requires recent password confirmation and rejects revoked drives.
    let login = app
        .post("/login")
        .form([("email", owner.email.as_str()), ("password", "password")])
        .await;
    app.put(format!("/protection/managed-vaults/{quick_drive_id}"))
        .with_cookies_from(&login)
        .json(envelope(15))
        .await
        .assert_status(403);
    let confirmed_pw = app
        .post("/account/confirm-password")
        .with_cookies_from(&login)
        .form([("password", "password")])
        .await;
    confirmed_pw.assert_redirect();
    app.put(format!("/protection/managed-vaults/{revoked_drive_id}"))
        .with_cookies_from(&confirmed_pw)
        .json(envelope(15))
        .await
        .assert_status(404);
    app.put(format!("/protection/managed-vaults/{quick_drive_id}"))
        .with_cookies_from(&confirmed_pw)
        .json(envelope(15))
        .await
        .assert_ok();

    let updated_list = app.get("/protection/vaults").acting_as(&owner).await;
    assert_eq!(updated_list.json()["data"][0]["envelope"], envelope(15));

    Ok(())
}

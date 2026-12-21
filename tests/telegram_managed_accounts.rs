use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn make_session(app: &Application, owner: &User, account_id: i64, shared: bool) -> laravel::Result<i64> {
    let response = app
        .post("/account/telegram-connections")
        .acting_as(owner)
        .json(json!({ "kind": "personal", "label": "Managed candidate" }))
        .await;
    response.assert_created();
    let session_id: i64 = response.json()["id"].as_str().unwrap().parse().unwrap();
    db::query!(
        "UPDATE telegram_sessions SET state='authorized', telegram_account_id={account_id},
         verified_home_dc=2, encrypted_snapshot='fixture', shared_enabled={shared}
         WHERE id={session_id}"
    )
    .update()
    .await?;
    Ok(session_id)
}

async fn make_admin(user: &User) -> laravel::Result<()> {
    let id = i64::try_from(user.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    Ok(())
}

#[laravel::test]
async fn managed_telegram_registration_is_paused_idempotent_and_admin_scoped(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    make_admin(&admin).await?;
    make_admin(&unverified).await?;
    let session = make_session(&app, &admin, 995001, false).await?;
    let foreign_session = make_session(&app, &stranger, 995002, false).await?;
    let shared_session = make_session(&app, &admin, 995003, true).await?;
    let pending_response = app
        .post("/account/telegram-connections")
        .acting_as(&admin)
        .json(json!({ "kind": "personal" }))
        .await;
    pending_response.assert_created();
    let pending: i64 = pending_response.json()["id"].as_str().unwrap().parse().unwrap();

    app.put(format!("/admin/managed-telegram-accounts/{session}"))
        .acting_as(&admin)
        .await
        .assert_created()
        .assert_json_path("state", json!("paused"));
    let session_id = session.to_string();
    let connections = app.get("/account/telegram-connections").acting_as(&admin).await;
    connections.assert_ok();
    assert!(
        connections.json()["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|connection| connection["id"] == session_id && connection["managed"] == true)
    );
    let personal_drives = connections.json()["drives"].as_array().unwrap().clone();
    assert!(personal_drives.iter().all(|drive| drive["session_id"] != session_id));
    let network = app.get("/storage-network/overview").acting_as(&admin).await;
    network.assert_ok();
    assert_eq!(
        network.json()["providers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["id"].as_str().unwrap().starts_with("telegram:drive:"))
            .count(),
        personal_drives.len()
    );
    app.patch(format!("/account/telegram-connections/{session}"))
        .acting_as(&admin)
        .json(json!({"shared_enabled": true}))
        .await
        .assert_status(409);
    app.put(format!("/admin/managed-telegram-accounts/{session}"))
        .acting_as(&admin)
        .await
        .assert_created();
    app.get(format!("/account/telegram-connections/{session}/dialogs"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post(format!("/account/telegram-connections/{session}/invites"))
        .acting_as(&admin)
        .json(json!({"invited_email": stranger.email}))
        .await
        .assert_status(409);
    app.patch("/admin/telegram-messaging")
        .acting_as(&admin)
        .json(json!({
            "transport": "admin_account",
            "admin_telegram_session_id": session.to_string(),
            "password": "password",
        }))
        .await
        .assert_status(422);
    app.put(format!("/admin/managed-telegram-accounts/{foreign_session}"))
        .acting_as(&admin)
        .await
        .assert_status(409);
    app.put(format!("/admin/managed-telegram-accounts/{shared_session}"))
        .acting_as(&admin)
        .await
        .assert_status(409);
    app.put(format!("/admin/managed-telegram-accounts/{pending}"))
        .acting_as(&admin)
        .await
        .assert_status(409);
    app.put(format!("/admin/managed-telegram-accounts/{session}"))
        .acting_as(&stranger)
        .await
        .assert_status(403);
    app.put(format!("/admin/managed-telegram-accounts/{session}"))
        .acting_as(&unverified)
        .await
        .assert_status(403);
    let listed = app.get("/admin/managed-telegram-accounts").acting_as(&admin).await;
    listed.assert_ok();
    listed.assert_json_path("0.owner_user_id", json!(admin_id.to_string()));
    listed.assert_json_path("0.username_verified", json!(false));
    listed.assert_json_path("0.healthy", json!(true));
    let managed_id: i64 = listed.json()[0]["id"].as_str().unwrap().parse().unwrap();
    let endpoint = format!("/admin/managed-telegram-accounts/{managed_id}");
    let mut policy = json!({"label":"Roxi storage","username":"RoxiFileStore","quota_mib":8192,"max_file_mib":1024,"max_users":500,"state":"pairing"});
    app.patch(&endpoint)
        .acting_as(&admin)
        .precognitive()
        .json(policy.clone())
        .await
        .assert_successful_precognition();
    app.get("/admin/managed-telegram-accounts")
        .acting_as(&admin)
        .await
        .assert_json_path("0.state", "paused");
    app.patch(&endpoint)
        .acting_as(&admin)
        .json(policy.clone())
        .await
        .assert_ok()
        .assert_json_path("state", "pairing")
        .assert_json_path("username_verified", false)
        .assert_json_path("quota_mib", 8192);
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;
    let pending_pair = app::domains::telegram::actions::pairings::start(&stranger).await?;
    assert!(app::domains::telegram::actions::pairings::observe(session, 995001, 700501, &pending_pair.code).await?);
    policy["state"] = json!("paused");
    app.patch(&endpoint)
        .acting_as(&admin)
        .json(policy.clone())
        .await
        .assert_ok()
        .assert_json_path("state", "paused");
    let canceled = app::domains::telegram::actions::pairings::status(&stranger).await?;
    assert_eq!(canceled.state.as_deref(), Some("canceled"));
    policy["quota_mib"] = json!(10);
    app.patch(&endpoint)
        .acting_as(&admin)
        .json(policy)
        .await
        .assert_status(422);
    let other_admin = User::factory().create().await?;
    make_admin(&other_admin).await?;
    let other_list = app
        .get("/admin/managed-telegram-accounts")
        .acting_as(&other_admin)
        .await;
    other_list.assert_ok();
    assert_eq!(other_list.json(), json!([]));
    let stranger_list = app.get("/admin/managed-telegram-accounts").acting_as(&stranger).await;
    stranger_list.assert_status(403);
    let count = db::query!("SELECT COUNT(*) FROM managed_telegram_accounts WHERE owner_user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    assert_eq!(count, 1);
    Ok(())
}

#[laravel::test]
async fn outstanding_invite_blocks_managed_registration(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    make_admin(&admin).await?;
    let invited_session = make_session(&app, &admin, 995004, false).await?;
    let invite = app
        .post(format!("/account/telegram-connections/{invited_session}/invites"))
        .acting_as(&admin)
        .json(json!({"invited_email": stranger.email}))
        .await;
    invite.assert_created();
    app.put(format!("/admin/managed-telegram-accounts/{invited_session}"))
        .acting_as(&admin)
        .await
        .assert_status(409);

    Ok(())
}

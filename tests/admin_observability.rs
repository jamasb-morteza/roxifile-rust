use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

#[laravel::test]
async fn admin_overview_audit_logs_and_suspension_enforce_verified_admin_and_record_events(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let peer_admin = User::factory().create().await?;
    let unverified_admin = User::factory().unverified().create().await?;
    let ordinary = User::factory().create().await?;

    let admin_id = i64::try_from(admin.id)?;
    let peer_id = i64::try_from(peer_admin.id)?;
    let unverified_id = i64::try_from(unverified_admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id}), ({peer_id}), ({unverified_id})")
        .insert()
        .await?;

    // Unauthenticated, ordinary user, and unverified administrator fail closed.
    app.get("/admin/overview").await.assert_status(401);
    app.get("/admin/overview").acting_as(&ordinary).await.assert_status(403);
    app.get("/admin/overview")
        .acting_as(&unverified_admin)
        .await
        .assert_status(403);
    app.get("/admin/audit-logs")
        .acting_as(&ordinary)
        .await
        .assert_status(403);

    // Verified admin reads overview metrics without secret fields.
    let overview = app
        .get("/admin/overview")
        .acting_as(&admin)
        .header("x-request-id", "req-trace-123")
        .await;
    overview.assert_ok();
    assert_eq!(overview.header("x-request-id"), Some("req-trace-123"));

    let unsafe_id_resp = app
        .get("/admin/overview")
        .acting_as(&admin)
        .header("x-request-id", "bad id with spaces")
        .await;
    unsafe_id_resp.assert_ok();
    let generated = unsafe_id_resp.header("x-request-id").expect("x-request-id header");
    assert_ne!(generated, "bad id with spaces");
    assert!(!generated.is_empty());
    assert_eq!(overview.json()["database_ok"].as_bool(), Some(true));
    assert_eq!(overview.json()["users_total"].as_i64(), Some(4));
    assert_eq!(overview.json()["users_administrators"].as_i64(), Some(3));
    assert_eq!(overview.json()["users_suspended"].as_i64(), Some(0));
    assert!(overview.json()["worker_reserved_jobs"].as_i64().is_some());
    assert!(overview.json()["spool_active_reservations"].as_i64().is_some());
    assert!(overview.json()["spool_path"].as_str().is_some());
    assert!(overview.json()["mesh_devices_online"].as_i64().is_some());
    assert!(overview.json()["redis_configured"].as_bool().is_some());
    assert!(overview.json()["host_load_1m"].as_f64().is_some());
    assert!(overview.json()["host_mem_total_bytes"].as_i64().is_some());
    assert!(overview.json()["host_mem_available_bytes"].as_i64().is_some());

    // Suspension requires verified admin + password and forbids self / peer admin suspension.
    app.patch(format!("/admin/users/{}/suspension", ordinary.id))
        .acting_as(&admin)
        .json(json!({ "suspend": true, "reason": "abuse", "password": "wrong" }))
        .await
        .assert_status(403);
    app.patch(format!("/admin/users/{}/suspension", admin.id))
        .acting_as(&admin)
        .json(json!({ "suspend": true, "reason": "self", "password": "password" }))
        .await
        .assert_status(403);
    app.patch(format!("/admin/users/{}/suspension", peer_admin.id))
        .acting_as(&admin)
        .json(json!({ "suspend": true, "reason": "peer", "password": "password" }))
        .await
        .assert_status(403);

    let suspend_res = app
        .patch(format!("/admin/users/{}/suspension", ordinary.id))
        .acting_as(&admin)
        .json(json!({ "suspend": true, "reason": "Policy violation", "password": "password" }))
        .await;
    suspend_res.assert_ok();
    assert_eq!(suspend_res.json()["suspended"].as_bool(), Some(true));

    // Suspended account cannot authenticate at POST /login.
    app.post("/login")
        .json(json!({ "email": ordinary.email, "password": "password" }))
        .await
        .assert_status(403);

    // Lifting suspension restores login access.
    let unsuspend_res = app
        .patch(format!("/admin/users/{}/suspension", ordinary.id))
        .acting_as(&admin)
        .json(json!({ "suspend": false, "password": "password" }))
        .await;
    unsuspend_res.assert_ok();
    assert_eq!(unsuspend_res.json()["suspended"].as_bool(), Some(false));

    app.post("/login")
        .json(json!({ "email": ordinary.email, "password": "password" }))
        .await
        .assert_redirect_to("/files");

    // Durable audit logs record both suspension transitions.
    let logs = app.get("/admin/audit-logs?limit=10").acting_as(&admin).await;
    logs.assert_ok();
    let entries = logs.json()["data"].as_array().unwrap().clone();
    assert!(
        entries
            .iter()
            .any(|e| e["event_type"].as_str() == Some("administrator_user_suspended"))
    );
    assert!(
        entries
            .iter()
            .any(|e| e["event_type"].as_str() == Some("administrator_user_unsuspended"))
    );

    Ok(())
}

#[laravel::test]
async fn admin_dashboard_inertia_page_enforces_verified_admin_and_returns_overview_props(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let unverified_admin = User::factory().unverified().create().await?;
    let ordinary = User::factory().create().await?;

    let admin_id = i64::try_from(admin.id)?;
    let unverified_id = i64::try_from(unverified_admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id}), ({unverified_id})")
        .insert()
        .await?;

    app.get("/admin").await.assert_status(401);
    app.get("/admin").acting_as(&ordinary).await.assert_status(403);
    app.get("/admin").acting_as(&unverified_admin).await.assert_status(403);

    app.get("/admin")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Admin/Dashboard")
        .has("overview")
        .has("audit_logs");

    Ok(())
}

#[laravel::test]
async fn mesh_qos_policy_requires_admin_password_and_revision(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let ordinary = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let unverified_id = i64::try_from(unverified.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id}), ({unverified_id})")
        .insert()
        .await?;
    let url = "/admin/mesh-qos";
    app.get(url).await.assert_status(401);
    app.get(url).acting_as(&ordinary).await.assert_status(403);
    app.get(url).acting_as(&unverified).await.assert_status(403);
    let initial = app.get(url).acting_as(&admin).await;
    initial.assert_ok();
    assert_eq!(initial.json()["policy"]["global_limit"], 16);
    assert_eq!(initial.json()["occupied"], 0);
    assert_eq!(initial.json()["available"], 16);
    assert_eq!(initial.header("cache-control"), Some("private, no-store"));
    let policy = json!({"revision":1,"global_limit":8,"account_limit":2,"direction_limit":1,"peer_limit":1,"free_reserve_mib":128,"password":"password"});
    app.patch(url).json(policy.clone()).await.assert_status(401);
    app.patch(url)
        .acting_as(&ordinary)
        .json(policy.clone())
        .await
        .assert_status(403);
    app.patch(url)
        .acting_as(&unverified)
        .json(policy.clone())
        .await
        .assert_status(403);
    let mut invalid = policy.clone();
    invalid["password"] = json!("wrong");
    app.patch(url).acting_as(&admin).json(invalid).await.assert_status(403);
    let mut invalid = policy.clone();
    invalid["free_reserve_mib"] = json!(63);
    app.patch(url).acting_as(&admin).json(invalid).await.assert_status(422);
    let mut invalid = policy.clone();
    invalid["account_limit"] = json!(9);
    app.patch(url).acting_as(&admin).json(invalid).await.assert_status(422);
    let mut invalid = policy.clone();
    invalid["upload_mib"] = json!(0);
    app.patch(url).acting_as(&admin).json(invalid).await.assert_status(422);
    let mut policy = policy;
    policy["upload_mib"] = json!(2);
    policy["download_mib"] = json!(4);
    policy["adaptive_enabled"] = json!(true);
    let mut invalid = policy.clone();
    invalid["fleet_mib"] = json!(31);
    app.patch(url).acting_as(&admin).json(invalid).await.assert_status(422);
    policy["fleet_mib"] = json!(64);
    let saved = app.patch(url).acting_as(&admin).json(policy.clone()).await;
    saved.assert_ok();
    assert_eq!(saved.json()["revision"], 2);
    assert_eq!(saved.json()["free_reserve_mib"], 128);
    assert_eq!(saved.json()["upload_mib"], 2);
    assert_eq!(saved.json()["download_mib"], 4);
    assert_eq!(saved.json()["adaptive_enabled"], true);
    assert_eq!(saved.json()["fleet_mib"], 64);
    app.patch(url).acting_as(&admin).json(policy).await.assert_status(409);
    let updated = app.get(url).acting_as(&admin).await;
    updated.assert_ok();
    assert_eq!(updated.json()["policy"]["account_limit"], 2);
    assert_eq!(updated.json()["available"], 8);
    let count = db::query!("SELECT count(*) FROM account_security_audit_logs WHERE event_type = 'mesh_qos_policy_updated' AND actor_user_id = {admin_id}").scalar::<i64>().await?;
    assert_eq!(count, Some(1));
    Ok(())
}

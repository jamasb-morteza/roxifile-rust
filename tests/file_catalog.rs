use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn create(app: &Application, user: &User, name: &str, parent: Option<&str>) -> String {
    let response = app
        .post("/directories")
        .acting_as(user)
        .json(json!({"name":name,"parent_id":parent}))
        .await;
    response.assert_created();
    response.json()["id"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn nested_directories_rename_move_and_cycle_rejection(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let root = create(&app, &user, "Projects", None).await;
    let child = create(&app, &user, "Rust", Some(&root)).await;
    let leaf = create(&app, &user, "Docs", Some(&child)).await;
    app.get(format!("/directories/{leaf}/breadcrumbs"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("data.0.id", &root)
        .assert_json_path("data.2.id", &leaf);

    app.get(format!("/directories?directory={root}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &child);
    app.patch(format!("/directories/{root}"))
        .acting_as(&user)
        .json(json!({"action":"move","parent_id":leaf}))
        .await
        .assert_status(409);
    app.patch(format!("/directories/{root}"))
        .acting_as(&user)
        .json(json!({"action":"move","parent_id":root}))
        .await
        .assert_status(409);
    app.patch(format!("/directories/{child}"))
        .acting_as(&user)
        .json(json!({"action":"rename","name":"RoxiFile"}))
        .await
        .assert_no_content();
    app.get(format!("/directories?directory={root}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.name", "RoxiFile");
    app.patch(format!("/directories/{child}"))
        .acting_as(&user)
        .json(json!({"action":"move","parent_id":null}))
        .await
        .assert_no_content();
    app.get("/directories")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get(format!("/directories?directory={child}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &leaf);
    app.post("/directories")
        .acting_as(&user)
        .json(json!({"name":"RoxiFile"}))
        .await
        .assert_status(409);
    app.post("/directories")
        .acting_as(&user)
        .json(json!({"name":"../secret"}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn folder_trash_hides_subtree_and_restore_preserves_individual_deletions(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let root = create(&app, &user, "Archive", None).await;
    let child = create(&app, &user, "Child", Some(&root)).await;
    let deleted = create(&app, &user, "Previously trashed", Some(&child)).await;
    app.patch(format!("/directories/{deleted}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.patch(format!("/directories/{root}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.get("/directories")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/directories?trash=1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &root);
    app.get(format!("/directories?directory={child}"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.patch(format!("/directories/{child}"))
        .acting_as(&user)
        .json(json!({"action":"move","parent_id":null}))
        .await
        .assert_not_found();
    let replacement = create(&app, &user, "Archive", None).await;
    app.patch(format!("/directories/{root}"))
        .acting_as(&user)
        .json(json!({"action":"restore"}))
        .await
        .assert_status(409);
    app.patch(format!("/directories/{replacement}"))
        .acting_as(&user)
        .json(json!({"action":"rename","name":"Other"}))
        .await
        .assert_no_content();
    app.patch(format!("/directories/{root}"))
        .acting_as(&user)
        .json(json!({"action":"restore"}))
        .await
        .assert_no_content();
    app.get(format!("/directories?directory={root}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &child);
    app.get(format!("/directories?directory={child}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get(format!("/directories?directory={child}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &deleted);
    Ok(())
}

#[laravel::test]
async fn directory_owner_boundaries_and_cursor(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let own = create(&app, &user, "Own", None).await;
    let foreign = create(&app, &other, "Foreign", None).await;
    app.get("/directories")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get(format!("/directories?directory={foreign}"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.post("/directories")
        .acting_as(&user)
        .json(json!({"name":"Injected","parent_id":foreign}))
        .await
        .assert_not_found();
    app.patch(format!("/directories/{foreign}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_not_found();
    app.patch(format!("/directories/{own}"))
        .acting_as(&user)
        .json(json!({"action":"move","parent_id":foreign}))
        .await
        .assert_not_found();
    app.get(format!("/directories?before={own}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/directories?trash=bad")
        .acting_as(&user)
        .await
        .assert_status(400);
    app.get("/directories").await.assert_status(401);
    Ok(())
}

#[laravel::test]
async fn depth_limit_rejects_growth_and_deep_subtree_move(_app: Application) -> laravel::Result<()> {
    use app::domains::catalog::{Edit, create_directory, edit_directory};
    let user = User::factory().create().await?;
    let root = create_directory(&user, None, "Root").await?;
    let mut parent = root;
    for _ in 1..64 {
        parent = create_directory(&user, Some(parent), "Nested").await?;
    }
    assert!(create_directory(&user, Some(parent), "Too deep").await.is_err());
    let other = create_directory(&user, None, "Other").await?;
    assert!(edit_directory(&user, root, Edit::Move(Some(other))).await.is_err());
    let id = i64::try_from(user.id).unwrap();
    assert_eq!(
        db::query!("SELECT count(*) FROM directories WHERE user_id={id}")
            .scalar::<i64>()
            .await?,
        Some(65)
    );
    Ok(())
}

#[laravel::test]
async fn directory_pages_have_exclusive_stable_cursor(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    db::query!("INSERT INTO directories(user_id,name) SELECT {owner},'Directory-'||n FROM generate_series(1,51) n")
        .insert()
        .await?;
    let page = app.get("/directories").acting_as(&user).await;
    page.assert_ok().assert_json_count_at("data", 50);
    let cursor = page.json()["next_cursor"].as_str().unwrap().to_owned();
    assert_eq!(page.json()["data"][49]["id"], cursor);
    let next = app.get(format!("/directories?before={cursor}")).acting_as(&user).await;
    next.assert_ok().assert_json_count_at("data", 1);
    assert!(next.json()["next_cursor"].is_null());
    assert!(next.json()["data"][0]["id"].as_str().unwrap().parse::<i64>().unwrap() < cursor.parse::<i64>().unwrap());
    Ok(())
}

#[laravel::test]
async fn file_manager_page_is_authenticated_and_folder_scoped(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let folder = create(&app, &user, "My files", None).await;
    app.get("/files")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Files/Index")
        .equals("trash", false);
    app.get(format!("/files?directory={folder}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Files/Index")
        .equals("directory", &folder)
        .equals("trash", true);
    app.get(format!("/files?directory={folder}"))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.get("/files").await.assert_status(401);
    Ok(())
}

fn directory_item(id: &str) -> serde_json::Value {
    json!({"kind":"directory","id":id})
}

#[laravel::test]
async fn bulk_directory_move_trash_restore_and_copy_are_atomic(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let a = create(&app, &user, "A", None).await;
    let b = create(&app, &user, "B", None).await;
    let dest = create(&app, &user, "Target", None).await;
    let child = create(&app, &user, "Nested", Some(&a)).await;
    let deleted = create(&app, &user, "Already trashed", Some(&a)).await;
    app.patch(format!("/directories/{deleted}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    let items = json!([directory_item(&a), directory_item(&b)]);
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"move","items":items,"parent_id":dest}))
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get(format!("/directories?directory={dest}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"trash","items":items}))
        .await
        .assert_ok();
    app.get(format!("/directories?directory={child}"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"restore","items":items}))
        .await
        .assert_ok();
    app.get(format!("/directories?directory={a}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &deleted);
    let response = app
        .post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"copy","items":items,"parent_id":null}))
        .await;
    response
        .assert_created()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.source_id", &a)
        .assert_json_path("data.1.source_id", &b);
    let copied = response.json()["data"][0]["id"].as_str().unwrap().to_owned();
    assert_ne!(copied, a);
    app.get(format!("/directories?directory={copied}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.name", "Nested");
    app.get(format!("/directories?directory={copied}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.assert_database_count("directories", 8).await;
    Ok(())
}

#[laravel::test]
async fn bulk_rolls_back_late_move_restore_and_copy_name_conflicts(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let a = create(&app, &user, "A", None).await;
    let b = create(&app, &user, "B", None).await;
    let dest = create(&app, &user, "Target", None).await;
    let collision = create(&app, &user, "B", Some(&dest)).await;
    let items = json!([directory_item(&a), directory_item(&b)]);
    for action in ["move", "copy"] {
        app.post("/files/bulk")
            .acting_as(&user)
            .json(json!({"action":action,"items":items,"parent_id":dest}))
            .await
            .assert_status(409);
        app.get("/directories")
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_json_count_at("data", 3);
        app.get(format!("/directories?directory={dest}"))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_json_count_at("data", 1)
            .assert_json_path("data.0.id", &collision);
        app.assert_database_count("directories", 4).await;
    }
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"trash","items":items}))
        .await
        .assert_ok();
    create(&app, &user, "B", None).await;
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"restore","items":items}))
        .await
        .assert_status(409);
    app.get("/directories?trash=1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    Ok(())
}

#[laravel::test]
async fn bulk_rejects_foreign_ids_duplicate_selection_and_overlapping_subtrees(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let a = create(&app, &user, "A", None).await;
    let child = create(&app, &user, "Child", Some(&a)).await;
    let foreign = create(&app, &other, "Private", None).await;
    let payload = json!({"action":"trash","items":[directory_item(&a)]});
    app.post("/files/bulk").json(&payload).await.assert_status(401);
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"trash","items":[directory_item(&a),directory_item(&foreign)]}))
        .await
        .assert_not_found();
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"copy","items":[directory_item(&a)],"parent_id":foreign}))
        .await
        .assert_not_found();
    for action in ["move", "copy", "trash", "restore"] {
        app.post("/files/bulk")
            .acting_as(&user)
            .json(json!({"action":action,"items":[directory_item(&a),directory_item(&child)]}))
            .await
            .assert_status(409);
    }
    for action in ["move", "copy"] {
        app.post("/files/bulk")
            .acting_as(&user)
            .json(json!({"action":action,"items":[directory_item(&a)],"parent_id":child}))
            .await
            .assert_status(409);
    }
    for items in [
        json!([]),
        json!([directory_item(&a), directory_item(&a)]),
        json!([{"kind":"weird","id":a}]),
        json!(vec![directory_item(&a); 101]),
    ] {
        app.post("/files/bulk")
            .acting_as(&user)
            .json(json!({"action":"trash","items":items}))
            .await
            .assert_status(422);
    }
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"trash","items":[directory_item("01")]}))
        .await
        .assert_status(400);
    app.get("/directories")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", &a);
    app.assert_database_count("directories", 3).await;
    Ok(())
}

#[laravel::test]
async fn bulk_copy_budget_rejects_wide_subtree_and_rolls_back_previous_root(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let small = create(&app, &user, "Small", None).await;
    let wide = create(&app, &user, "Wide", None).await;
    let dest = create(&app, &user, "Target", None).await;
    let wide_id = wide.parse::<i64>().unwrap();
    db::query!("INSERT INTO directories(user_id,parent_id,name) SELECT {owner},{wide_id},'Child-'||n FROM generate_series(1,255) n").insert().await?;
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"copy","items":[directory_item(&small),directory_item(&wide)],"parent_id":dest}))
        .await
        .assert_status(409);
    app.get(format!("/directories?directory={dest}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.assert_database_count("directories", 258).await;
    Ok(())
}

fn purge_body(items: serde_json::Value) -> serde_json::Value {
    json!({"confirmation":"PERMANENTLY_DELETE","items":items})
}

#[laravel::test]
async fn purge_requires_explicit_confirmation_trash_and_owner(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let a = create(&app, &user, "A", None).await;
    let active = create(&app, &user, "Active", None).await;
    let foreign = create(&app, &other, "Private", None).await;
    app.patch(format!("/directories/{a}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.patch(format!("/directories/{foreign}"))
        .acting_as(&other)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    let body = purge_body(json!([directory_item(&a)]));
    app.post("/files/purge").json(&body).await.assert_status(401);
    app.post("/files/purge")
        .acting_as(&user)
        .json(json!({"confirmation":"yes","items":[directory_item(&a)]}))
        .await
        .assert_status(422);
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge_body(json!([directory_item(&a), directory_item(&active)])))
        .await
        .assert_status(409);
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge_body(json!([directory_item(&a), directory_item(&foreign)])))
        .await
        .assert_not_found();
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge_body(json!([directory_item(&a), directory_item(&a)])))
        .await
        .assert_status(422);
    app.assert_database_count("directories", 3).await;
    app.post("/files/purge")
        .acting_as(&user)
        .json(&body)
        .await
        .assert_ok()
        .assert_json_path("deleted_directories", 1)
        .assert_json_path("objects_pending_provider_deletion", 0);
    app.post("/files/purge")
        .acting_as(&user)
        .json(&body)
        .await
        .assert_not_found();
    app.assert_database_count("directories", 2).await;
    app.get("/files/deletion-requests")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/files/deletion-requests").await.assert_status(401);
    Ok(())
}

#[laravel::test]
async fn purge_removes_hidden_subtree_but_rejects_over_budget_atomically(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let a = create(&app, &user, "A", None).await;
    let nested = create(&app, &user, "Nested", Some(&a)).await;
    create(&app, &user, "Leaf", Some(&nested)).await;
    let large = create(&app, &user, "Large", None).await;
    let large_id = large.parse::<i64>().unwrap();
    db::query!("INSERT INTO directories(user_id,parent_id,name) SELECT {owner},{large_id},'Child-'||n FROM generate_series(1,255) n").insert().await?;
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"trash","items":[directory_item(&a),directory_item(&large)]}))
        .await
        .assert_ok();
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge_body(json!([directory_item(&a), directory_item(&large)])))
        .await
        .assert_status(409);
    app.assert_database_count("directories", 259).await;
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge_body(json!([directory_item(&a)])))
        .await
        .assert_ok()
        .assert_json_path("deleted_directories", 3);
    app.assert_database_count("directories", 256).await;
    Ok(())
}

#[laravel::test]
async fn global_trash_lists_only_actionable_roots_and_preserves_scoped_trash(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let a = create(&app, &user, "Projects", None).await;
    let b = create(&app, &user, "Archive", None).await;
    let nested = create(&app, &user, "Nested", Some(&a)).await;
    let leaf = create(&app, &user, "Deleted child", Some(&nested)).await;
    let second = create(&app, &user, "Deleted sibling", Some(&b)).await;
    let root_deleted = create(&app, &user, "Deleted root", None).await;
    let foreign = create(&app, &other, "Private foreign", None).await;
    for id in [&leaf, &second, &root_deleted] {
        app.patch(format!("/directories/{id}"))
            .acting_as(&user)
            .json(json!({"action":"trash"}))
            .await
            .assert_no_content();
    }
    app.patch(format!("/directories/{foreign}"))
        .acting_as(&other)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    let path = "/directories?trash=1&trash_scope=all";
    app.get(path).await.assert_status(401);
    app.get(path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_json_count_at("data", 3)
        .assert_json_path("data.0.id", &root_deleted)
        .assert_json_path("data.0.original_location", "/")
        .assert_json_path("data.1.original_location", "/Archive")
        .assert_json_path("data.2.original_location", "/Projects/Nested");
    app.get("/directories?trash=1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get(format!("/directories?directory={b}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &second);
    app.get("/files?trash=1&trash_scope=all")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Files/Index")
        .equals("trash", true)
        .equals("global_trash", true);
    for invalid in [
        "/directories?trash_scope=all".to_owned(),
        "/files/verified?trash=1&trash_scope=bad".to_owned(),
        format!("/directories?directory={a}&trash=1&trash_scope=all"),
        "/files?trash=1&trash_scope=all&collection=favorites".to_owned(),
    ] {
        app.get(invalid).acting_as(&user).await.assert_status(400);
    }
    app.patch(format!("/directories/{nested}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    let response = app.get(path).acting_as(&user).await;
    response.assert_ok().assert_json_count_at("data", 3);
    assert!(
        !response.json()["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == leaf)
    );
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"restore","items":[directory_item(&nested),directory_item(&second)]}))
        .await
        .assert_ok();
    let response = app.get(path).acting_as(&user).await;
    response.assert_ok().assert_json_count_at("data", 2);
    assert!(
        response.json()["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == leaf)
    );
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge_body(json!([
            directory_item(&leaf),
            directory_item(&root_deleted)
        ])))
        .await
        .assert_ok()
        .assert_json_path("deleted_directories", 2)
        .assert_json_path("provider_deletion_confirmed", false);
    app.get(path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get(path)
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", &foreign);
    Ok(())
}

#[laravel::test]
async fn global_trash_directory_cursor_is_exclusive_across_parents(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let a = create(&app, &user, "A", None).await.parse::<i64>()?;
    let b = create(&app, &user, "B", None).await.parse::<i64>()?;
    db::query!(
        "INSERT INTO directories(user_id,parent_id,name,deleted_at)
        SELECT {owner},CASE WHEN n%2=0 THEN {a} ELSE {b} END,'Deleted '||n,clock_timestamp()
        FROM generate_series(1,53) n"
    )
    .insert()
    .await?;
    let path = "/directories?trash=1&trash_scope=all";
    let first = app.get(path).acting_as(&user).await;
    first.assert_ok().assert_json_count_at("data", 50);
    let cursor = first.json()["next_cursor"].as_str().unwrap().to_owned();
    let second = app.get(format!("{path}&before={cursor}")).acting_as(&user).await;
    second.assert_ok().assert_json_count_at("data", 3);
    assert!(second.json()["next_cursor"].is_null());
    let first_data = first.json();
    let second_data = second.json();
    let mut ids = std::collections::BTreeSet::new();
    for row in first_data["data"]
        .as_array()
        .unwrap()
        .iter()
        .chain(second_data["data"].as_array().unwrap())
    {
        assert!(ids.insert(row["id"].as_str().unwrap()));
        assert!(matches!(row["original_location"].as_str(), Some("/A" | "/B")));
    }
    assert_eq!(ids.len(), 53);
    Ok(())
}

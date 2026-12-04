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
    use app::support::catalog::{Edit, create_directory, edit_directory};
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

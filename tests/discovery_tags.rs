use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};

async fn create_folder(app: &Application, user: &User, name: &str, parent: Option<&str>) -> i64 {
    let response = app
        .post("/directories")
        .acting_as(user)
        .json(json!({ "name": name, "parent_id": parent }))
        .await;
    response.assert_created();
    response.json()["id"].as_str().unwrap().parse().unwrap()
}

async fn create_verified_file(owner: i64, parent: Option<i64>, name: &str, seq: i64) -> laravel::Result<i64> {
    let session = match db::query!(
        "SELECT id FROM telegram_sessions WHERE user_id = {owner} AND telegram_account_id = {owner} LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => db::query!(
            "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
             VALUES({owner},'personal','authorized',{owner},'synthetic')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .unwrap()
        .try_get::<i64>("id")?,
    };

    let pub_key = format!("tag-fixture-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},12,12,12,12,1,1,'completed',{pub_key},'synthetic',decode(repeat('00',32),'hex'),decode(repeat('00',32),'hex'),12,clock_timestamp(),'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO telegram_upload_bindings(transfer_id,user_id,session_id,account_id,dc_id)
         VALUES({transfer},{owner},{session},{owner},2)"
    )
    .insert()
    .await?;

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,'text/plain'
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         VALUES({owner},{transfer},{parent},{name})
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(id)
}

fn search_url(spec: Value) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("spec", &spec.to_string());
    format!("/search/results?{}", query.finish())
}

#[laravel::test]
async fn tag_crud_categories_colors_hierarchy_and_cycles(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;

    app.get("/tags")
        .header("Accept", "application/json")
        .await
        .assert_status(401);

    app.post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "BadColor", "color": "neon-pink" }))
        .await
        .assert_status(422);

    let root_resp = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Work", "category": "Projects", "color": "sky" }))
        .await;
    root_resp.assert_created();
    let root_id: i64 = root_resp.json()["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(root_resp.json()["category"], "Projects");
    assert_eq!(root_resp.json()["color"], "sky");

    // Child tag under root_id
    let child_resp = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Invoices", "parent_id": root_id, "category": "Finance", "color": "emerald" }))
        .await;
    child_resp.assert_created();
    let child_id: i64 = child_resp.json()["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(child_resp.json()["parent_id"], root_id.to_string());

    // Foreign user cannot attach under user's tag
    app.post("/tags")
        .acting_as(&other)
        .json(json!({ "name": "Work", "parent_id": root_id }))
        .await
        .assert_not_found();

    // Cycle rejection: reparent root under child -> 409
    app.patch(format!("/tags/{root_id}"))
        .acting_as(&user)
        .json(json!({ "parent_id": child_id }))
        .await
        .assert_status(409);

    // Self cycle rejection -> 409
    app.patch(format!("/tags/{root_id}"))
        .acting_as(&user)
        .json(json!({ "parent_id": root_id }))
        .await
        .assert_status(409);

    // Max depth 8 enforcement
    let mut parent = child_id; // depth 2
    for depth in 3..=8 {
        let resp = app
            .post("/tags")
            .acting_as(&user)
            .json(json!({ "name": format!("Level-{depth}"), "parent_id": parent }))
            .await;
        resp.assert_created();
        parent = resp.json()["id"].as_str().unwrap().parse().unwrap();
    }
    app.post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "TooDeep", "parent_id": parent }))
        .await
        .assert_status(422);

    // Clear parent_id, category, color via null on PATCH
    let cleared = app
        .patch(format!("/tags/{child_id}"))
        .acting_as(&user)
        .json(json!({ "name": "Receipts", "parent_id": null, "category": null, "color": null }))
        .await;
    cleared.assert_ok();
    assert_eq!(cleared.json()["name"], "Receipts");
    assert!(cleared.json()["parent_id"].is_null());
    assert!(cleared.json()["category"].is_null());
    assert!(cleared.json()["color"].is_null());

    // List and delete
    let listed = app.get("/tags").acting_as(&user).await;
    listed.assert_ok();
    assert!(listed.json()["data"].as_array().unwrap().len() >= 8);

    app.delete(format!("/tags/{child_id}"))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.delete(format!("/tags/{child_id}"))
        .acting_as(&user)
        .await
        .assert_ok();
    app.delete(format!("/tags/{child_id}"))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn aliases_merging_and_duplicate_cleanup(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();

    let t1 = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Finance" }))
        .await;
    t1.assert_created();
    let t1_id: i64 = t1.json()["id"].as_str().unwrap().parse().unwrap();

    let t2 = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Billing" }))
        .await;
    t2.assert_created();
    let t2_id: i64 = t2.json()["id"].as_str().unwrap().parse().unwrap();

    let child_of_t2 = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Tax2026", "parent_id": t2_id }))
        .await;
    child_of_t2.assert_created();
    let child_id: i64 = child_of_t2.json()["id"].as_str().unwrap().parse().unwrap();

    // Alias collision with existing tag name or alias -> 409
    app.post(format!("/tags/{t1_id}/aliases"))
        .acting_as(&user)
        .json(json!({ "alias": "billing" }))
        .await
        .assert_status(409);

    let aliased = app
        .post(format!("/tags/{t2_id}/aliases"))
        .acting_as(&user)
        .json(json!({ "alias": "Invoicing" }))
        .await;
    aliased.assert_ok();
    assert_eq!(aliased.json()["aliases"], json!(["Invoicing"]));

    // Duplicate tag name colliding with alias -> 409
    app.post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "invoicing" }))
        .await
        .assert_status(409);

    // Assign t2 to a file, t1 to another, merge t2 -> t1
    let f1 = create_verified_file(owner, None, "f1.txt", 1).await?;
    let f2 = create_verified_file(owner, None, "f2.txt", 2).await?;
    app.post("/tags/bulk-assign")
        .acting_as(&user)
        .json(json!({ "tag_ids": [t1_id], "items": [{ "kind": "file", "id": f1 }] }))
        .await
        .assert_ok();
    app.post("/tags/bulk-assign")
        .acting_as(&user)
        .json(json!({ "tag_ids": [t2_id], "items": [{ "kind": "file", "id": f1 }, { "kind": "file", "id": f2 }] }))
        .await
        .assert_ok();

    // Self-merge -> 422
    app.post(format!("/tags/{t1_id}/merge"))
        .acting_as(&user)
        .json(json!({ "target_id": t1_id }))
        .await
        .assert_status(422);

    // Parent-into-descendant merge -> 409
    app.post(format!("/tags/{t2_id}/merge"))
        .acting_as(&user)
        .json(json!({ "target_id": child_id }))
        .await
        .assert_status(409);

    // Valid merge t2 -> t1 transfers items, aliases (including "Billing"), and reparents child_of_t2
    let merged = app
        .post(format!("/tags/{t2_id}/merge"))
        .acting_as(&user)
        .json(json!({ "target_id": t1_id }))
        .await;
    merged.assert_ok();
    assert_eq!(merged.json()["item_count"], 2);
    assert_eq!(merged.json()["aliases"], json!(["Billing", "Invoicing"]));

    // Verify child_of_t2 now has parent_id = t1_id
    let list = app.get("/tags").acting_as(&user).await;
    list.assert_ok();
    let child_str = child_id.to_string();
    let child_entry = list.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == child_str.as_str())
        .unwrap()
        .clone();
    assert_eq!(child_entry["parent_id"], t1_id.to_string());

    // Remove alias
    let removed = app
        .delete(format!("/tags/{t1_id}/aliases"))
        .acting_as(&user)
        .json(json!({ "alias": "Invoicing" }))
        .await;
    removed.assert_ok();
    assert_eq!(removed.json()["aliases"], json!(["Billing"]));

    // Simulate legacy duplicate where an independent tag matches an alias on t1, then run cleanup-duplicates
    let dup_id = db::query!(
        "INSERT INTO discovery_tags (user_id, name, normalized_name)
         VALUES ({owner}, 'Money', roxi_search_normalize('Money'))
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;
    db::query!(
        "INSERT INTO discovery_tag_aliases (user_id, tag_id, alias, normalized_alias)
         VALUES ({owner}, {t1_id}, 'Money', roxi_search_normalize('Money'))"
    )
    .insert()
    .await?;
    let f3 = create_verified_file(owner, None, "f3.txt", 3).await?;
    app.post("/tags/bulk-assign")
        .acting_as(&user)
        .json(json!({ "tag_ids": [dup_id], "items": [{ "kind": "file", "id": f3 }] }))
        .await
        .assert_ok();

    let cleanup = app.post("/tags/cleanup-duplicates").acting_as(&user).await;
    cleanup.assert_ok();
    assert_eq!(cleanup.json()["merged_tags"], 1);
    assert_eq!(cleanup.json()["reassigned_items"], 1);

    Ok(())
}

#[laravel::test]
async fn bulk_assign_unassign_and_and_or_not_tag_search(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let other_owner = i64::try_from(other.id).unwrap();

    let folder_id = create_folder(&app, &user, "ReportsFolder", None).await;
    let f1 = create_verified_file(owner, None, "alpha.txt", 10).await?;
    let f2 = create_verified_file(owner, None, "beta.txt", 11).await?;
    let foreign_file = create_verified_file(other_owner, None, "foreign.txt", 12).await?;

    let t_urgent = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Urgent" }))
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();
    app.post(format!("/tags/{t_urgent}/aliases"))
        .acting_as(&user)
        .json(json!({ "alias": "Priority" }))
        .await
        .assert_ok();

    let t_archive = app
        .post("/tags")
        .acting_as(&user)
        .json(json!({ "name": "Archive" }))
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();

    // Foreign item rejected
    app.post("/tags/bulk-assign")
        .acting_as(&user)
        .json(json!({ "tag_ids": [t_urgent], "items": [{ "kind": "file", "id": foreign_file }] }))
        .await
        .assert_not_found();

    // Assign Urgent to f1, f2, and folder_id; assign Archive only to f2
    let assign1 = app
        .post("/tags/bulk-assign")
        .acting_as(&user)
        .json(json!({
            "tag_ids": [t_urgent],
            "items": [
                { "kind": "file", "id": f1 },
                { "kind": "file", "id": f2 },
                { "kind": "directory", "id": folder_id }
            ]
        }))
        .await;
    assign1.assert_ok();
    assert_eq!(assign1.json()["assigned"], 3);

    let assign2 = app
        .post("/tags/bulk-assign")
        .acting_as(&user)
        .json(json!({
            "tag_ids": [t_archive],
            "items": [{ "kind": "file", "id": f2 }]
        }))
        .await;
    assign2.assert_ok();
    assert_eq!(assign2.json()["assigned"], 1);

    // AND tag filter via alias + real tag -> matches only f2
    app.get(search_url(
        json!({ "tags": ["priority", "archive"], "tag_mode": "all" }),
    ))
    .acting_as(&user)
    .await
    .assert_ok()
    .assert_json_count_at("data", 1)
    .assert_json_path("data.0.id", f2.to_string());

    // OR tag filter -> matches f1, f2, and folder_id
    app.get(search_url(json!({ "tags": ["urgent", "archive"], "tag_mode": "any" })))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 3);

    // NOT tag filter via exclude_tags -> Urgent AND NOT Archive matches f1 and folder_id
    app.get(search_url(json!({ "tags": ["urgent"], "exclude_tags": ["archive"] })))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);

    // Condition::Tag with negate inside AND/OR tree -> Urgent AND NOT Archive (files only -> f1)
    app.get(search_url(json!({
        "kind": "file",
        "conditions": {
            "op": "all",
            "rules": [
                { "op": "tag", "value": "Priority" },
                { "op": "tag", "value": "Archive", "negate": true }
            ]
        }
    })))
    .acting_as(&user)
    .await
    .assert_ok()
    .assert_json_count_at("data", 1)
    .assert_json_path("data.0.id", f1.to_string());

    // Foreign user gets 0 results
    app.get(search_url(json!({ "tags": ["urgent"], "tag_mode": "any" })))
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    // Bulk unassign
    let unassign = app
        .post("/tags/bulk-unassign")
        .acting_as(&user)
        .json(json!({
            "tag_ids": [t_urgent],
            "items": [{ "kind": "file", "id": f1 }, { "kind": "directory", "id": folder_id }]
        }))
        .await;
    unassign.assert_ok();
    assert_eq!(unassign.json()["unassigned"], 2);

    app.get(search_url(json!({ "tags": ["urgent"], "tag_mode": "any" })))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", f2.to_string());

    Ok(())
}

#[laravel::test]
async fn tag_explorer_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/tags/explorer").await.assert_status(401);
    app.get("/tags/explorer")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/tags/explorer")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Tags/Index");

    Ok(())
}

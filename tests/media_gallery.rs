use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn create_gallery_fixture_file(
    owner: i64,
    name: &str,
    mime_type: &str,
    favorite: bool,
    trashed: bool,
    seq: i64,
) -> laravel::Result<i64> {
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

    let pub_key = format!("gallery-fixture-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},2048,2048,2048,2048,1,1,'completed',{pub_key},'synthetic',decode(repeat('55',32),'hex'),decode(repeat('55',32),'hex'),2048,clock_timestamp(),'synthetic')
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
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,{mime_type}
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name,favorite,deleted_at)
         VALUES({owner},{transfer},NULL,{name},{favorite},CASE WHEN {trashed} THEN clock_timestamp() ELSE NULL END)
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(file_id)
}

#[laravel::test]
async fn gallery_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/gallery").await.assert_status(401);
    app.get("/gallery")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/gallery")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Gallery/Index")
        .equals("offline_owner", user.id.to_string());

    Ok(())
}

#[laravel::test]
async fn gallery_index_enforces_owner_isolation_media_filter_and_excludes_trashed_or_non_media(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let stranger_id = i64::try_from(stranger.id)?;

    let photo_id = create_gallery_fixture_file(owner_id, "sunset.png", "image/png", true, false, 1).await?;
    let video_id = create_gallery_fixture_file(owner_id, "clip.mp4", "video/mp4", false, false, 2).await?;
    let _text_id = create_gallery_fixture_file(owner_id, "notes.txt", "text/plain", false, false, 3).await?;
    let _trashed_id = create_gallery_fixture_file(owner_id, "deleted.jpg", "image/jpeg", false, true, 4).await?;
    let _foreign_id = create_gallery_fixture_file(stranger_id, "foreign.png", "image/png", false, false, 5).await?;

    app.get("/media/gallery").await.assert_status(401);
    app.get("/media/gallery?kind=audio")
        .acting_as(&owner)
        .await
        .assert_status(422);

    let all = app.get("/media/gallery").acting_as(&owner).await;
    all.assert_ok();
    assert_eq!(all.json()["total"].as_i64(), Some(2));
    assert_eq!(all.json()["data"][0]["current_version"].as_i64(), Some(1));
    assert_eq!(all.json()["data"][0]["sha256"].as_str(), Some("55".repeat(32).as_str()));
    let ids: Vec<String> = all.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.contains(&photo_id.to_string()));
    assert!(ids.contains(&video_id.to_string()));

    let images = app.get("/media/gallery?kind=image").acting_as(&owner).await;
    images.assert_ok();
    assert_eq!(images.json()["total"].as_i64(), Some(1));
    assert_eq!(images.json()["data"][0]["name"].as_str(), Some("sunset.png"));

    let videos = app.get("/media/gallery?kind=video").acting_as(&owner).await;
    videos.assert_ok();
    assert_eq!(videos.json()["total"].as_i64(), Some(1));
    assert_eq!(videos.json()["data"][0]["name"].as_str(), Some("clip.mp4"));

    let favs = app.get("/media/gallery?favorite=true").acting_as(&owner).await;
    favs.assert_ok();
    assert_eq!(favs.json()["total"].as_i64(), Some(1));
    assert_eq!(
        favs.json()["data"][0]["id"].as_str(),
        Some(photo_id.to_string().as_str())
    );

    let search = app.get("/media/gallery?q=clip").acting_as(&owner).await;
    search.assert_ok();
    assert_eq!(search.json()["total"].as_i64(), Some(1));

    // Stranger receives empty gallery.
    let stranger_res = app.get("/media/gallery").acting_as(&stranger).await;
    stranger_res.assert_ok();
    assert_eq!(stranger_res.json()["total"].as_i64(), Some(1));
    assert_eq!(stranger_res.json()["data"][0]["name"].as_str(), Some("foreign.png"));
    assert_ne!(
        stranger_res.json()["data"][0]["id"].as_str(),
        Some(photo_id.to_string().as_str())
    );

    // Can toggle favorite via PATCH /files/{id}/favorite and see reflected in gallery.
    app.patch(format!("/files/{video_id}/favorite"))
        .acting_as(&owner)
        .json(json!({ "favorite": true }))
        .await
        .assert_ok();
    let favs_after = app.get("/media/gallery?favorite=true").acting_as(&owner).await;
    favs_after.assert_ok();
    assert_eq!(favs_after.json()["total"].as_i64(), Some(2));

    Ok(())
}

use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn create_verified_audio_file(owner: i64, name: &str, seq: i64) -> laravel::Result<i64> {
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

    let pub_key = format!("media-fixture-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},4096,4096,4096,4096,1,1,'completed',{pub_key},'synthetic',decode(repeat('44',32),'hex'),decode(repeat('44',32),'hex'),4096,clock_timestamp(),'synthetic')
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
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,'audio/mpeg'
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         VALUES({owner},{transfer},NULL,{name})
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(file_id)
}

async fn create_protected_audio_transfer(owner: i64) -> laravel::Result<i64> {
    let envelope = json!({
        "version": 1,
        "salt": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        "iv": "BBBBBBBBBBBBBBBB",
        "ciphertext": "Q2xhc3NpZmllZCBzZWNyZXQ="
    })
    .to_string();

    let id = db::query!(
        "INSERT INTO upload_transfers(
            user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,
            state,tus_enabled,tus_expires_at,tus_metadata,
            protected_header,expected_ciphertext_sha256,protected_filename,protected_metadata,protected_plaintext_mime
        )
        VALUES(
            {owner},1024,0,0,524288,1,1,
            'queued',true,clock_timestamp() + interval '1 day','',
            decode('524f584946303031' || repeat('07',56),'hex'),
            decode(repeat('ab',32),'hex'),
            'secret_audio_01',
            CAST({envelope} AS jsonb),
            NULL
        )
        RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(id)
}

#[laravel::test]
async fn chat_and_channel_incremental_discovery_deduplicates_tracks_and_enforces_owner_isolation(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    app.get("/media/tracks").await.assert_status(401);

    let chat = app
        .post("/media/chats")
        .acting_as(&owner)
        .json(json!({
            "peer_kind": "channel",
            "external_chat_id": "-1001234567890",
            "title": "Ambient Archives",
            "username": "ambient_archives"
        }))
        .await;
    chat.assert_created();
    let chat_id = chat.json()["id"].as_str().unwrap().to_owned();

    let fp1 = "a".repeat(64);
    let sync1 = app
        .post(format!("/media/chats/{chat_id}/sync"))
        .acting_as(&owner)
        .json(json!({
            "tracks": [
                {
                    "external_message_id": 10,
                    "fingerprint": fp1,
                    "title": "Midnight Signal",
                    "artist": "Kiasmos",
                    "album": "Live",
                    "genre": "Electronic",
                    "duration_seconds": 245,
                    "size_bytes": 5242880,
                    "mime_type": "audio/mpeg"
                },
                {
                    "external_message_id": 11,
                    "fingerprint": fp1,
                    "title": "Midnight Signal Reupload",
                    "artist": "Kiasmos",
                    "duration_seconds": 245,
                    "size_bytes": 5242880
                },
                {
                    "external_message_id": 12,
                    "title": "Harbor Echo",
                    "artist": "Olafur",
                    "genre": "Ambient",
                    "duration_seconds": 190,
                    "size_bytes": 3145728
                }
            ]
        }))
        .await;
    sync1.assert_ok();
    assert_eq!(sync1.json()["inserted"].as_i64(), Some(2));
    assert_eq!(sync1.json()["duplicates_skipped"].as_i64(), Some(1));
    assert_eq!(sync1.json()["chat"]["last_synced_message_id"].as_i64(), Some(12));
    assert_eq!(sync1.json()["chat"]["synced_track_count"].as_i64(), Some(2));

    // Incremental sync skips messages <= cursor 12 while inserting new message 15.
    let sync2 = app
        .post(format!("/media/chats/{chat_id}/sync"))
        .acting_as(&owner)
        .json(json!({
            "tracks": [
                {
                    "external_message_id": 12,
                    "title": "Harbor Echo",
                    "artist": "Olafur",
                    "duration_seconds": 190,
                    "size_bytes": 3145728
                },
                {
                    "external_message_id": 15,
                    "title": "Dawn Chorus",
                    "artist": "Thom",
                    "genre": "Electronic",
                    "duration_seconds": 300,
                    "size_bytes": 6291456
                }
            ]
        }))
        .await;
    sync2.assert_ok();
    assert_eq!(sync2.json()["inserted"].as_i64(), Some(1));
    assert_eq!(sync2.json()["skipped_before_cursor"].as_i64(), Some(1));
    assert_eq!(sync2.json()["chat"]["last_synced_message_id"].as_i64(), Some(15));
    assert_eq!(sync2.json()["chat"]["synced_track_count"].as_i64(), Some(3));

    // Stranger cannot see or sync owner's chat.
    app.post(format!("/media/chats/{chat_id}/sync"))
        .acting_as(&stranger)
        .json(json!({ "tracks": [{ "external_message_id": 99, "title": "Steal" }] }))
        .await
        .assert_not_found();

    let chats = app.get("/media/chats").acting_as(&owner).await;
    chats.assert_ok();
    assert_eq!(chats.json()["data"].as_array().unwrap().len(), 1);

    let page1 = app
        .get("/media/tracks?per_page=2&page=1&sort=title")
        .acting_as(&owner)
        .await;
    page1.assert_ok();
    assert_eq!(page1.json()["total"].as_i64(), Some(3));
    assert_eq!(page1.json()["has_more"].as_bool(), Some(true));
    assert_eq!(page1.json()["data"][0]["title"].as_str(), Some("Dawn Chorus"));

    let page2 = app
        .get("/media/tracks?per_page=2&page=2&sort=title")
        .acting_as(&owner)
        .await;
    page2.assert_ok();
    assert_eq!(page2.json()["has_more"].as_bool(), Some(false));
    assert_eq!(page2.json()["data"].as_array().unwrap().len(), 1);

    let stranger_tracks = app.get("/media/tracks").acting_as(&stranger).await;
    stranger_tracks.assert_ok();
    assert_eq!(stranger_tracks.json()["total"].as_i64(), Some(0));

    Ok(())
}

#[laravel::test]
async fn storage_tracks_reject_protected_files_support_tags_search_ratings_and_stats(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let plain_file = create_verified_audio_file(owner_id, "nocturne.mp3", 1).await?;
    let encrypted_file = create_protected_audio_transfer(owner_id).await?;

    // Protected/encrypted file must fail closed before entering server search index.
    app.post("/media/tracks/from-file")
        .acting_as(&owner)
        .json(json!({
            "file_id": encrypted_file,
            "title": "Secret Audio"
        }))
        .await
        .assert_status(422);

    let track_res = app
        .post("/media/tracks/from-file")
        .acting_as(&owner)
        .json(json!({
            "file_id": plain_file,
            "title": "Nocturne in E",
            "artist": "Chopin Ensemble",
            "album": "Night Works",
            "genre": "Classical",
            "duration_seconds": 310
        }))
        .await;
    track_res.assert_created();
    let track_id = track_res.json()["id"].as_str().unwrap().to_owned();

    // Favorites and 1..=5 ratings.
    app.patch(format!("/media/tracks/{track_id}/preferences"))
        .acting_as(&owner)
        .json(json!({ "rating": 6 }))
        .await
        .assert_status(422);

    let rated = app
        .patch(format!("/media/tracks/{track_id}/preferences"))
        .acting_as(&owner)
        .json(json!({ "favorite": true, "rating": 5 }))
        .await;
    rated.assert_ok();
    assert_eq!(rated.json()["favorite"].as_bool(), Some(true));
    assert_eq!(rated.json()["rating"].as_i64(), Some(5));

    // Track tags using canonical discovery_tags + alias search.
    let tag_res = app
        .post("/tags")
        .acting_as(&owner)
        .json(json!({ "name": "LateNight", "category": "mood", "color": "violet" }))
        .await;
    tag_res.assert_created();
    let tag_id: i64 = tag_res.json()["id"].as_str().unwrap().parse().unwrap();

    app.post(format!("/tags/{tag_id}/aliases"))
        .acting_as(&owner)
        .json(json!({ "alias": "midnight-study" }))
        .await
        .assert_ok();

    let tagged = app
        .post(format!("/media/tracks/{track_id}/tags"))
        .acting_as(&owner)
        .json(json!({ "tag_ids": [tag_id] }))
        .await;
    tagged.assert_ok();
    assert_eq!(tagged.json()["tags"], json!(["LateNight"]));

    // Search via tag alias, query string, favorite, min_rating.
    let found = app
        .get("/media/tracks?tag=midnight-study&favorite=true&min_rating=4&q=nocturne")
        .acting_as(&owner)
        .await;
    found.assert_ok();
    assert_eq!(found.json()["total"].as_i64(), Some(1));
    assert_eq!(found.json()["data"][0]["id"].as_str(), Some(track_id.as_str()));

    // Playback events and listening statistics.
    app.post(format!("/media/tracks/{track_id}/plays"))
        .acting_as(&owner)
        .json(json!({ "listened_seconds": 100, "completed": true, "skipped": true }))
        .await
        .assert_status(422);

    app.post(format!("/media/tracks/{track_id}/plays"))
        .acting_as(&owner)
        .json(json!({ "listened_seconds": 310, "completed": true }))
        .await
        .assert_ok();
    app.post(format!("/media/tracks/{track_id}/plays"))
        .acting_as(&owner)
        .json(json!({ "listened_seconds": 45, "skipped": true }))
        .await
        .assert_ok();

    let stats = app.get("/media/stats").acting_as(&owner).await;
    stats.assert_ok();
    assert_eq!(stats.json()["total_plays"].as_i64(), Some(2));
    assert_eq!(stats.json()["total_listened_seconds"].as_i64(), Some(355));
    assert_eq!(stats.json()["unique_tracks_played"].as_i64(), Some(1));
    assert_eq!(stats.json()["completed_plays"].as_i64(), Some(1));
    assert_eq!(stats.json()["skipped_plays"].as_i64(), Some(1));
    assert_eq!(stats.json()["completion_rate_pct"].as_i64(), Some(50));
    assert_eq!(stats.json()["top_tracks"].as_array().unwrap().len(), 1);
    assert_eq!(stats.json()["recent_events"].as_array().unwrap().len(), 2);

    Ok(())
}

#[laravel::test]
async fn music_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/music").await.assert_status(401);
    app.get("/music")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/music")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Music/Index");

    Ok(())
}

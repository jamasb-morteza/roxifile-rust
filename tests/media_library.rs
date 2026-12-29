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

#[laravel::test]
async fn track_dossier_crud_lrc_lyrics_and_owner_isolation(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let file_id = create_verified_audio_file(owner_id, "saffron_rain.mp3", 101).await?;
    let track_res = app
        .post("/media/tracks/from-file")
        .acting_as(&owner)
        .json(json!({
            "file_id": file_id,
            "title": "Saffron Rain",
            "artist": "Ensemble Tehran",
            "album": "Autumn Tape",
            "genre": "Fusion",
            "duration_seconds": 215
        }))
        .await;
    track_res.assert_created();
    let track_id = track_res.json()["id"].as_str().unwrap().to_owned();

    // Validation guards.
    app.put(format!("/media/tracks/{track_id}/dossier"))
        .acting_as(&owner)
        .json(json!({ "release_year": 1700 }))
        .await
        .assert_status(422);

    app.put(format!("/media/tracks/{track_id}/dossier"))
        .acting_as(&owner)
        .json(json!({ "lyrics_format": "srt" }))
        .await
        .assert_status(422);

    let saved = app
        .put(format!("/media/tracks/{track_id}/dossier"))
        .acting_as(&owner)
        .json(json!({
            "is_public_showcase": false,
            "headline": "Recorded live in one rainy evening",
            "story": "An improvised session blending kamancheh with warm analog delay.",
            "artist_bio": "Ensemble Tehran focuses on nocturnal acoustic fusion.",
            "fun_facts": ["First take was kept untouched.", "Rain on the skylight is audible at 01:12."],
            "credits": [
                { "role": "Kamancheh", "name": "Sara" },
                { "role": "Mixing", "name": "Arash" }
            ],
            "release_year": 2024,
            "mood": "Nocturnal",
            "instruments": "Kamancheh, Rhodes, Tape Delay",
            "lyrics": "[00:05.00] Rain falls gently\n[00:14.25] Amber lights fade",
            "lyrics_format": "lrc"
        }))
        .await;
    saved.assert_ok();
    assert_eq!(saved.json()["dossier"]["is_public_showcase"].as_bool(), Some(false));
    assert_eq!(saved.json()["dossier"]["has_lyrics"].as_bool(), Some(true));
    assert_eq!(saved.json()["dossier"]["lyrics_format"].as_str(), Some("lrc"));
    assert_eq!(saved.json()["dossier"]["fun_facts"].as_array().unwrap().len(), 2);
    assert_eq!(saved.json()["dossier"]["credits"].as_array().unwrap().len(), 2);
    assert_eq!(saved.json()["dossier"]["release_year"].as_i64(), Some(2024));
    assert_eq!(saved.json()["dossier"]["can_play"].as_bool(), Some(true));

    // Library listing exposes summary flags without loading full story bodies.
    let list = app.get("/media/tracks").acting_as(&owner).await;
    list.assert_ok();
    assert_eq!(list.json()["data"][0]["has_lyrics"].as_bool(), Some(true));
    assert_eq!(list.json()["data"][0]["has_dossier"].as_bool(), Some(true));
    assert_eq!(list.json()["data"][0]["is_public_showcase"].as_bool(), Some(false));

    // Private dossier is invisible to strangers and absent from public showcase.
    app.get(format!("/media/tracks/{track_id}/dossier"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    let showcase = app.get("/media/showcase").acting_as(&stranger).await;
    showcase.assert_ok();
    assert_eq!(showcase.json()["total"].as_i64(), Some(0));

    // Owner preference updates sync into showcase reactions and dossier summary.
    app.patch(format!("/media/tracks/{track_id}/preferences"))
        .acting_as(&owner)
        .json(json!({ "favorite": true, "rating": 4 }))
        .await
        .assert_ok();
    let synced = app
        .get(format!("/media/tracks/{track_id}/dossier"))
        .acting_as(&owner)
        .await;
    synced.assert_ok();
    assert_eq!(synced.json()["dossier"]["actor_liked"].as_bool(), Some(true));
    assert_eq!(synced.json()["dossier"]["actor_rating"].as_i64(), Some(4));
    assert!(synced.json()["dossier"]["like_count"].as_i64().unwrap_or(0) >= 1);

    Ok(())
}

#[laravel::test]
async fn protected_track_blocks_public_showcase_and_ai_draft_and_draft_requires_consent(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    // Chat-sourced track masquerading with ROXIF001 encrypted mime type.
    let chat = app
        .post("/media/chats")
        .acting_as(&owner)
        .json(json!({
            "peer_kind": "channel",
            "external_chat_id": "-10099887766",
            "title": "Protected Channel"
        }))
        .await;
    chat.assert_created();
    let chat_id = chat.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/media/chats/{chat_id}/sync"))
        .acting_as(&owner)
        .json(json!({
            "tracks": [{
                "external_message_id": 1,
                "title": "vault_track.roxif",
                "artist": "Hidden",
                "duration_seconds": 120,
                "size_bytes": 2048,
                "mime_type": "application/x-roxifile-encrypted"
            }]
        }))
        .await
        .assert_ok();
    let protected_track_id = app.get("/media/tracks").acting_as(&owner).await.json()["data"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Protected track cannot publish to public showcase or send metadata to AI drafting.
    app.put(format!("/media/tracks/{protected_track_id}/dossier"))
        .acting_as(&owner)
        .json(json!({ "is_public_showcase": true, "headline": "Should fail" }))
        .await
        .assert_status(422);

    app.post(format!("/media/tracks/{protected_track_id}/dossier/draft"))
        .acting_as(&owner)
        .json(json!({ "locale": "fa" }))
        .await
        .assert_status(422);

    // Ordinary track requires AI consent or enabled preference before drafting.
    let file_id = create_verified_audio_file(owner_id, "amber_dusk.mp3", 102).await?;
    let plain_track_id = app
        .post("/media/tracks/from-file")
        .acting_as(&owner)
        .json(json!({
            "file_id": file_id,
            "title": "Amber Dusk",
            "artist": "Nava",
            "genre": "Ambient",
            "duration_seconds": 180
        }))
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    app.post(format!("/media/tracks/{plain_track_id}/dossier/draft"))
        .acting_as(&owner)
        .json(json!({ "locale": "en" }))
        .await
        .assert_status(403);

    // Opt in via Consent Center (ai_processing v1) -> local_template fallback succeeds cleanly.
    app.put("/account/consent-center/purposes/ai_processing")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1 }))
        .await
        .assert_ok();

    let draft = app
        .post(format!("/media/tracks/{plain_track_id}/dossier/draft"))
        .acting_as(&owner)
        .json(json!({ "locale": "fa" }))
        .await;
    draft.assert_ok();
    assert_eq!(draft.json()["source"].as_str(), Some("local_template"));
    assert!(draft.json()["headline"].as_str().unwrap().contains("Amber Dusk"));
    assert_eq!(draft.json()["fun_facts"].as_array().unwrap().len(), 3);

    Ok(())
}

#[laravel::test]
async fn public_showcase_strips_private_ids_supports_reactions_comments_and_account_deletion(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let listener = User::factory().create().await?;
    let bystander = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let listener_id = i64::try_from(listener.id)?;

    let cover_file_id = create_verified_audio_file(owner_id, "cover_placeholder.mp3", 201).await?;
    let audio_file_id = create_verified_audio_file(owner_id, "horizon_line.mp3", 202).await?;
    let track_id = app
        .post("/media/tracks/from-file")
        .acting_as(&owner)
        .json(json!({
            "file_id": audio_file_id,
            "title": "Horizon Line",
            "artist": "Mina",
            "album": "Seaward",
            "genre": "Indie",
            "duration_seconds": 240
        }))
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let track_id_i64: i64 = track_id.parse().unwrap();
    db::query!("UPDATE media_tracks SET cover_file_id = {cover_file_id} WHERE id = {track_id_i64}")
        .update()
        .await?;

    app.put(format!("/media/tracks/{track_id}/dossier"))
        .acting_as(&owner)
        .json(json!({
            "is_public_showcase": true,
            "headline": "A coastal sunrise anthem",
            "story": "Written beside the Caspian coast in early spring.",
            "mood": "Hopeful",
            "lyrics": "Sea air and morning light"
        }))
        .await
        .assert_ok();

    // Non-owner sees the public showcase entry without private cover_file_id or playback permission.
    let list = app
        .get("/media/showcase?q=horizon&genre=Indie&mood=Hopeful")
        .acting_as(&listener)
        .await;
    list.assert_ok();
    assert_eq!(list.json()["total"].as_i64(), Some(1));
    let item = &list.json()["data"][0];
    assert_eq!(item["is_owner"].as_bool(), Some(false));
    assert_eq!(item["can_play"].as_bool(), Some(false));
    assert!(item["cover_file_id"].is_null());

    // Owner reaction syncs to media_tracks.{favorite,rating}.
    let owner_react = app
        .put(format!("/media/tracks/{track_id}/showcase-reaction"))
        .acting_as(&owner)
        .json(json!({ "liked": true, "rating": 5 }))
        .await;
    owner_react.assert_ok();
    assert_eq!(owner_react.json()["like_count"].as_i64(), Some(1));
    assert_eq!(owner_react.json()["rating_average"].as_f64(), Some(5.0));

    let owner_track = app.get("/media/tracks").acting_as(&owner).await;
    assert_eq!(owner_track.json()["data"][0]["favorite"].as_bool(), Some(true));
    assert_eq!(owner_track.json()["data"][0]["rating"].as_i64(), Some(5));

    // Listener reacts independently.
    let listener_react = app
        .put(format!("/media/tracks/{track_id}/showcase-reaction"))
        .acting_as(&listener)
        .json(json!({ "liked": true, "rating": 4 }))
        .await;
    listener_react.assert_ok();
    assert_eq!(listener_react.json()["like_count"].as_i64(), Some(2));
    assert_eq!(listener_react.json()["rating_count"].as_i64(), Some(2));
    assert_eq!(listener_react.json()["rating_average"].as_f64(), Some(4.5));

    // Timestamped comments & moderation.
    app.post(format!("/media/tracks/{track_id}/comments"))
        .acting_as(&listener)
        .json(json!({ "body": "   " }))
        .await
        .assert_status(422);

    let comment_res = app
        .post(format!("/media/tracks/{track_id}/comments"))
        .acting_as(&listener)
        .json(json!({ "body": "Love the guitar swell here", "timestamp_seconds": 68 }))
        .await;
    comment_res.assert_created();
    let comment_id = comment_res.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(comment_res.json()["timestamp_seconds"].as_i64(), Some(68));

    // Bystander cannot delete listener's comment.
    app.delete(format!("/media/tracks/{track_id}/comments/{comment_id}"))
        .acting_as(&bystander)
        .await
        .assert_not_found();

    // Track owner can moderate (delete) comment on their track.
    app.delete(format!("/media/tracks/{track_id}/comments/{comment_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    // Recreate a listener comment, then delete listener's account and confirm cleanup.
    app.post(format!("/media/tracks/{track_id}/comments"))
        .acting_as(&listener)
        .json(json!({ "body": "Second note" }))
        .await
        .assert_created();

    app.delete("/account")
        .acting_as(&listener)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_ok();

    let remaining_listener_reactions =
        db::query!("SELECT count(*)::bigint FROM media_track_showcase_reactions WHERE user_id = {listener_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(-1);
    let remaining_listener_comments =
        db::query!("SELECT count(*)::bigint FROM media_track_comments WHERE user_id = {listener_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(-1);
    assert_eq!(remaining_listener_reactions, 0);
    assert_eq!(remaining_listener_comments, 0);

    // Deleting track owner clears their dossier completely too.
    app.delete("/account")
        .acting_as(&owner)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_ok();
    let remaining_dossiers = db::query!("SELECT count(*)::bigint FROM media_track_dossiers WHERE user_id = {owner_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(-1);
    assert_eq!(remaining_dossiers, 0);

    Ok(())
}

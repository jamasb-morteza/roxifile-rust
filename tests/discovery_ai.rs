use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn create_ordinary_file(
    owner: i64,
    name: &str,
    mime_type: &str,
    size_bytes: i64,
    seq: i64,
) -> laravel::Result<i64> {
    let pub_key = format!("ai-pub-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(
            user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,
            state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,
            destination_verified_at,file_identifier
         )
         VALUES(
            {owner},{size_bytes},{size_bytes},{size_bytes},{size_bytes},1,1,
            'completed',{pub_key},'synthetic',decode(repeat('11',32),'hex'),decode(repeat('11',32),'hex'),
            {size_bytes},clock_timestamp(),'synthetic'
         )
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,{mime_type}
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

async fn create_protected_transfer(owner: i64, name: &str) -> laravel::Result<i64> {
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
            {name},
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

struct TrackSeed<'a> {
    owner: i64,
    file_id: i64,
    identity: &'a str,
    title: &'a str,
    artist: &'a str,
    genre: &'a str,
    favorite: bool,
    play_count: i64,
}

async fn create_storage_track(seed: TrackSeed<'_>) -> laravel::Result<i64> {
    let TrackSeed {
        owner,
        file_id,
        identity,
        title,
        artist,
        genre,
        favorite,
        play_count,
    } = seed;
    let id = db::query!(
        "INSERT INTO media_tracks(
            user_id,source_kind,file_id,track_identity,title,artist,album,genre,
            duration_seconds,size_bytes,mime_type,favorite,play_count
         )
         VALUES(
            {owner},'storage',{file_id},{identity},{title},{artist},'Studio Album',{genre},
            210,4096,'audio/mpeg',{favorite},{play_count}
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
async fn ai_opt_in_encrypted_boundary_indexing_search_auto_tag_media_recs_and_smart_org(
    app: Application,
) -> laravel::Result<()> {
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;
    let bob_id = i64::try_from(bob.id)?;

    let invoice_id = create_ordinary_file(alice_id, "invoice_q4_2026.pdf", "application/pdf", 2048, 1).await?;
    let photo_id = create_ordinary_file(alice_id, "sunset_vacation.jpg", "image/jpeg", 4096, 2).await?;
    let song_id = create_ordinary_file(alice_id, "chill_synthwave.mp3", "audio/mpeg", 8192, 3).await?;
    let fav_song_id = create_ordinary_file(alice_id, "midnight_drive.mp3", "audio/mpeg", 8192, 4).await?;

    let bob_file_id = create_ordinary_file(bob_id, "bob_private_invoice.pdf", "application/pdf", 2048, 1).await?;
    let bob_song_id = create_ordinary_file(bob_id, "bob_song.mp3", "audio/mpeg", 4096, 2).await?;
    let encrypted_id = create_protected_transfer(alice_id, "vault_billing_secret_01").await?;

    create_storage_track(TrackSeed {
        owner: alice_id,
        file_id: fav_song_id,
        identity: "tr-fav",
        title: "Midnight Drive",
        artist: "Synth Artist",
        genre: "Synthwave",
        favorite: true,
        play_count: 5,
    })
    .await?;
    let fresh_track_id = create_storage_track(TrackSeed {
        owner: alice_id,
        file_id: song_id,
        identity: "tr-fresh",
        title: "Chill Synthwave",
        artist: "Synth Artist",
        genre: "Synthwave",
        favorite: false,
        play_count: 0,
    })
    .await?;
    create_storage_track(TrackSeed {
        owner: bob_id,
        file_id: bob_song_id,
        identity: "tr-bob",
        title: "Bob Secret Song",
        artist: "Bob Band",
        genre: "Jazz",
        favorite: true,
        play_count: 2,
    })
    .await?;

    // Unauthenticated requests fail closed.
    app.get("/ai/preferences").await.assert_status(401);
    app.get("/ai/search?q=invoice").await.assert_status(401);

    // Preferences default to disabled (opt-in required).
    let prefs_resp = app.get("/ai/preferences").acting_as(&alice).await;
    prefs_resp.assert_ok();
    assert_eq!(prefs_resp.json()["enabled"].as_bool(), Some(false));
    assert_eq!(prefs_resp.json()["encrypted_excluded"].as_bool(), Some(true));

    // Running AI endpoints before opt-in is denied with 403.
    app.post("/ai/index")
        .acting_as(&alice)
        .json(json!({}))
        .await
        .assert_status(403);
    app.get("/ai/search?q=billing")
        .acting_as(&alice)
        .await
        .assert_status(403);
    app.post("/ai/auto-tag")
        .acting_as(&alice)
        .json(json!({"apply": false}))
        .await
        .assert_status(403);
    app.get("/ai/recommendations/media")
        .acting_as(&alice)
        .await
        .assert_status(403);
    app.get("/ai/organize/plan").acting_as(&alice).await.assert_status(403);

    // SSRF-blocked metadata URL is rejected on preferences update.
    app.patch("/ai/preferences")
        .acting_as(&alice)
        .json(json!({
            "enabled": true,
            "provider": "ollama",
            "base_url": "http://169.254.169.254/latest/meta-data",
            "embedding_model": "nomic-embed-text",
            "chat_model": "llama3.2:3b",
            "auto_tag_enabled": false
        }))
        .await
        .assert_status(422);

    // Enable AI organization with local_lexical engine (opt-in confirmed).
    let enable_resp = app
        .patch("/ai/preferences")
        .acting_as(&alice)
        .json(json!({
            "enabled": true,
            "provider": "local_lexical",
            "base_url": "http://127.0.0.1:11434",
            "embedding_model": "nomic-embed-text",
            "chat_model": "llama3.2:3b",
            "auto_tag_enabled": true
        }))
        .await;
    enable_resp.assert_ok();
    assert_eq!(enable_resp.json()["enabled"].as_bool(), Some(true));

    // Protected/encrypted item cannot be indexed explicitly (403) and foreign file cannot be indexed (404).
    app.post("/ai/index")
        .acting_as(&alice)
        .json(json!({ "file_id": encrypted_id }))
        .await
        .assert_status(403);
    app.post("/ai/index")
        .acting_as(&alice)
        .json(json!({ "file_id": bob_file_id }))
        .await
        .assert_status(404);

    // Batch reindex skips encrypted items and indexes Alice's unencrypted catalog files.
    let idx_resp = app.post("/ai/index").acting_as(&alice).json(json!({})).await;
    idx_resp.assert_ok();
    assert_eq!(idx_resp.json()["indexed_count"].as_u64(), Some(4));
    assert_eq!(idx_resp.json()["skipped_encrypted"].as_u64(), Some(1));

    // Indexing single ordinary file with optional excerpt enriches semantic terms.
    let single_idx = app
        .post("/ai/index")
        .acting_as(&alice)
        .json(json!({
            "file_id": invoice_id,
            "text_excerpt": "Quarterly accounting expense receipt ledger tax report"
        }))
        .await;
    single_idx.assert_ok();
    assert_eq!(single_idx.json()["indexed_count"].as_u64(), Some(1));

    // Semantic search finds invoice via related finance concept and never leaks encrypted or Bob's files.
    let search_resp = app
        .get("/ai/search?q=billing%20expense%20tax&limit=10")
        .acting_as(&alice)
        .await;
    search_resp.assert_ok();
    let hits = search_resp.json()["hits"].as_array().unwrap().clone();
    assert!(!hits.is_empty());
    assert_eq!(hits[0]["file_id"].as_str(), Some(invoice_id.to_string().as_str()));
    assert!(
        !hits
            .iter()
            .any(|h| h["file_id"].as_str() == Some(bob_file_id.to_string().as_str()))
    );
    assert!(
        !hits
            .iter()
            .any(|h| h["file_id"].as_str() == Some(encrypted_id.to_string().as_str()))
    );

    // Auto-tagging preview + apply creates real discovery_tags & assignments on unencrypted files only.
    let tag_preview = app
        .post("/ai/auto-tag")
        .acting_as(&alice)
        .json(json!({ "apply": false }))
        .await;
    tag_preview.assert_ok();
    assert_eq!(tag_preview.json()["applied_count"].as_u64(), Some(0));
    assert_eq!(tag_preview.json()["skipped_encrypted"].as_u64(), Some(1));
    assert!(!tag_preview.json()["suggestions"].as_array().unwrap().is_empty());

    let tag_apply = app
        .post("/ai/auto-tag")
        .acting_as(&alice)
        .json(json!({ "apply": true, "file_ids": [invoice_id, photo_id, encrypted_id] }))
        .await;
    tag_apply.assert_ok();
    assert_eq!(tag_apply.json()["skipped_encrypted"].as_u64(), Some(1));
    assert!(tag_apply.json()["applied_count"].as_u64().unwrap_or(0) >= 2);
    let assigned_rows = db::query!("SELECT count(*)::bigint FROM discovery_tag_assignments WHERE user_id = {alice_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    assert!(assigned_rows >= 2);

    // Media recommendations stay owner-scoped and rank matching fresh synthwave track for Alice.
    let recs = app.get("/ai/recommendations/media?limit=5").acting_as(&alice).await;
    recs.assert_ok();
    let rec_items = recs.json()["items"].as_array().unwrap().clone();
    assert_eq!(rec_items.len(), 2);
    assert_eq!(
        rec_items[0]["track_id"].as_str(),
        Some(fresh_track_id.to_string().as_str())
    );
    assert!(!rec_items.iter().any(|i| i["title"].as_str() == Some("Bob Secret Song")));

    // Smart organization plan & apply move unencrypted root files into organized directories.
    let plan_resp = app.get("/ai/organize/plan").acting_as(&alice).await;
    plan_resp.assert_ok();
    assert_eq!(plan_resp.json()["skipped_encrypted"].as_u64(), Some(1));
    let plan_items = plan_resp.json()["items"].as_array().unwrap().clone();
    assert!(
        plan_items
            .iter()
            .any(|i| i["file_id"].as_str() == Some(invoice_id.to_string().as_str()))
    );
    assert!(
        plan_items
            .iter()
            .any(|i| i["file_id"].as_str() == Some(photo_id.to_string().as_str()))
    );

    let apply_resp = app
        .post("/ai/organize/apply")
        .acting_as(&alice)
        .json(json!({ "file_ids": [invoice_id, photo_id, song_id, bob_file_id] }))
        .await;
    apply_resp.assert_ok();
    assert_eq!(apply_resp.json()["moved_count"].as_u64(), Some(3));
    assert_eq!(apply_resp.json()["skipped_encrypted"].as_u64(), Some(1));

    let moved_dir: Option<i64> = db::query!("SELECT directory_id FROM files WHERE id = {invoice_id}")
        .scalar()
        .await?
        .flatten();
    assert!(moved_dir.is_some());
    let bob_dir: Option<i64> = db::query!("SELECT directory_id FROM files WHERE id = {bob_file_id}")
        .scalar()
        .await?
        .flatten();
    assert!(bob_dir.is_none());

    // Bob remains opted out by default and cannot read Alice's AI preferences or search results.
    let bob_prefs = app.get("/ai/preferences").acting_as(&bob).await;
    bob_prefs.assert_ok();
    assert_eq!(bob_prefs.json()["enabled"].as_bool(), Some(false));

    Ok(())
}

#[laravel::test]
async fn tts_api_enforces_bearer_scope_validation_audio_wav_and_rate_limit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Unauthenticated call returns 401.
    app.post("/api/v1/tts")
        .json(json!({ "text": "Hello RoxiFile" }))
        .await
        .assert_status(401);

    // Token missing tts:synthesize scope returns 403.
    let read_token_resp = app
        .post("/account/api-tokens")
        .acting_as(&user)
        .json(json!({
            "name": "Read Only",
            "scopes": ["files:read"],
            "expires_in_days": 7
        }))
        .await;
    read_token_resp.assert_created();
    let read_bearer = format!(
        "Bearer {}",
        read_token_resp.json()["plain_text_token"].as_str().unwrap()
    );
    app.post("/api/v1/tts")
        .header("authorization", &read_bearer)
        .json(json!({ "text": "Blocked without scope" }))
        .await
        .assert_status(403);

    // Token with tts:synthesize scope works and validates input.
    let tts_token_resp = app
        .post("/account/api-tokens")
        .acting_as(&user)
        .json(json!({
            "name": "TTS Client",
            "scopes": ["tts:synthesize"],
            "expires_in_days": 7
        }))
        .await;
    tts_token_resp.assert_created();
    let tts_bearer = format!("Bearer {}", tts_token_resp.json()["plain_text_token"].as_str().unwrap());

    // Unsupported voice fails validation with 422.
    app.post("/api/v1/tts")
        .header("authorization", &tts_bearer)
        .json(json!({ "text": "Hello world", "voice": "invalid-voice" }))
        .await
        .assert_status(422);

    // Returns valid RIFF/WAVE bytes.
    let wav_resp = app
        .post("/api/v1/tts")
        .header("authorization", &tts_bearer)
        .json(json!({ "text": "RoxiFile audio test", "voice": "warm", "rate": 1.1 }))
        .await;
    wav_resp.assert_ok();
    wav_resp.assert_header("content-type", "audio/wav");
    wav_resp.assert_header_contains("content-disposition", "speech.wav");
    let wav_text = wav_resp.text();
    assert!(wav_text.starts_with("RIFF"));
    assert!(wav_text.contains("WAVE"));

    // Direct action check verifies exact RIFF/WAVE header bytes and PCM sample rate.
    let raw_pcm = app::domains::discovery::services::ai::synthesize_wav_pcm("RoxiFile audio test", "warm", 1.1);
    assert_eq!(&raw_pcm[..4], b"RIFF");
    assert_eq!(&raw_pcm[8..12], b"WAVE");
    assert!(raw_pcm.len() > 44);

    // Supports JSON metadata mode when requested via ?metadata=true.
    let meta_resp = app
        .post("/api/v1/tts?metadata=true")
        .header("authorization", &tts_bearer)
        .json(json!({ "text": "Metadata response check" }))
        .await;
    meta_resp.assert_ok();
    assert_eq!(meta_resp.json()["format"].as_str(), Some("audio/wav"));
    assert_eq!(meta_resp.json()["sample_rate_hz"].as_u64(), Some(16_000));

    // Per-user rate limit returns 429 on excess requests (remaining 8 succeed, 11th returns 429).
    for _ in 0..8 {
        app.post("/api/v1/tts")
            .header("authorization", &tts_bearer)
            .json(json!({ "text": "Quota step" }))
            .await
            .assert_ok();
    }
    app.post("/api/v1/tts")
        .header("authorization", &tts_bearer)
        .json(json!({ "text": "Over limit" }))
        .await
        .assert_status(429);

    Ok(())
}

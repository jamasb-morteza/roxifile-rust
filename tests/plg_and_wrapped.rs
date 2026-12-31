use app::models::User;
use laravel::{Application, db, testing::prelude::*};
use serde_json::json;

async fn create_api_token(app: &Application, user: &User, scopes: &[&str]) -> laravel::Result<String> {
    let res = app
        .post("/account/api-tokens")
        .acting_as(user)
        .json(json!({
            "name": "PLG Test Client",
            "scopes": scopes,
        }))
        .await;
    res.assert_created();
    Ok(res.json()["plain_text_token"].as_str().unwrap().to_owned())
}

async fn create_verified_file(owner: i64, name: &str, size_bytes: i64, seq: i64) -> laravel::Result<i64> {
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

    let pub_key = format!("plg-fixture-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},{size_bytes},{size_bytes},{size_bytes},{size_bytes},1,1,'completed',{pub_key},'synthetic',decode(repeat('22',32),'hex'),decode(repeat('22',32),'hex'),{size_bytes},clock_timestamp(),'synthetic')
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

#[laravel::test]
async fn public_plg_app_share_and_playlist_pages_enforce_privacy_and_redaction(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let recipient_id = i64::try_from(recipient.id)?;

    // 1. Direct App Download page (/app) is public and returns Inertia component.
    let app_page = app.get("/app").await;
    app_page.assert_ok();
    app_page
        .assert_inertia()
        .component("Public/AppDownload")
        .satisfies("catalog.platforms", |platforms: Vec<serde_json::Value>| {
            platforms.iter().any(|p| p["platform"] == "android")
        });

    // 2. Branded share page (/s/{token}): unlocked, password-locked zero-leak, private, restricted, revoked.
    let file_id = create_verified_file(owner_id, "public-guide.pdf", 4096, 1).await?;

    let open_link = app
        .post("/sharing/links")
        .acting_as(&owner)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "public",
            "expires_in_seconds": 3600,
        }))
        .await;
    open_link.assert_created();
    let open_token = open_link.json()["token"].as_str().unwrap().to_owned();

    let open_page = app.get(format!("/s/{open_token}")).await;
    open_page.assert_ok();
    open_page
        .assert_inertia()
        .component("Public/ShareLink")
        .equals("preview.status", "ready")
        .equals("preview.display_name", "public-guide.pdf")
        .equals("preview.deep_link_uri", format!("roxifile://share?token={open_token}"));

    // Password-protected link MUST hide filename/size/mime before unlock.
    let pw_link = app
        .post("/sharing/links")
        .acting_as(&owner)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "public",
            "password": "secret-password",
            "expires_in_seconds": 3600,
        }))
        .await;
    pw_link.assert_created();
    let pw_token = pw_link.json()["token"].as_str().unwrap().to_owned();

    let pw_page = app.get(format!("/s/{pw_token}")).await;
    pw_page.assert_ok();
    let pw_inertia = pw_page.assert_inertia();
    pw_inertia.equals("preview.status", "password_required");
    assert!(pw_inertia.prop("preview.display_name").is_none_or(|v| v.is_null()));
    assert!(pw_inertia.prop("preview.size_bytes").is_none_or(|v| v.is_null()));
    assert!(pw_inertia.prop("preview.share_id").is_none_or(|v| v.is_null()));

    // Private link shows requires_auth without leaking metadata.
    let priv_link = app
        .post("/sharing/links")
        .acting_as(&owner)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "private",
            "expires_in_seconds": 3600,
        }))
        .await;
    priv_link.assert_created();
    let priv_token = priv_link.json()["token"].as_str().unwrap().to_owned();

    let priv_page = app.get(format!("/s/{priv_token}")).await;
    priv_page.assert_ok();
    let priv_inertia = priv_page.assert_inertia();
    priv_inertia.equals("preview.status", "requires_auth");
    assert!(priv_inertia.prop("preview.display_name").is_none_or(|v| v.is_null()));

    // Recipient-restricted link hides metadata from guests.
    let rec_link = app
        .post("/sharing/links")
        .acting_as(&owner)
        .json(json!({
            "target_kind": "file",
            "target_id": file_id,
            "audience": "recipient",
            "recipient_user_id": recipient_id,
            "expires_in_seconds": 3600,
        }))
        .await;
    rec_link.assert_created();
    let rec_token = rec_link.json()["token"].as_str().unwrap().to_owned();

    let rec_page = app.get(format!("/s/{rec_token}")).await;
    rec_page.assert_ok();
    let rec_inertia = rec_page.assert_inertia();
    rec_inertia.equals("preview.status", "restricted");
    assert!(rec_inertia.prop("preview.display_name").is_none_or(|v| v.is_null()));

    // Revoked link shows revoked without leaking metadata.
    let open_id = open_link.json()["link"]["id"].as_str().unwrap().to_owned();
    app.delete(format!("/sharing/links/{open_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    let revoked_page = app.get(format!("/s/{open_token}")).await;
    revoked_page.assert_ok();
    let revoked_inertia = revoked_page.assert_inertia();
    revoked_inertia.equals("preview.status", "revoked");
    assert!(revoked_inertia.prop("preview.display_name").is_none_or(|v| v.is_null()));

    // Unknown valid-length token returns 404.
    app.get("/s/nonexistent_token_0123456789").await.assert_status(404);

    // 3. Branded public playlist page (/p/{id}): excludes ROXIF001 tracks & never exposes curator email.
    let pub_track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, track_identity, title, artist, album, genre, duration_seconds, size_bytes, mime_type)
         VALUES ({owner_id}, 'copied', 'plg-pub-1', 'Public Track', 'Artist <One>', 'Album', 'Ambient', 200, 1024, 'audio/mpeg')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    let prot_track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, track_identity, title, artist, album, genre, duration_seconds, size_bytes, mime_type)
         VALUES ({owner_id}, 'copied', 'plg-prot-1', 'Secret.roxif', 'HiddenArtist', 'Vault', 'Private', 180, 1024, 'application/x-roxifile-encrypted')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    let pub_pl = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Sunset Mix", "kind": "manual", "visibility": "public" }))
        .await;
    pub_pl.assert_created();
    let pub_pl_id: i64 = pub_pl.json()["id"].as_str().unwrap().parse().unwrap();

    db::query!(
        "INSERT INTO media_playlist_tracks (playlist_id, track_id, position, added_by_user_id, copy_authorized)
         VALUES ({pub_pl_id}, {pub_track_id}, 1, {owner_id}, true),
                ({pub_pl_id}, {prot_track_id}, 2, {owner_id}, false)"
    )
    .insert()
    .await?;

    let pl_page = app.get(format!("/p/{pub_pl_id}")).await;
    pl_page.assert_ok();
    let raw_pl = pl_page.text();
    assert!(!raw_pl.contains(&owner.email));
    assert!(!raw_pl.contains("Secret.roxif"));
    assert!(!raw_pl.contains("HiddenArtist"));
    pl_page
        .assert_inertia()
        .component("Public/Playlist")
        .equals("playlist.deep_link_uri", format!("roxifile://playlist?id={pub_pl_id}"))
        .satisfies("playlist.tracks", |tracks: Vec<serde_json::Value>| {
            tracks.len() == 1 && tracks[0]["title"] == "Public Track" && tracks[0]["copy_authorized"] == true
        });

    // Private playlist returns 404 publicly.
    let priv_pl = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Private Mix", "kind": "manual", "visibility": "private" }))
        .await;
    priv_pl.assert_created();
    let priv_pl_id = priv_pl.json()["id"].as_str().unwrap().to_owned();
    app.get(format!("/p/{priv_pl_id}")).await.assert_status(404);

    Ok(())
}

#[laravel::test]
async fn listening_wrapped_excludes_protected_escapes_svg_and_enforces_api_scope(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let user_id = i64::try_from(user.id)?;

    let pub_track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, track_identity, title, artist, album, genre, duration_seconds, size_bytes, mime_type)
         VALUES ({user_id}, 'copied', 'wrap-pub-1', 'Track <A>', 'A & B <Band>', 'Disc', 'Electronic', 200, 1024, 'audio/mpeg')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    let prot_track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, track_identity, title, artist, album, genre, duration_seconds, size_bytes, mime_type)
         VALUES ({user_id}, 'copied', 'wrap-prot-1', 'Vault.roxif', 'VaultSecretArtist', 'Vault', 'Secret', 200, 1024, 'application/x-roxifile-encrypted')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO media_listening_events (owner_user_id, track_id, shared_playback, listened_seconds, completed, skipped, played_at)
         VALUES ({user_id}, {pub_track_id}, false, 180, true, false, '2026-04-10T21:15:00Z'::timestamptz),
                ({user_id}, {prot_track_id}, false, 180, true, false, '2026-04-11T21:15:00Z'::timestamptz)"
    )
    .insert()
    .await?;

    // Unauthenticated fails closed with 401.
    app.get("/media/wrapped?period=monthly&year=2026&month=4")
        .await
        .assert_status(401);
    app.get("/api/v1/media/wrapped?period=monthly&year=2026&month=4")
        .await
        .assert_status(401);

    // Web session JSON + sandboxed SVG.
    let res = app
        .get("/media/wrapped?period=monthly&year=2026&month=4&locale=en")
        .acting_as(&user)
        .await;
    res.assert_ok();
    assert_eq!(res.json()["total_plays"], 1);
    assert_eq!(res.json()["excluded_protected_count"], 1);
    assert_eq!(res.json()["peak_hour_utc"], 21);
    assert_eq!(res.json()["total_listened_minutes"], 3);
    assert_eq!(res.json()["top_artists"][0]["label"], "A & B <Band>");
    assert_eq!(res.json()["top_genres"][0]["label"], "Electronic");
    assert!(!res.text().contains("VaultSecretArtist"));
    assert!(!res.text().contains("Vault.roxif"));

    let svg_res = app
        .get("/media/wrapped.svg?period=monthly&year=2026&month=4&locale=fa")
        .acting_as(&user)
        .await;
    svg_res.assert_ok();
    assert_eq!(svg_res.header("content-type"), Some("image/svg+xml; charset=utf-8"));
    assert!(
        svg_res
            .header("content-security-policy")
            .unwrap_or("")
            .contains("sandbox")
    );
    let svg = svg_res.text();
    assert!(svg.contains("direction=\"rtl\""));
    assert!(svg.contains("A &amp; B &lt;Band&gt;"));
    assert!(!svg.contains("VaultSecretArtist"));

    // Bearer API v1 enforces media:read scope.
    let wrong_token = create_api_token(&app, &user, &["files:read"]).await?;
    app.get("/api/v1/media/wrapped?period=yearly&year=2026")
        .header("authorization", format!("Bearer {wrong_token}"))
        .await
        .assert_status(403);

    let media_token = create_api_token(&app, &user, &["media:read"]).await?;
    let api_res = app
        .get("/api/v1/media/wrapped?period=yearly&year=2026")
        .header("authorization", format!("Bearer {media_token}"))
        .await;
    api_res.assert_ok();
    assert_eq!(api_res.json()["period_kind"], "yearly");
    assert_eq!(api_res.json()["total_plays"], 1);
    assert_eq!(api_res.json()["excluded_protected_count"], 1);

    Ok(())
}

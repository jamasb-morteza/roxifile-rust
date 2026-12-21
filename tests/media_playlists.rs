use app::domains::protection::dto::devices::{compute_device_proof_digest, encode_hex};
use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

async fn register_and_verify_device(app: &Application, user: &User, seed: u8) -> laravel::Result<()> {
    let mut spki = vec![0x30u8; 390];
    spki[1] = seed;
    let spki_b64 = STANDARD.encode(&spki);
    let fp = encode_hex(&Sha256::digest(&spki));
    let reg = app
        .post("/protection/devices")
        .acting_as(user)
        .json(json!({ "name": "Playlist Device", "fingerprint": fp, "public_key_spki": spki_b64 }))
        .await;
    reg.assert_created();
    let dev_id = reg.json()["id"].as_str().unwrap().to_owned();
    let nonce = reg.json()["challenge_nonce"].as_str().unwrap().to_owned();
    let digest = compute_device_proof_digest(i64::try_from(user.id)?, &fp, &nonce);
    app.post(format!("/protection/devices/{dev_id}/verify"))
        .acting_as(user)
        .json(json!({ "proof_digest": digest }))
        .await
        .assert_ok();
    Ok(())
}

async fn seed_chat_tracks(app: &Application, user: &User, chat_ext: &str, tracks: Vec<serde_json::Value>) -> Vec<i64> {
    let chat = app
        .post("/media/chats")
        .acting_as(user)
        .json(json!({
            "peer_kind": "channel",
            "external_chat_id": chat_ext,
            "title": "Seed Radio"
        }))
        .await;
    chat.assert_created();
    let chat_id = chat.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/media/chats/{chat_id}/sync"))
        .acting_as(user)
        .json(json!({ "tracks": tracks }))
        .await
        .assert_ok();

    let list = app.get("/media/tracks?per_page=50&sort=title").acting_as(user).await;
    list.assert_ok();
    list.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().parse::<i64>().unwrap())
        .collect()
}

#[laravel::test]
async fn folders_manual_smart_snapshots_tags_and_search_work_end_to_end(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;

    let track_ids = seed_chat_tracks(
        &app,
        &owner,
        "-1009911",
        vec![
            json!({ "external_message_id": 1, "title": "Alpha Wave", "artist": "Moby", "genre": "Ambient", "duration_seconds": 180, "size_bytes": 1000 }),
            json!({ "external_message_id": 2, "title": "Beta Pulse", "artist": "Tycho", "genre": "Electronic", "duration_seconds": 210, "size_bytes": 2000 }),
            json!({ "external_message_id": 3, "title": "Gamma Drift", "artist": "Moby", "genre": "Ambient", "duration_seconds": 240, "size_bytes": 3000 }),
        ],
    )
    .await;
    assert_eq!(track_ids.len(), 3);

    // Rate & favorite one ambient track so smart playlist can match it.
    app.patch(format!("/media/tracks/{}/preferences", track_ids[0]))
        .acting_as(&owner)
        .json(json!({ "favorite": true, "rating": 5 }))
        .await
        .assert_ok();

    let folder = app
        .post("/media/playlist-folders")
        .acting_as(&owner)
        .json(json!({ "name": "Studio Sets" }))
        .await;
    folder.assert_created();
    let folder_id: i64 = folder.json()["id"].as_str().unwrap().parse().unwrap();

    let folders = app.get("/media/playlist-folders").acting_as(&owner).await;
    folders.assert_ok();
    assert_eq!(folders.json()["data"].as_array().unwrap().len(), 1);

    let pl = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({
            "folder_id": folder_id,
            "name": "Morning Focus",
            "description": "Calm focus queue",
            "kind": "manual"
        }))
        .await;
    pl.assert_created();
    let pl_id = pl.json()["id"].as_str().unwrap().to_owned();

    // Bulk add, reorder, snapshot, remove, tags & search.
    let added = app
        .post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "add", "track_ids": [track_ids[0], track_ids[1], track_ids[2]] }))
        .await;
    added.assert_ok();
    assert_eq!(added.json()["tracks"].as_array().unwrap().len(), 3);

    let reordered = app
        .post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "reorder", "track_ids": [track_ids[2], track_ids[0], track_ids[1]] }))
        .await;
    reordered.assert_ok();
    assert_eq!(
        reordered.json()["tracks"][0]["id"].as_str(),
        Some(track_ids[2].to_string().as_str())
    );

    let snap = app
        .post(format!("/media/playlists/{pl_id}/snapshots"))
        .acting_as(&owner)
        .json(json!({ "label": "v1 mix" }))
        .await;
    snap.assert_created();
    assert_eq!(snap.json()["track_ids"].as_array().unwrap().len(), 3);

    let tag = app
        .post("/tags")
        .acting_as(&owner)
        .json(json!({ "name": "DeepWork", "color": "blue" }))
        .await;
    tag.assert_created();
    let tag_id: i64 = tag.json()["id"].as_str().unwrap().parse().unwrap();

    let tagged = app
        .post(format!("/media/playlists/{pl_id}/tags"))
        .acting_as(&owner)
        .json(json!({ "tag_ids": [tag_id] }))
        .await;
    tagged.assert_ok();
    assert_eq!(tagged.json()["tags"], json!(["DeepWork"]));

    let searched = app
        .get(format!("/media/playlists?folder_id={folder_id}&tag=DeepWork&q=focus"))
        .acting_as(&owner)
        .await;
    searched.assert_ok();
    assert_eq!(searched.json()["data"].as_array().unwrap().len(), 1);

    // Smart playlist evaluation + rejection of manual track mutation.
    let smart = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({
            "name": "Top Ambient",
            "kind": "smart",
            "smart_rules": { "favorite": true, "min_rating": 4, "genre": "Ambient" }
        }))
        .await;
    smart.assert_created();
    let smart_id = smart.json()["id"].as_str().unwrap().to_owned();

    let smart_detail = app.get(format!("/media/playlists/{smart_id}")).acting_as(&owner).await;
    smart_detail.assert_ok();
    assert_eq!(smart_detail.json()["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(
        smart_detail.json()["tracks"][0]["id"].as_str(),
        Some(track_ids[0].to_string().as_str())
    );

    app.post(format!("/media/playlists/{smart_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "add", "track_ids": [track_ids[1]] }))
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn collaboration_roles_guest_playback_discovery_shared_stats_and_contributor_copy(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let contributor = User::factory().create().await?;
    let viewer = User::factory().create().await?;

    let owner_tracks = seed_chat_tracks(
        &app,
        &owner,
        "-1007701",
        vec![json!({ "external_message_id": 1, "title": "Owner Lead", "artist": "Lead", "duration_seconds": 200, "size_bytes": 1000 })],
    )
    .await;
    let contrib_tracks = seed_chat_tracks(
        &app,
        &contributor,
        "-1007702",
        vec![
            json!({ "external_message_id": 2, "title": "Copyable Gem", "artist": "Guest Artist", "duration_seconds": 180, "size_bytes": 900 }),
            json!({ "external_message_id": 3, "title": "Locked Gem", "artist": "Guest Artist", "duration_seconds": 190, "size_bytes": 950 }),
        ],
    )
    .await;

    let pl = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({
            "name": "Community Mix",
            "description": "Shared electronic sets",
            "kind": "manual",
            "visibility": "public",
            "collaborative": true,
            "allow_guest_playback": true,
            "allow_contributor_copy": true
        }))
        .await;
    pl.assert_created();
    let pl_id = pl.json()["id"].as_str().unwrap().to_owned();

    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "add", "track_ids": [owner_tracks[0]] }))
        .await
        .assert_ok();

    app.post(format!("/media/playlists/{pl_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": contributor.email, "role": "contributor" }))
        .await
        .assert_ok();
    app.post(format!("/media/playlists/{pl_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": viewer.email, "role": "viewer" }))
        .await
        .assert_ok();

    // Viewer cannot add tracks.
    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&viewer)
        .json(json!({ "op": "add", "track_ids": [owner_tracks[0]] }))
        .await
        .assert_status(403);

    // Contributor can add Copyable Gem (copy_authorized = true) and Locked Gem (false).
    let copyable_id = contrib_tracks[0];
    let locked_id = contrib_tracks[1];
    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&contributor)
        .json(json!({ "op": "add", "track_ids": [copyable_id], "copy_authorized": true }))
        .await
        .assert_ok();
    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&contributor)
        .json(json!({ "op": "add", "track_ids": [locked_id], "copy_authorized": false }))
        .await
        .assert_ok();

    // Contributor cannot remove owner's track.
    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&contributor)
        .json(json!({ "op": "remove", "track_ids": [owner_tracks[0]] }))
        .await
        .assert_status(403);

    // Owner can copy authorized contributor track into own library, but not unauthorized one.
    let copied = app
        .post(format!("/media/playlists/{pl_id}/tracks/{copyable_id}/copy"))
        .acting_as(&owner)
        .await;
    copied.assert_created();
    assert_eq!(copied.json()["source_kind"].as_str(), Some("copied"));
    assert_eq!(copied.json()["title"].as_str(), Some("Copyable Gem"));

    app.post(format!("/media/playlists/{pl_id}/tracks/{locked_id}/copy"))
        .acting_as(&owner)
        .await
        .assert_status(403);

    // Public discovery, follow, like, and opt-in guest playback + shared playback statistics.
    let discovered = app.get("/media/playlists/discover?q=community").await;
    discovered.assert_ok();
    assert_eq!(discovered.json()["data"].as_array().unwrap().len(), 1);

    let follow = app
        .post(format!("/media/playlists/{pl_id}/follow"))
        .acting_as(&viewer)
        .await;
    follow.assert_ok();
    assert_eq!(follow.json()["active"].as_bool(), Some(true));
    let like = app
        .post(format!("/media/playlists/{pl_id}/like"))
        .acting_as(&viewer)
        .await;
    like.assert_ok();
    assert_eq!(like.json()["active"].as_bool(), Some(true));

    // Guest can inspect & record playback on opt-in public playlist; credits owner's shared stats.
    app.get(format!("/media/playlists/{pl_id}")).await.assert_ok();
    app.post(format!("/media/playlists/{pl_id}/tracks/{}/plays", owner_tracks[0]))
        .json(json!({ "listened_seconds": 140, "completed": true }))
        .await
        .assert_ok();

    let stats = app.get("/media/stats").acting_as(&owner).await;
    stats.assert_ok();
    assert_eq!(stats.json()["shared_plays"].as_i64(), Some(1));
    assert_eq!(stats.json()["shared_listened_seconds"].as_i64(), Some(140));

    // Public playlist WITHOUT guest playback denies unauthenticated guest playback/show with 403.
    let no_guest = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Members Listen", "visibility": "public", "allow_guest_playback": false }))
        .await;
    no_guest.assert_created();
    let ng_id = no_guest.json()["id"].as_str().unwrap().to_owned();
    app.get(format!("/media/playlists/{ng_id}")).await.assert_status(403);

    Ok(())
}

#[laravel::test]
async fn encrypted_playlists_fail_closed_without_verified_devices_or_on_public_flags(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let unverified = User::factory().create().await?;
    let verified = User::factory().create().await?;

    // Unverified owner cannot create encrypted playlist.
    app.post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Vault Mix", "encrypted": true, "visibility": "private" }))
        .await
        .assert_status(422);

    register_and_verify_device(&app, &owner, 31).await?;
    register_and_verify_device(&app, &verified, 32).await?;

    // Encrypted playlists cannot be public or permit guest playback.
    app.post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Leaky Mix", "encrypted": true, "visibility": "public" }))
        .await
        .assert_status(422);

    let enc = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Vault Mix", "encrypted": true, "visibility": "shared", "collaborative": true }))
        .await;
    enc.assert_created();
    let enc_id = enc.json()["id"].as_str().unwrap().to_owned();

    // Unverified collaborator rejected 422; verified collaborator accepted 200; guest denied 404.
    app.post(format!("/media/playlists/{enc_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": unverified.email, "role": "viewer" }))
        .await
        .assert_status(422);

    app.post(format!("/media/playlists/{enc_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": verified.email, "role": "viewer" }))
        .await
        .assert_ok();

    app.get(format!("/media/playlists/{enc_id}")).await.assert_not_found();
    app.get(format!("/media/playlists/{enc_id}"))
        .acting_as(&verified)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn update_delete_folder_restore_snapshot_and_track_meta_enforce_rbac(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let editor = User::factory().create().await?;
    let contributor = User::factory().create().await?;
    let viewer = User::factory().create().await?;

    let owner_tracks = seed_chat_tracks(
        &app,
        &owner,
        "-1008801",
        vec![
            json!({ "external_message_id": 1, "title": "Track One", "artist": "Art", "genre": "Rock", "duration_seconds": 120, "size_bytes": 1000 }),
            json!({ "external_message_id": 2, "title": "Track Two", "artist": "Art", "genre": "Jazz", "duration_seconds": 150, "size_bytes": 1200 }),
        ],
    )
    .await;
    let contrib_tracks = seed_chat_tracks(
        &app,
        &contributor,
        "-1008802",
        vec![json!({ "external_message_id": 3, "title": "Contrib Track", "artist": "Guest", "duration_seconds": 140, "size_bytes": 1100 })],
    )
    .await;

    let folder = app
        .post("/media/playlist-folders")
        .acting_as(&owner)
        .json(json!({ "name": "Roadtrips" }))
        .await;
    folder.assert_created();
    let folder_id: i64 = folder.json()["id"].as_str().unwrap().parse().unwrap();

    let other_folder = app
        .post("/media/playlist-folders")
        .acting_as(&editor)
        .json(json!({ "name": "Editor Folder" }))
        .await;
    other_folder.assert_created();
    let other_folder_id: i64 = other_folder.json()["id"].as_str().unwrap().parse().unwrap();

    let pl = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({
            "folder_id": folder_id,
            "name": "Initial Name",
            "description": "Initial Desc",
            "kind": "manual",
            "visibility": "private",
            "collaborative": true,
            "allow_contributor_copy": true
        }))
        .await;
    pl.assert_created();
    let pl_id = pl.json()["id"].as_str().unwrap().to_owned();

    app.post(format!("/media/playlists/{pl_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": editor.email, "role": "editor" }))
        .await
        .assert_ok();
    app.post(format!("/media/playlists/{pl_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": contributor.email, "role": "contributor" }))
        .await
        .assert_ok();
    app.post(format!("/media/playlists/{pl_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": viewer.email, "role": "viewer" }))
        .await
        .assert_ok();

    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "add", "track_ids": [owner_tracks[0], owner_tracks[1]] }))
        .await
        .assert_ok();
    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&contributor)
        .json(json!({ "op": "add", "track_ids": [contrib_tracks[0]], "copy_authorized": true }))
        .await
        .assert_ok();

    // Verify track_meta ordering and contributor ownership/copy flag.
    let detail = app.get(format!("/media/playlists/{pl_id}")).acting_as(&owner).await;
    detail.assert_ok();
    let meta = detail.json()["track_meta"].as_array().unwrap().clone();
    assert_eq!(meta.len(), 3);
    assert_eq!(
        meta[2]["track_id"].as_str(),
        Some(contrib_tracks[0].to_string().as_str())
    );
    assert_eq!(
        meta[2]["added_by_user_id"].as_str(),
        Some(contributor.id.to_string().as_str())
    );
    assert_eq!(meta[2]["copy_authorized"].as_bool(), Some(true));

    // Save snapshot of 3-track state before mutating order & removing one track.
    let snap = app
        .post(format!("/media/playlists/{pl_id}/snapshots"))
        .acting_as(&owner)
        .json(json!({ "label": "Before reorder" }))
        .await;
    snap.assert_created();
    let snap_id = snap.json()["id"].as_str().unwrap().to_owned();

    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "remove", "track_ids": [owner_tracks[0]] }))
        .await
        .assert_ok();

    // Viewer & contributor cannot restore snapshots.
    app.post(format!("/media/playlists/{pl_id}/snapshots/{snap_id}/restore"))
        .acting_as(&viewer)
        .await
        .assert_status(403);
    app.post(format!("/media/playlists/{pl_id}/snapshots/{snap_id}/restore"))
        .acting_as(&contributor)
        .await
        .assert_status(403);

    // Editor restores snapshot; existing contributor track keeps added_by_user_id and copy_authorized.
    let restored = app
        .post(format!("/media/playlists/{pl_id}/snapshots/{snap_id}/restore"))
        .acting_as(&editor)
        .await;
    restored.assert_ok();
    assert_eq!(restored.json()["restored_count"].as_i64(), Some(3));
    let after_restore = app.get(format!("/media/playlists/{pl_id}")).acting_as(&owner).await;
    after_restore.assert_ok();
    let after_meta = after_restore.json()["track_meta"].as_array().unwrap().clone();
    assert_eq!(
        after_meta[2]["track_id"].as_str(),
        Some(contrib_tracks[0].to_string().as_str())
    );
    assert_eq!(
        after_meta[2]["added_by_user_id"].as_str(),
        Some(contributor.id.to_string().as_str())
    );
    assert_eq!(after_meta[2]["copy_authorized"].as_bool(), Some(true));

    // Editor can update name/description but NOT owner-only sharing/privacy fields or folders.
    let ed_ok = app
        .patch(format!("/media/playlists/{pl_id}"))
        .acting_as(&editor)
        .json(json!({ "name": "Editor Renamed", "description": null }))
        .await;
    ed_ok.assert_ok();
    assert_eq!(ed_ok.json()["name"].as_str(), Some("Editor Renamed"));
    assert_eq!(ed_ok.json()["description"].as_str(), Some(""));

    for owner_only_payload in [
        json!({ "visibility": "public" }),
        json!({ "collaborative": false }),
        json!({ "allow_guest_playback": true }),
        json!({ "allow_contributor_copy": false }),
        json!({ "encrypted": true }),
        json!({ "folder_id": other_folder_id }),
    ] {
        app.patch(format!("/media/playlists/{pl_id}"))
            .acting_as(&editor)
            .json(owner_only_payload)
            .await
            .assert_status(403);
    }

    // Viewer cannot update at all.
    app.patch(format!("/media/playlists/{pl_id}"))
        .acting_as(&viewer)
        .json(json!({ "name": "Nope" }))
        .await
        .assert_status(403);

    // Owner cannot assign another user's folder or enable encryption without active device.
    app.patch(format!("/media/playlists/{pl_id}"))
        .acting_as(&owner)
        .json(json!({ "folder_id": other_folder_id }))
        .await
        .assert_status(404);
    app.patch(format!("/media/playlists/{pl_id}"))
        .acting_as(&owner)
        .json(json!({ "encrypted": true }))
        .await
        .assert_status(422);
    app.patch(format!("/media/playlists/{pl_id}"))
        .acting_as(&owner)
        .json(json!({ "visibility": "public", "allow_guest_playback": true }))
        .await
        .assert_ok();

    // Smart playlist rejects collaborative & snapshot restore & returns empty track_meta.
    let smart = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Smart Rock", "kind": "smart", "smart_rules": { "genre": "Rock" } }))
        .await;
    smart.assert_created();
    let smart_id = smart.json()["id"].as_str().unwrap().to_owned();
    let smart_detail = app.get(format!("/media/playlists/{smart_id}")).acting_as(&owner).await;
    smart_detail.assert_ok();
    assert!(smart_detail.json()["track_meta"].as_array().unwrap().is_empty());

    app.patch(format!("/media/playlists/{smart_id}"))
        .acting_as(&owner)
        .json(json!({ "collaborative": true }))
        .await
        .assert_status(422);
    app.patch(format!("/media/playlists/{smart_id}"))
        .acting_as(&owner)
        .json(json!({ "smart_rules": { "genre": "Jazz" } }))
        .await
        .assert_ok();

    let smart_snap = app
        .post(format!("/media/playlists/{smart_id}/snapshots"))
        .acting_as(&owner)
        .json(json!({ "label": "Smart v1" }))
        .await;
    smart_snap.assert_created();
    let smart_snap_id = smart_snap.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/media/playlists/{smart_id}/snapshots/{smart_snap_id}/restore"))
        .acting_as(&owner)
        .await
        .assert_status(422);

    // Delete folder sets playlist.folder_id = null; non-owner gets 404.
    app.delete(format!("/media/playlist-folders/{folder_id}"))
        .acting_as(&editor)
        .await
        .assert_status(404);
    app.delete(format!("/media/playlist-folders/{folder_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    let after_folder_del = app.get(format!("/media/playlists/{pl_id}")).acting_as(&owner).await;
    after_folder_del.assert_ok();
    assert!(after_folder_del.json()["playlist"]["folder_id"].is_null());

    // Delete playlist cleans up tags; non-owner gets 403.
    let tag = app
        .post("/tags")
        .acting_as(&owner)
        .json(json!({ "name": "TempTag", "color": "blue" }))
        .await;
    tag.assert_created();
    let tag_id: i64 = tag.json()["id"].as_str().unwrap().parse().unwrap();
    app.post(format!("/media/playlists/{pl_id}/tags"))
        .acting_as(&owner)
        .json(json!({ "tag_ids": [tag_id] }))
        .await
        .assert_ok();

    app.delete(format!("/media/playlists/{pl_id}"))
        .acting_as(&editor)
        .await
        .assert_status(403);
    app.delete(format!("/media/playlists/{pl_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get(format!("/media/playlists/{pl_id}"))
        .acting_as(&owner)
        .await
        .assert_status(404);

    Ok(())
}

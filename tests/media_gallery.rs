#[allow(dead_code)]
#[path = "support/telegram_simulator.rs"]
mod simulator;
#[path = "support/tus_app.rs"]
mod tus_app;

use app::{
    config::SpoolStorage,
    domains::{
        telegram::{
            provider, publication,
            registry::{self, ConnectionKind},
        },
        transfers::durable::{
            self,
            pipeline::{self, TickOutcome},
        },
    },
    models::User,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use simulator::{Fault, Simulator};
use std::{num::NonZeroU32, time::Duration};
use tus_app::isolated_tus_app;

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

async fn upload_verified_media_file(
    app: &Application,
    user: &User,
    session: i64,
    filename: &str,
    filetype: &str,
    bytes: &[u8],
) -> laravel::Result<(i64, i64)> {
    let owner = i64::try_from(user.id)?;
    let metadata = format!(
        "filename {},filetype {}",
        BASE64.encode(filename.as_bytes()),
        BASE64.encode(filetype.as_bytes())
    );
    let created = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", bytes.len().to_string())
        .header("roxifile-telegram-session", session.to_string())
        .header("upload-metadata", metadata)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let binding = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(5), Fault::None).await?;

    for (index, chunk) in bytes.chunks(512 * 1024).enumerate() {
        app.patch(&location)
            .acting_as(user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", (index * 512 * 1024).to_string())
            .header("content-type", "application/offset+octet-stream")
            .body(chunk.to_vec())
            .await
            .assert_no_content();
    }

    let width = NonZeroU32::new(2).unwrap();
    let mut ready = false;
    for _ in 0..64 {
        if pipeline::tick(
            &spool,
            &sim,
            binding.user_id,
            binding.transfer,
            "gallery-exif-test",
            width,
        )
        .await?
        .outcome
            == TickOutcome::ReadyToPublish
        {
            ready = true;
            break;
        }
    }
    assert!(ready, "simulated upload reached ReadyToPublish");
    publication::publish_and_verify(&spool, &sim, binding).await?;

    let object_id = id.get();
    let row = db::query!("SELECT id, object_id FROM files WHERE user_id = {owner} AND object_id = {object_id}")
        .select_one()
        .await?
        .unwrap();
    Ok((row.try_get("id")?, row.try_get("object_id")?))
}

fn synthetic_exif_jpeg() -> Vec<u8> {
    let mut tiff = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
    let make = b"Canon\0";
    let model = b"EOS R6\0";
    let dt = b"2026:05:14 10:20:30\0";

    let ifd0_count = 3_u16;
    let ifd0_size = 2 + usize::from(ifd0_count) * 12 + 4;
    let exif_off = 8 + ifd0_size;
    let exif_count = 4_u16;
    let exif_size = 2 + usize::from(exif_count) * 12 + 4;
    let data_off = exif_off + exif_size;

    let mut extra = Vec::new();
    let make_off = (data_off + extra.len()) as u32;
    extra.extend_from_slice(make);
    let model_off = (data_off + extra.len()) as u32;
    extra.extend_from_slice(model);
    let dt_off = (data_off + extra.len()) as u32;
    extra.extend_from_slice(dt);
    let exp_off = (data_off + extra.len()) as u32;
    extra.extend_from_slice(&1_u32.to_le_bytes());
    extra.extend_from_slice(&250_u32.to_le_bytes());
    let fn_off = (data_off + extra.len()) as u32;
    extra.extend_from_slice(&28_u32.to_le_bytes());
    extra.extend_from_slice(&10_u32.to_le_bytes());

    let push_entry = |buf: &mut Vec<u8>, tag: u16, ty: u16, cnt: u32, val: u32| {
        buf.extend_from_slice(&tag.to_le_bytes());
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&cnt.to_le_bytes());
        buf.extend_from_slice(&val.to_le_bytes());
    };
    tiff.extend_from_slice(&ifd0_count.to_le_bytes());
    push_entry(&mut tiff, 0x010f, 2, make.len() as u32, make_off);
    push_entry(&mut tiff, 0x0110, 2, model.len() as u32, model_off);
    push_entry(&mut tiff, 0x8769, 4, 1, exif_off as u32);
    tiff.extend_from_slice(&0_u32.to_le_bytes());

    tiff.extend_from_slice(&exif_count.to_le_bytes());
    push_entry(&mut tiff, 0x829a, 5, 1, exp_off);
    push_entry(&mut tiff, 0x829d, 5, 1, fn_off);
    push_entry(&mut tiff, 0x8827, 3, 1, 400);
    push_entry(&mut tiff, 0x9003, 2, dt.len() as u32, dt_off);
    tiff.extend_from_slice(&0_u32.to_le_bytes());
    tiff.extend_from_slice(&extra);

    let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
    out.extend_from_slice(&((2 + 6 + tiff.len()) as u16).to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&tiff);
    out.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
    out.extend_from_slice(&3000_u16.to_be_bytes());
    out.extend_from_slice(&4000_u16.to_be_bytes());
    out.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x00, 0x03, 0x11, 0x00, 0xff, 0xd9]);
    out
}

fn synthetic_plain_png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&64_u32.to_be_bytes());
    ihdr.extend_from_slice(&48_u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&ihdr);
    png.extend_from_slice(&[0, 0, 0, 0]);
    png.extend_from_slice(&0_u32.to_be_bytes());
    png.extend_from_slice(b"IEND");
    png.extend_from_slice(&[0, 0, 0, 0]);
    png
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

    let stranger_res = app.get("/media/gallery").acting_as(&stranger).await;
    stranger_res.assert_ok();
    assert_eq!(stranger_res.json()["total"].as_i64(), Some(1));
    assert_eq!(stranger_res.json()["data"][0]["name"].as_str(), Some("foreign.png"));
    assert_ne!(
        stranger_res.json()["data"][0]["id"].as_str(),
        Some(photo_id.to_string().as_str())
    );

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

#[laravel::test]
async fn gallery_albums_crud_items_isolation_and_non_destructive_delete(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let stranger_id = i64::try_from(stranger.id)?;

    let photo_id = create_gallery_fixture_file(owner_id, "beach.jpg", "image/jpeg", false, false, 10).await?;
    let video_id = create_gallery_fixture_file(owner_id, "waves.mp4", "video/mp4", false, false, 11).await?;
    let text_id = create_gallery_fixture_file(owner_id, "readme.txt", "text/plain", false, false, 12).await?;
    let trashed_id = create_gallery_fixture_file(owner_id, "old.jpg", "image/jpeg", false, true, 13).await?;
    let foreign_id = create_gallery_fixture_file(stranger_id, "secret.jpg", "image/jpeg", false, false, 14).await?;

    app.get("/media/gallery/albums").await.assert_status(401);

    let created = app
        .post("/media/gallery/albums")
        .acting_as(&owner)
        .json(json!({ "name": "Summer Trip", "description": "Coast photos" }))
        .await;
    created.assert_status(201);
    let album_id = created.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(created.json()["item_count"].as_i64(), Some(0));

    // Duplicate album name rejected.
    app.post("/media/gallery/albums")
        .acting_as(&owner)
        .json(json!({ "name": "Summer Trip" }))
        .await
        .assert_status(422);

    // Reject non-media, trashed, or foreign items.
    for bad_id in [text_id, trashed_id, foreign_id] {
        app.post(format!("/media/gallery/albums/{album_id}/items"))
            .acting_as(&owner)
            .json(json!({ "file_ids": [bad_id.to_string()] }))
            .await
            .assert_status(422);
    }

    // Add valid photo and video.
    let added = app
        .post(format!("/media/gallery/albums/{album_id}/items"))
        .acting_as(&owner)
        .json(json!({ "file_ids": [photo_id.to_string(), video_id.to_string()] }))
        .await;
    added.assert_ok();
    assert_eq!(added.json()["added"].as_u64(), Some(2));
    assert_eq!(added.json()["album"]["item_count"].as_i64(), Some(2));
    assert_eq!(
        added.json()["album"]["cover_file_id"].as_str(),
        Some(photo_id.to_string().as_str())
    );

    // Stranger cannot view, update, add to, or delete owner's album.
    app.get(format!("/media/gallery?album_id={album_id}"))
        .acting_as(&stranger)
        .await
        .assert_status(404);
    app.patch(format!("/media/gallery/albums/{album_id}"))
        .acting_as(&stranger)
        .json(json!({ "name": "Hijacked" }))
        .await
        .assert_status(404);
    app.delete(format!("/media/gallery/albums/{album_id}"))
        .acting_as(&stranger)
        .await
        .assert_status(404);

    // Owner sees filtered items and album_ids.
    let filtered = app
        .get(format!("/media/gallery?album_id={album_id}"))
        .acting_as(&owner)
        .await;
    filtered.assert_ok();
    assert_eq!(filtered.json()["total"].as_i64(), Some(2));
    assert_eq!(filtered.json()["data"][0]["album_ids"], json!([album_id.clone()]));

    // Set explicit cover to video, then clear cover.
    let updated = app
        .patch(format!("/media/gallery/albums/{album_id}"))
        .acting_as(&owner)
        .json(json!({ "name": "Summer 2026", "cover_file_id": video_id.to_string() }))
        .await;
    updated.assert_ok();
    assert_eq!(updated.json()["name"].as_str(), Some("Summer 2026"));
    assert_eq!(
        updated.json()["cover_file_id"].as_str(),
        Some(video_id.to_string().as_str())
    );

    let cleared = app
        .patch(format!("/media/gallery/albums/{album_id}"))
        .acting_as(&owner)
        .json(json!({ "cover_file_id": null }))
        .await;
    cleared.assert_ok();
    assert_eq!(
        cleared.json()["cover_file_id"].as_str(),
        Some(photo_id.to_string().as_str())
    );

    // Remove photo from album: underlying catalog file remains intact.
    app.delete(format!("/media/gallery/albums/{album_id}/items/{photo_id}"))
        .acting_as(&owner)
        .await
        .assert_no_content();
    let after_remove = app
        .get(format!("/media/gallery?album_id={album_id}"))
        .acting_as(&owner)
        .await;
    after_remove.assert_ok();
    assert_eq!(after_remove.json()["total"].as_i64(), Some(1));

    // Delete album: both catalog files stay in gallery.
    app.delete(format!("/media/gallery/albums/{album_id}"))
        .acting_as(&owner)
        .await
        .assert_no_content();
    let gallery_after = app.get("/media/gallery").acting_as(&owner).await;
    gallery_after.assert_ok();
    assert_eq!(gallery_after.json()["total"].as_i64(), Some(2));

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn gallery_exif_persists_on_verified_upload_filters_and_extracts_on_demand(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let session = registry::create(owner_id, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized',telegram_account_id=777111222,verified_home_dc=2,encrypted_snapshot='simulated-test-only'
         WHERE id={session}"
    )
    .update()
    .await?;

    let (jpeg_file_id, jpeg_object_id) = upload_verified_media_file(
        &app,
        &owner,
        session,
        "camera.jpg",
        "image/jpeg",
        &synthetic_exif_jpeg(),
    )
    .await?;
    let (png_file_id, _png_object_id) =
        upload_verified_media_file(&app, &owner, session, "plain.png", "image/png", &synthetic_plain_png()).await?;

    // Automatic capture during publication.
    let list = app.get("/media/gallery").acting_as(&owner).await;
    list.assert_ok();
    assert_eq!(list.json()["total"].as_i64(), Some(2));
    let rows = list.json()["data"].as_array().unwrap().clone();
    let jpeg_id_str = jpeg_file_id.to_string();
    let png_id_str = png_file_id.to_string();
    let jpeg = rows
        .iter()
        .find(|r| r["id"].as_str() == Some(jpeg_id_str.as_str()))
        .unwrap();
    assert_eq!(jpeg["exif"]["width"].as_i64(), Some(4000));
    assert_eq!(jpeg["exif"]["height"].as_i64(), Some(3000));
    assert_eq!(jpeg["exif"]["camera_make"].as_str(), Some("Canon"));
    assert_eq!(jpeg["exif"]["camera_model"].as_str(), Some("EOS R6"));
    assert_eq!(jpeg["exif"]["iso"].as_i64(), Some(400));
    assert_eq!(jpeg["exif"]["exposure_time"].as_str(), Some("1/250s"));
    assert_eq!(jpeg["exif"]["f_number"].as_f64(), Some(2.8));
    assert!(jpeg["taken_at_unix"].as_str().is_some());

    let plain = rows
        .iter()
        .find(|r| r["id"].as_str() == Some(png_id_str.as_str()))
        .unwrap();
    assert_eq!(plain["exif"]["width"].as_i64(), Some(64));
    assert_eq!(plain["exif"]["height"].as_i64(), Some(48));
    assert!(plain["exif"]["camera_make"].is_null());
    assert!(plain["exif"]["taken_at_unix"].is_null());

    // Month and camera filters.
    app.get("/media/gallery?month=2026-13")
        .acting_as(&owner)
        .await
        .assert_status(422);
    let by_month = app
        .get("/media/gallery?month=2026-05&camera=Canon")
        .acting_as(&owner)
        .await;
    by_month.assert_ok();
    assert_eq!(by_month.json()["total"].as_i64(), Some(1));
    assert_eq!(
        by_month.json()["data"][0]["id"].as_str(),
        Some(jpeg_file_id.to_string().as_str())
    );

    let empty_month = app.get("/media/gallery?month=2025-01").acting_as(&owner).await;
    empty_month.assert_ok();
    assert_eq!(empty_month.json()["total"].as_i64(), Some(0));

    // Stranger cannot trigger EXIF extraction.
    app.post(format!("/media/gallery/items/{jpeg_file_id}/exif/extract"))
        .acting_as(&stranger)
        .await
        .assert_status(404);

    // Delete EXIF row, then extract on demand from verified spool copy.
    db::query!("DELETE FROM media_object_exif WHERE object_id = {jpeg_object_id}")
        .delete()
        .await?;
    let extracted = app
        .post(format!("/media/gallery/items/{jpeg_file_id}/exif/extract"))
        .acting_as(&owner)
        .await;
    extracted.assert_ok();
    assert_eq!(extracted.json()["extracted"].as_bool(), Some(true));
    assert_eq!(extracted.json()["exif"]["camera_model"].as_str(), Some("EOS R6"));

    let cached = app
        .post(format!("/media/gallery/items/{jpeg_file_id}/exif/extract"))
        .acting_as(&owner)
        .await;
    cached.assert_ok();
    assert_eq!(cached.json()["extracted"].as_bool(), Some(false));

    // Non-image rejected with 422.
    let video_id = create_gallery_fixture_file(owner_id, "clip.mp4", "video/mp4", false, false, 99).await?;
    app.post(format!("/media/gallery/items/{video_id}/exif/extract"))
        .acting_as(&owner)
        .await
        .assert_status(422);

    Ok(())
}

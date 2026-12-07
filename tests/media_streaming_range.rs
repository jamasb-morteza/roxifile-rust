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
use laravel::{db, http::Method, testing::prelude::*};
use simulator::{Fault, Simulator};
use std::{num::NonZeroU32, time::Duration};
use tus_app::isolated_tus_app;

async fn stage_verified_wav(app: &Application, bytes: &[u8]) -> laravel::Result<(User, String)> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized',telegram_account_id=555111222,verified_home_dc=2,encrypted_snapshot='simulated-test-only'
         WHERE id={session}"
    )
    .update()
    .await?;

    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", bytes.len().to_string())
        .header("roxifile-telegram-session", session.to_string())
        .header("upload-metadata", "filename dHJhY2sud2F2,filetype YXVkaW8vd2F2")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let binding = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(5), Fault::None).await?;

    for (index, chunk) in bytes.chunks(512 * 1024).enumerate() {
        app.patch(&location)
            .acting_as(&user)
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
        if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "range-test", width)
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

    let file = db::query!("SELECT id FROM files WHERE user_id = {owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((user, file.to_string()))
}

#[laravel::test(app = isolated_tus_app)]
async fn audio_preview_and_download_support_head_seek_ranges_416_auth_and_concurrent_streams(
    app: Application,
) -> laravel::Result<()> {
    let mut wav = b"RIFF\x24\x02\x00\x00WAVEfmt ".to_vec();
    for i in 0..512_usize {
        wav.push(b'a' + (i % 26) as u8);
    }

    let (user, file_id) = stage_verified_wav(&app, &wav).await?;
    let stranger = User::factory().create().await?;
    let preview_path = format!("/files/{file_id}/preview?version=1");
    let download_path = format!("/files/{file_id}/download?version=1");

    app.get(&preview_path).await.assert_status(401);
    app.get(&preview_path).acting_as(&stranger).await.assert_not_found();

    // HEAD exposes Accept-Ranges and exact byte length.
    app.request(Method::HEAD, &preview_path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("accept-ranges", "bytes")
        .assert_header("content-type", "audio/wav")
        .assert_header("content-length", &wav.len().to_string());

    // Initial byte range request.
    let head_chunk = app
        .get(&preview_path)
        .acting_as(&user)
        .header("range", "bytes=0-63")
        .await;
    head_chunk
        .assert_status(206)
        .assert_header("content-length", "64")
        .assert_header("content-range", &format!("bytes 0-63/{}", wav.len()));
    assert_eq!(head_chunk.text().as_bytes(), &wav[0..64]);

    // Mid-file seek range and suffix range.
    let mid = app
        .get(&preview_path)
        .acting_as(&user)
        .header("range", "bytes=128-255")
        .await;
    mid.assert_status(206)
        .assert_header("content-range", &format!("bytes 128-255/{}", wav.len()));
    assert_eq!(mid.text().as_bytes(), &wav[128..256]);

    let suffix = app
        .get(&download_path)
        .acting_as(&user)
        .header("range", "bytes=-16")
        .await;
    suffix
        .assert_status(206)
        .assert_header("content-length", "16")
        .assert_header(
            "content-range",
            &format!("bytes {}-{}/{}", wav.len() - 16, wav.len() - 1, wav.len()),
        );
    assert_eq!(suffix.text().as_bytes(), &wav[wav.len() - 16..]);

    // Unsatisfiable range fails cleanly with 416.
    app.get(&preview_path)
        .acting_as(&user)
        .header("range", "bytes=999999-")
        .await
        .assert_status(416);

    // Concurrent range reads across preview (Playback lane) and download (Interactive lane) succeed cleanly.
    let (r1, r2) = tokio::join!(
        app.get(&preview_path).acting_as(&user).header("range", "bytes=32-95"),
        app.get(&download_path)
            .acting_as(&user)
            .header("range", "bytes=200-263"),
    );
    r1.assert_status(206);
    r2.assert_status(206);
    assert_eq!(r1.text().as_bytes(), &wav[32..96]);
    assert_eq!(r2.text().as_bytes(), &wav[200..264]);

    Ok(())
}

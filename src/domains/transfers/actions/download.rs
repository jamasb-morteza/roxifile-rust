//! Owner-scoped download admission, cache controls and playback feedback.
use super::super::{
    dto::{DownloadStream, OpenDownload, ReadRequest, S3DownloadSource, VersionPin, file_id},
    services::range::range,
};
use crate::domains::storage::actions::s3_uploads;
use crate::domains::transfers::{
    durable::spool::{CacheAction, CacheProgress, SpoolError},
    qos,
};
use crate::{config::SpoolStorage, domains::catalog, models::User};
use laravel::db;
use std::sync::Arc;

/// Must run within the caller's transaction so version and visibility
/// cannot change between authorization and source/cache admission.
async fn authorized_file_locked(
    user: &User,
    owner: i64,
    id: i64,
    pin: &VersionPin,
) -> laravel::Result<crate::models::File> {
    catalog::lock_owner(owner).await?;
    let file = catalog::file(user, id).await?;
    if file.deleted_at.is_some() {
        return Err(laravel::abort(404));
    }
    catalog::require_visible(owner, file.directory_id).await?;
    require_pin(owner, id, file.object_id, pin).await?;
    Ok(file)
}

async fn require_pin(owner: i64, id: i64, object: i64, pin: &VersionPin) -> laravel::Result<()> {
    let current = db::query!("SELECT current_version FROM files WHERE id={id} AND user_id={owner}")
        .scalar::<i32>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let object_matches = pin.object.as_ref().is_none_or(|v| *v == object.to_string());
    let version_matches = pin.version.is_none_or(|v| v == current);
    if !object_matches || !version_matches || (pin.object.is_none() && pin.version.is_none() && current != 1) {
        return Err(laravel::abort_with(409, "File version changed. Reload the file."));
    }
    Ok(())
}
const MAX_DOCUMENT: u64 = 32 * 1024 * 1024;
const MAX_TEXT: u64 = 1024 * 1024;

fn inline_mime(mime: &str, source: &str, size: u64) -> Option<&'static str> {
    if source != "signature" {
        return None;
    }
    match mime {
        "image/png" if size <= MAX_DOCUMENT => Some("image/png"),
        "image/jpeg" if size <= MAX_DOCUMENT => Some("image/jpeg"),
        "image/gif" if size <= MAX_DOCUMENT => Some("image/gif"),
        "image/webp" if size <= MAX_DOCUMENT => Some("image/webp"),
        "image/avif" if size <= MAX_DOCUMENT => Some("image/avif"),
        "application/pdf" if size <= MAX_DOCUMENT => Some("application/pdf"),
        "audio/mpeg" => Some("audio/mpeg"),
        "audio/flac" => Some("audio/flac"),
        "audio/wav" => Some("audio/wav"),
        "application/ogg" => Some("application/ogg"),
        "application/mp4" => Some("video/mp4"),
        _ => None,
    }
}
pub(in crate::domains::transfers) fn audio_mime(mime: &str) -> bool {
    matches!(mime, "audio/mpeg" | "audio/flac" | "audio/wav" | "application/ogg")
}

pub(in crate::domains::transfers) async fn record_playback_feedback(
    user: &User,
    id: String,
    pin: &VersionPin,
    buffer_ms: u32,
    wait_ms: u32,
) -> laravel::Result<()> {
    use crate::domains::transfers::playback;
    if !playback::enabled() {
        return Err(laravel::abort(404));
    }
    let id = file_id(&id)?;
    let owner = catalog::owner(user)?;
    laravel::rate_limit::attempt(
        &format!("playback-feedback:{owner}"),
        laravel::rate_limit::Limit::per_minute(60),
    )
    .await??;
    db::transaction(async |_| {
        let file = authorized_file_locked(user, owner, id, pin).await?;
        let object = file.object_id;
        let row = db::query!(
            "SELECT mime_type,mime_source,size_bytes FROM storage_objects WHERE id={object} AND user_id={owner}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let size = u64::try_from(row.try_get::<i64>("size_bytes")?)?;
        if !inline_mime(
            &row.try_get::<String>("mime_type")?,
            &row.try_get::<String>("mime_source")?,
            size,
        )
        .is_some_and(audio_mime)
        {
            return Err(laravel::abort(415));
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;
    playback::record(owner, playback::classify(buffer_ms, wait_ms))
        .await
        .map_err(|_| laravel::abort_with(503, "Playback feedback unavailable."))?;
    Ok(())
}

pub(in crate::domains::transfers) async fn open_download(
    user: &User,
    id: i64,
    spool: &SpoolStorage,
    pin: &VersionPin,
    preview: bool,
    read: ReadRequest<'_>,
) -> laravel::Result<OpenDownload> {
    let owner = catalog::owner(user)?;
    let class = qos::read_class(read.range, read.if_range);
    let (name, source, mime) = db::transaction(async |_| {
        let file = authorized_file_locked(user, owner, id, pin).await?;
        let (mime, media_size) = if preview {
            let object = file.object_id;
            let row = db::query!(
                "SELECT mime_type,mime_source,size_bytes FROM storage_objects WHERE id={object} AND user_id={owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
            let size = u64::try_from(row.try_get::<i64>("size_bytes")?)?;
            let mime = inline_mime(
                &row.try_get::<String>("mime_type")?,
                &row.try_get::<String>("mime_source")?,
                size,
            )
            .ok_or_else(|| laravel::abort_with(415, "Inline preview unavailable for this format or size."))?;
            (mime, Some(size))
        } else {
            ("application/octet-stream", None)
        };
        // A browser commonly requests an open-ended range for native media.
        // Classify only after ownership, version and signature MIME checks;
        // never allow an attachment request or malformed range to borrow this lane.
        let class = if preview
            && (audio_mime(mime) || mime == "video/mp4")
            && media_size.is_some_and(|size| range(read.range, size).is_some())
        {
            qos::ReadClass::Playback
        } else {
            class
        };
        let source = match spool.open()?.verified_source_for(owner, file.object_id, class).await {
            Ok(verified) => DownloadStream::Spool(verified),
            Err(spool_err) => {
                if let Some((size, cfg, object_key)) =
                    s3_uploads::open_s3_object_for_download(owner, file.object_id).await?
                {
                    let permit = Arc::new(
                        qos::admit_read(owner, class)
                            .ok_or_else(|| laravel::abort_with(503, "Download read capacity busy."))?,
                    );
                    DownloadStream::S3(S3DownloadSource {
                        cfg,
                        object_key,
                        size,
                        _permit: permit,
                    })
                } else {
                    let _ = spool_err;
                    return Err(laravel::abort_with(
                        503,
                        "Verified source unavailable. Prepare download and retry when ready.",
                    ));
                }
            }
        };
        Ok::<_, laravel::Error>((file.name, source, mime))
    })
    .await?;
    Ok(OpenDownload { name, source, mime })
}

pub(in crate::domains::transfers) async fn get_text_preview(
    user: &User,
    id: i64,
    spool: &SpoolStorage,
    pin: &VersionPin,
) -> laravel::Result<String> {
    let owner = catalog::owner(user)?;
    let source = db::transaction(async |_| {
        let file = authorized_file_locked(user, owner, id, pin).await?;
        let object = file.object_id;
        let size = db::query!("SELECT size_bytes FROM storage_objects WHERE id={object} AND user_id={owner}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if size < 0 || size as u64 > MAX_TEXT {
            return Err(laravel::abort_with(415, "Text preview limited to 1 MiB."));
        }
        match spool
            .open()?
            .verified_source_for(owner, object, qos::ReadClass::Interactive)
            .await
        {
            Ok(verified) => Ok::<_, laravel::Error>(DownloadStream::Spool(verified)),
            Err(_) => {
                if let Some((s3_size, cfg, object_key)) = s3_uploads::open_s3_object_for_download(owner, object).await?
                {
                    let permit = Arc::new(
                        qos::admit_read(owner, qos::ReadClass::Interactive)
                            .ok_or_else(|| laravel::abort_with(503, "Download read capacity busy."))?,
                    );
                    Ok(DownloadStream::S3(S3DownloadSource {
                        cfg,
                        object_key,
                        size: s3_size,
                        _permit: permit,
                    }))
                } else {
                    Err(laravel::abort_with(
                        503,
                        "Verified source unavailable. Prepare download and retry when ready.",
                    ))
                }
            }
        }
    })
    .await?;
    let total_size = source.size();
    if total_size > MAX_TEXT {
        return Err(laravel::abort_with(415, "Text preview limited to 1 MiB."));
    }
    let mut bytes = Vec::with_capacity(total_size as usize);
    while (bytes.len() as u64) < total_size {
        bytes.extend(source.read_next(bytes.len() as u64, total_size).await?);
    }
    let text = String::from_utf8(bytes)
        .ok()
        .filter(|t| !t.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')))
        .ok_or_else(|| laravel::abort_with(415, "Not supported UTF-8 text."))?;
    Ok(text)
}

pub(in crate::domains::transfers) async fn prepare_download(
    user: &User,
    id: i64,
    spool: &SpoolStorage,
    pin: &VersionPin,
    enqueue: bool,
) -> laravel::Result<CacheProgress> {
    let owner = catalog::owner(user)?;
    db::transaction(async |_| {
        let file = authorized_file_locked(user, owner, id, pin).await?;
        if let Some((size, _, _)) = s3_uploads::open_s3_object_for_download(owner, file.object_id).await? {
            return Ok(CacheProgress {
                state: "ready".into(),
                confirmed_bytes: size.to_string(),
                total_bytes: size.to_string(),
            });
        }
        let spool = spool.open()?;
        if enqueue {
            spool.request_cache(owner, file.object_id).await.map_err(|e| {
                if e.downcast_ref::<crate::domains::transfers::durable::spool::SpoolError>()
                    .is_some()
                {
                    laravel::abort_with(507, "Download cache capacity unavailable.")
                } else {
                    laravel::abort_with(503, "Download preparation unavailable.")
                }
            })
        } else {
            spool.cache_status(owner, file.object_id).await
        }
    })
    .await
}

pub(in crate::domains::transfers) async fn control_download(
    user: &User,
    id: i64,
    spool: &SpoolStorage,
    pin: &VersionPin,
    action: CacheAction,
) -> laravel::Result<CacheProgress> {
    let owner = catalog::owner(user)?;
    db::transaction(async |_| {
        let file = authorized_file_locked(user, owner, id, pin).await?;
        spool
            .open()?
            .control_cache(owner, file.object_id, action)
            .await
            .map_err(|e| {
                if e.downcast_ref::<SpoolError>().is_some() {
                    laravel::abort_with(409, "Cache is busy or unavailable.")
                } else {
                    e
                }
            })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_preview_never_trusts_active_or_unknown_content() {
        for mime in [
            "text/html",
            "image/svg+xml",
            "application/javascript",
            "application/zip",
            "application/octet-stream",
            "text/plain",
        ] {
            assert_eq!(inline_mime(mime, "signature", 10), None);
        }
        assert_eq!(inline_mime("image/png", "unknown", 10), None);
        assert_eq!(inline_mime("image/png", "signature", MAX_DOCUMENT + 1), None);
        assert_eq!(inline_mime("application/pdf", "signature", MAX_DOCUMENT + 1), None);
        assert_eq!(
            inline_mime("audio/mpeg", "signature", MAX_DOCUMENT + 1),
            Some("audio/mpeg")
        );
        assert_eq!(
            inline_mime("application/mp4", "signature", MAX_DOCUMENT + 1),
            Some("video/mp4")
        );
    }
}

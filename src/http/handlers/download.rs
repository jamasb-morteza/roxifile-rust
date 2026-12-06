//! Verified retained-source streaming, with single-range support. The remote
//! download worker/cache-fill path is a separate release gate.
use crate::{config::SpoolStorage, models::User, support::catalog};
use laravel::{
    config::Section,
    db,
    http::{Method, Request, Response, StatusCode, Streamed},
    prelude::{Authenticated, Params, Query},
};
use std::fmt::Write as _;

fn range(header: Option<&str>, size: u64) -> Option<(u64, u64, bool)> {
    let Some(value) = header else {
        return Some((0, size, false));
    };
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    if size == 0 || b.contains(',') {
        return None;
    }
    let number = |s: &str| {
        if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) {
            s.parse::<u64>().ok()
        } else {
            None
        }
    };
    if a.is_empty() {
        let n = number(b)?;
        if n == 0 {
            return None;
        }
        return Some((size.saturating_sub(n), size, true));
    }
    let start = number(a)?;
    if start >= size {
        return None;
    }
    let end = if b.is_empty() {
        size
    } else {
        number(b)?.saturating_add(1).min(size)
    };
    if end <= start {
        return None;
    }
    Some((start, end, true))
}
fn attachment(name: &str) -> String {
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
            encoded.push(byte as char);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    format!("attachment; filename=\"download.bin\"; filename*=UTF-8''{encoded}")
}
#[laravel::query]
pub struct VersionPin {
    version: Option<i32>,
    object: Option<String>,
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
pub async fn show(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    Query(pin): Query<VersionPin>,
    request: Request,
) -> laravel::Result<Response> {
    stream(user, id, spool, request, false, pin).await
}
/// Only signature-verified, explicitly allowed media can be served inline.
pub async fn preview(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    Query(pin): Query<VersionPin>,
    request: Request,
) -> laravel::Result<Response> {
    stream(user, id, spool, request, true, pin).await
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
fn audio_mime(mime: &str) -> bool {
    matches!(mime, "audio/mpeg" | "audio/flac" | "audio/wav" | "application/ogg")
}

#[laravel::input]
#[validate(authenticated)]
pub struct PlaybackSample {
    #[validate(max_value(60000))]
    buffer_ms: u32,
    #[validate(max_value(60000))]
    wait_ms: u32,
}

pub async fn playback_feedback(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Query(pin): Query<VersionPin>,
    laravel::prelude::Valid(sample): laravel::prelude::Valid<PlaybackSample>,
) -> laravel::Result<Response> {
    use crate::support::transfers::playback;
    if !playback::enabled() {
        return Err(laravel::abort(404));
    }
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))?;
    let owner = catalog::owner(&user)?;
    laravel::rate_limit::attempt(
        &format!("playback-feedback:{owner}"),
        laravel::rate_limit::Limit::per_minute(60),
    )
    .await??;
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file = catalog::file(&user, id).await?;
        if file.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, file.directory_id).await?;
        require_pin(owner, id, file.object_id, &pin).await?;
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
    playback::record(owner, playback::classify(sample.buffer_ms, sample.wait_ms))
        .await
        .map_err(|_| laravel::abort_with(503, "Playback feedback unavailable."))?;
    Ok(Response::new("")
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}

fn preview_headers(response: Response) -> Response {
    response
        .with_header("Cache-Control", "private, no-store")
        .with_header("X-Content-Type-Options", "nosniff")
        .with_header("Cross-Origin-Resource-Policy", "same-origin")
        .with_header("Referrer-Policy", "no-referrer")
        .with_header("X-Frame-Options", "SAMEORIGIN")
        .with_header(
            "Content-Security-Policy",
            "sandbox; default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
        )
}

async fn stream(
    user: Authenticated<User>,
    id: String,
    spool: Section<SpoolStorage>,
    request: Request,
    preview: bool,
    pin: VersionPin,
) -> laravel::Result<Response> {
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))?;
    let owner = catalog::owner(&user)?;
    let class =
        crate::support::transfers::qos::read_class(request.header("range"), request.header("if-range").is_some());
    let (name, source, mime) = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file = catalog::file(&user, id).await?;
        if file.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, file.directory_id).await?;
        require_pin(owner, id, file.object_id, &pin).await?;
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
            && media_size.is_some_and(|size| range(request.header("range"), size).is_some())
        {
            crate::support::transfers::qos::ReadClass::Playback
        } else {
            class
        };
        let source = spool
            .open()?
            .verified_source_for(owner, file.object_id, class)
            .await
            .map_err(|_| {
                laravel::abort_with(
                    503,
                    "Verified source unavailable. Prepare download and retry when ready.",
                )
            })?;
        Ok::<_, laravel::Error>((file.name, source, mime))
    })
    .await?;
    let size = source.size;
    let header = if request.header("if-range").is_some() {
        None
    } else {
        request.header("range")
    };
    let Some((start, end, partial)) = range(header, size) else {
        let response = Response::new("")
            .with_status(StatusCode::RANGE_NOT_SATISFIABLE)
            .with_header("Content-Range", format!("bytes */{size}"))
            .with_header("Cache-Control", "private, no-store");
        return Ok(if preview { preview_headers(response) } else { response });
    };
    let mut response = if request.method() == Method::HEAD {
        Response::new("")
    } else {
        Response::new(Streamed::channel(move |sender| async move {
            let mut cursor = start;
            while cursor < end {
                let bytes = source.read_next(cursor, end).await?;
                cursor += bytes.len() as u64;
                sender.send(bytes).await?;
            }
            Ok(())
        }))
    };
    response = response
        .with_status(if partial {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .with_header("Content-Type", mime)
        .with_header(
            "Content-Disposition",
            if preview {
                "inline".to_owned()
            } else {
                attachment(&name)
            },
        )
        .with_header("X-Content-Type-Options", "nosniff")
        .with_header("Cache-Control", "private, no-store")
        .with_header("Accept-Ranges", "bytes")
        .with_header("Content-Length", (end - start).to_string());
    if partial {
        response = response.with_header("Content-Range", format!("bytes {}-{}/{size}", start, end - 1));
    }
    if preview && audio_mime(mime) && crate::support::transfers::playback::enabled() {
        response = response.with_header("X-Roxi-Music-Aware", "1");
    }
    Ok(if preview { preview_headers(response) } else { response })
}
/// Render arbitrary UTF-8 only as JSON text, never as an HTML/document response.
pub async fn preview_text(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    Query(pin): Query<VersionPin>,
) -> laravel::Result<Response> {
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))?;
    let owner = catalog::owner(&user)?;
    let source = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file = catalog::file(&user, id).await?;
        if file.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, file.directory_id).await?;
        require_pin(owner, id, file.object_id, &pin).await?;
        let object = file.object_id;
        let size = db::query!("SELECT size_bytes FROM storage_objects WHERE id={object} AND user_id={owner}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if size < 0 || size as u64 > MAX_TEXT {
            return Err(laravel::abort_with(415, "Text preview limited to 1 MiB."));
        }
        spool
            .open()?
            .verified_source_for(owner, object, crate::support::transfers::qos::ReadClass::Interactive)
            .await
            .map_err(|_| {
                laravel::abort_with(
                    503,
                    "Verified source unavailable. Prepare download and retry when ready.",
                )
            })
    })
    .await?;
    if source.size > MAX_TEXT {
        return Err(laravel::abort_with(415, "Text preview limited to 1 MiB."));
    }
    let mut bytes = Vec::with_capacity(source.size as usize);
    while (bytes.len() as u64) < source.size {
        bytes.extend(source.read_next(bytes.len() as u64, source.size).await?);
    }
    let text = std::str::from_utf8(&bytes)
        .ok()
        .filter(|t| !t.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')))
        .ok_or_else(|| laravel::abort_with(415, "Not supported UTF-8 text."))?;
    Ok(preview_headers(
        Response::new(serde_json::to_string(&serde_json::json!({"text":text}))?)
            .with_header("Content-Type", "application/json; charset=utf-8"),
    ))
}
/// Explicit request; GET/HEAD never enqueue work. Authorize the logical
/// entry, not a user-supplied object ID or remote locator.
pub async fn prepare(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    Query(pin): Query<VersionPin>,
    request: Request,
) -> laravel::Result<Response> {
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))?;
    let owner = catalog::owner(&user)?;
    let status = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file = catalog::file(&user, id).await?;
        if file.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, file.directory_id).await?;
        require_pin(owner, id, file.object_id, &pin).await?;
        let spool = spool.open()?;
        if request.method() == Method::POST {
            spool.request_cache(owner, file.object_id).await.map_err(|e| {
                if e.downcast_ref::<crate::support::transfers::durable::spool::SpoolError>()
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
    .await?;
    let code = if request.method() == Method::POST && matches!(status.state.as_str(), "queued" | "retry_waiting") {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    Ok(Response::new(serde_json::to_string(&status)?)
        .with_status(code)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}
#[laravel::input]
#[validate(authenticated)]
pub struct CacheCommand {
    #[validate(required, max_length(12))]
    action: String,
}
pub async fn control(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    Query(pin): Query<VersionPin>,
    laravel::prelude::Valid(input): laravel::prelude::Valid<CacheCommand>,
) -> laravel::Result<Response> {
    use crate::support::transfers::durable::spool::{CacheAction, SpoolError};
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))?;
    let action = match input.action.as_str() {
        "pause" => CacheAction::Pause,
        "resume" => CacheAction::Resume,
        "cancel" => CacheAction::Cancel,
        "evict" => CacheAction::Evict,
        _ => return Err(laravel::abort_with(422, "Unknown cache action.")),
    };
    let owner = catalog::owner(&user)?;
    let status = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file = catalog::file(&user, id).await?;
        if file.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, file.directory_id).await?;
        require_pin(owner, id, file.object_id, &pin).await?;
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
    .await?;
    Ok(Response::new(serde_json::to_string(&status)?)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_are_bounded_and_support_suffixes() {
        assert_eq!(range(None, 10), Some((0, 10, false)));
        assert_eq!(range(Some("bytes=2-5"), 10), Some((2, 6, true)));
        assert_eq!(range(Some("bytes=8-"), 10), Some((8, 10, true)));
        assert_eq!(range(Some("bytes=-4"), 10), Some((6, 10, true)));
        assert_eq!(range(Some("bytes=8-18446744073709551615"), 10), Some((8, 10, true)));
        for value in [
            "bytes=10-",
            "bytes=5-3",
            "bytes=-0",
            "bytes=0-1,2-3",
            "bytes=+1-",
            "invalid",
        ] {
            assert_eq!(range(Some(value), 10), None);
        }
        assert_eq!(range(Some("bytes=0-"), 0), None);
    }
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
    #[test]
    fn filenames_cannot_inject_headers() {
        assert!(!attachment("a\r\n\".txt").contains('\n'));
        assert!(attachment("فایل.txt").contains("UTF-8''%D9"));
    }
}

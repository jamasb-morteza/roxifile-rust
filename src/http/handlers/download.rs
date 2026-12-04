//! Verified retained-source streaming, with single-range support. The remote
//! download worker/cache-fill path is a separate release gate.
use crate::{config::SpoolStorage, models::User, support::catalog};
use laravel::{
    config::Section,
    db,
    http::{Method, Request, Response, StatusCode, Streamed},
    prelude::{Authenticated, Params},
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
pub async fn show(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    request: Request,
) -> laravel::Result<Response> {
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))?;
    let owner = catalog::owner(&user)?;
    let class =
        crate::support::transfers::qos::read_class(request.header("range"), request.header("if-range").is_some());
    let (name, source) = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file = catalog::file(&user, id).await?;
        if file.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, file.directory_id).await?;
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
        Ok::<_, laravel::Error>((file.name, source))
    })
    .await?;
    let size = source.size;
    let header = if request.header("if-range").is_some() {
        None
    } else {
        request.header("range")
    };
    let Some((start, end, partial)) = range(header, size) else {
        return Ok(Response::new("")
            .with_status(StatusCode::RANGE_NOT_SATISFIABLE)
            .with_header("Content-Range", format!("bytes */{size}"))
            .with_header("Cache-Control", "private, no-store"));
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
        .with_header("Content-Type", "application/octet-stream")
        .with_header("Content-Disposition", attachment(&name))
        .with_header("X-Content-Type-Options", "nosniff")
        .with_header("Cache-Control", "private, no-store")
        .with_header("Accept-Ranges", "bytes")
        .with_header("Content-Length", (end - start).to_string());
    if partial {
        response = response.with_header("Content-Range", format!("bytes {}-{}/{size}", start, end - 1));
    }
    Ok(response)
}
/// Explicit request; GET/HEAD never enqueue work. Authorize the logical
/// entry, not a user-supplied object ID or remote locator.
pub async fn prepare(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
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
    fn filenames_cannot_inject_headers() {
        assert!(!attachment("a\r\n\".txt").contains('\n'));
        assert!(attachment("فایل.txt").contains("UTF-8''%D9"));
    }
}

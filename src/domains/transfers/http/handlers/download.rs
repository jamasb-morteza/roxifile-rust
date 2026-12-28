//! Verified retained-source streaming, with single-range support. The remote
//! download worker/cache-fill path is a separate release gate.
use crate::domains::transfers::{
    actions::download::{self as actions, audio_mime},
    dto::{OpenDownload, ReadRequest, VersionPin, file_id},
    services::range::range,
};
use crate::{config::SpoolStorage, models::User};
use laravel::{
    config::Section,
    http::{Method, Request, Response, StatusCode, Streamed},
    prelude::{Authenticated, Params, Query},
};
use std::fmt::Write as _;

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
    actions::record_playback_feedback(&user, id, &pin, sample.buffer_ms, sample.wait_ms).await?;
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
    let id = file_id(&id)?;
    let OpenDownload { name, source, mime } = actions::open_download(
        &user,
        id,
        &spool,
        &pin,
        preview,
        ReadRequest {
            range: request.header("range"),
            if_range: request.header("if-range").is_some(),
        },
    )
    .await?;
    let size = source.size();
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
    if preview && audio_mime(mime) && crate::domains::transfers::playback::enabled() {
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
    let id = file_id(&id)?;
    let text = actions::get_text_preview(&user, id, &spool, &pin).await?;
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
    let id = file_id(&id)?;
    let status = actions::prepare_download(&user, id, &spool, &pin, request.method() == Method::POST).await?;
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
    use crate::domains::transfers::durable::spool::CacheAction;
    let id = file_id(&id)?;
    let action = match input.action.as_str() {
        "pause" => CacheAction::Pause,
        "resume" => CacheAction::Resume,
        "cancel" => CacheAction::Cancel,
        "evict" => CacheAction::Evict,
        _ => return Err(laravel::abort_with(422, "Unknown cache action.")),
    };
    let status = actions::control_download(&user, id, &spool, &pin, action).await?;
    Ok(Response::new(serde_json::to_string(&status)?)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filenames_cannot_inject_headers() {
        assert!(!attachment("a\r\n\".txt").contains('\n'));
        assert!(attachment("فایل.txt").contains("UTF-8''%D9"));
    }
}

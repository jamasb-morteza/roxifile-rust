use crate::domains::telegram::{
    actions::{discovery, drives},
    dto::discovery::{
        ImportTelegramDocumentInput, IndexTelegramDocumentInput, ListDialogsQuery, ListIndexedDocumentsQuery,
        ListMessagesQuery,
    },
};
use crate::models::User;
use laravel::http::{Method, Streamed};
use laravel::prelude::*;

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

fn json_response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn stream_security_headers(response: Response) -> Response {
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

fn allowed_stream_mime(mime: &str) -> &str {
    match mime {
        "audio/mpeg" | "audio/flac" | "audio/wav" | "audio/ogg" | "application/ogg" | "audio/mp4" | "audio/aac"
        | "audio/webm" | "video/mp4" | "video/webm" | "image/png" | "image/jpeg" | "image/webp" => mime,
        _ => "application/octet-stream",
    }
}

#[laravel::query]
pub struct ListDialogsParams {
    drive_recipients: Option<bool>,
    limit: Option<usize>,
    offset: Option<usize>,
    kind: Option<String>,
    q: Option<String>,
    exact: Option<bool>,
}

#[laravel::query]
pub struct ListMessagesParams {
    peer_kind: String,
    external_chat_id: String,
    limit: Option<usize>,
    offset_id: Option<i32>,
    filter: Option<String>,
}

#[laravel::query]
pub struct ListDocumentsParams {
    session_id: Option<i64>,
    external_chat_id: Option<String>,
    media_kind: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[laravel::input]
pub struct IndexDocumentItemPayload {
    #[validate(required, max_length(16))]
    peer_kind: String,
    #[validate(required, max_length(128))]
    external_chat_id: String,
    #[validate(max_length(255))]
    chat_title: Option<String>,
    #[validate(required, min_value(1))]
    message_id: i32,
    #[validate(required, min_value(1))]
    document_id: i64,
    access_hash: Option<i64>,
    dc_id: Option<i32>,
    #[validate(required, max_length(255))]
    filename: String,
    #[validate(max_length(128))]
    mime_type: Option<String>,
    size_bytes: i64,
    #[validate(max_length(16))]
    media_kind: Option<String>,
    #[validate(max_length(255))]
    title: Option<String>,
    #[validate(max_length(255))]
    artist: Option<String>,
    #[validate(max_length(255))]
    album: Option<String>,
    duration_seconds: Option<i32>,
    width: Option<i32>,
    height: Option<i32>,
    message_date_unix: Option<i64>,
    #[validate(max_length(4096))]
    caption: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct IndexDocumentsPayload {
    #[validate(required, min_value(1))]
    session_id: i64,
    #[validate(required)]
    documents: Vec<IndexDocumentItemPayload>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ImportDocumentPayload {
    directory_id: Option<i64>,
    #[validate(max_length(255))]
    name: Option<String>,
    register_music_track: Option<bool>,
}

pub async fn list_connections(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = discovery::list_discovery_connections(&user).await?;
    json_response(serde_json::json!({"data": data}), StatusCode::OK)
}

pub async fn list_dialogs(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Query(query): Query<ListDialogsParams>,
) -> laravel::Result<Response> {
    let session_id = parse_id(&id)?;
    let page = discovery::list_session_dialogs(
        &user,
        session_id,
        ListDialogsQuery {
            limit: query.limit,
            offset: query.offset,
            kind: query.kind,
            q: query.q,
            exact: query.exact.unwrap_or(false),
        },
    )
    .await?;
    if query.drive_recipients == Some(true) {
        return json_response(drives::drive_dialogs(&user, session_id, page).await?, StatusCode::OK);
    }
    json_response(page, StatusCode::OK)
}

pub async fn list_messages(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Query(query): Query<ListMessagesParams>,
) -> laravel::Result<Response> {
    let page = discovery::list_session_messages(
        &user,
        parse_id(&id)?,
        ListMessagesQuery {
            peer_kind: query.peer_kind,
            external_chat_id: query.external_chat_id,
            limit: query.limit,
            offset_id: query.offset_id,
            filter: query.filter,
        },
    )
    .await?;
    json_response(page, StatusCode::OK)
}

pub async fn list_documents(
    user: Authenticated<User>,
    Query(query): Query<ListDocumentsParams>,
) -> laravel::Result<Response> {
    let docs = discovery::list_indexed_documents(
        &user,
        ListIndexedDocumentsQuery {
            session_id: query.session_id,
            external_chat_id: query.external_chat_id,
            media_kind: query.media_kind,
            limit: query.limit,
            offset: query.offset,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": docs }), StatusCode::OK)
}

pub async fn index_documents(
    user: Authenticated<User>,
    Valid(input): Valid<IndexDocumentsPayload>,
) -> laravel::Result<Response> {
    let items = input
        .documents
        .into_iter()
        .map(|item| IndexTelegramDocumentInput {
            peer_kind: item.peer_kind,
            external_chat_id: item.external_chat_id,
            chat_title: item.chat_title.unwrap_or_default(),
            message_id: item.message_id,
            document_id: item.document_id,
            access_hash: item.access_hash.unwrap_or(0),
            dc_id: item.dc_id.unwrap_or(0),
            file_reference: Vec::new(),
            filename: item.filename,
            mime_type: item.mime_type.unwrap_or_else(|| "application/octet-stream".into()),
            size_bytes: item.size_bytes,
            media_kind: item.media_kind.unwrap_or_else(|| "document".into()),
            title: item.title.unwrap_or_default(),
            artist: item.artist.unwrap_or_default(),
            album: item.album.unwrap_or_default(),
            duration_seconds: item.duration_seconds.unwrap_or(0),
            width: item.width,
            height: item.height,
            message_date_unix: item.message_date_unix,
            caption: item.caption.unwrap_or_default(),
        })
        .collect();
    let docs = discovery::index_documents(&user, input.session_id, items).await?;
    json_response(serde_json::json!({ "data": docs }), StatusCode::CREATED)
}

pub async fn import_document(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<ImportDocumentPayload>,
) -> laravel::Result<Response> {
    let result = discovery::import_document_to_catalog(
        &user,
        parse_id(&id)?,
        ImportTelegramDocumentInput {
            directory_id: input.directory_id,
            name: input.name,
            register_music_track: input.register_music_track,
        },
    )
    .await?;
    let status = if result.already_imported {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    json_response(result, status)
}

pub async fn refresh_reference(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let result = discovery::refresh_document_reference(&user, parse_id(&id)?).await?;
    json_response(result, StatusCode::OK)
}

fn stream_is_busy(error: &laravel::Error) -> bool {
    error.status().as_u16() == 409 && error.to_string().contains("currently busy in another process")
}

pub async fn stream_document(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let head_only = request.method() == Method::HEAD;
    let header = if request.header("if-range").is_some() {
        None
    } else {
        request.header("range")
    };
    let document = parse_id(&id)?;
    let started = tokio::time::Instant::now();
    let mut result = if head_only {
        let range = discovery::DocumentRange::prepare(&user, document, header, true).await?;
        #[cfg(feature = "grammers-client")]
        if request.header("x-roxi-playback-check") == Some("1") && range.output.status_code != 416 {
            range.check_playback().await?;
        }
        Ok((range.output, None))
    } else {
        discovery::stream_document_range(&user, document, header, false).await
    };
    // The session manager already backs off on persistent worker contention.
    // Only retry a fast admission conflict, before any bytes reach the browser.
    if !head_only
        && started.elapsed() < std::time::Duration::from_millis(750)
        && result.as_ref().is_err_and(stream_is_busy)
    {
        laravel::task::sleep(std::time::Duration::from_millis(150)).await;
        result = discovery::stream_document_range(&user, document, header, false).await;
    }
    let (output, remaining) = result.map_err(|error| {
        if !head_only && stream_is_busy(&error) {
            error
                .with_header("X-Roxi-Telegram-State", "busy")
                .with_header("Cache-Control", "private, no-store")
        } else {
            error
        }
    })?;

    if output.status_code == 416 {
        let resp = Response::new("")
            .with_status(StatusCode::RANGE_NOT_SATISFIABLE)
            .with_header("Content-Range", format!("bytes */{}", output.total_size));
        return Ok(stream_security_headers(resp));
    }

    let length = if output.status_code == 206 {
        output.end_inclusive.saturating_sub(output.start).saturating_add(1)
    } else {
        output.total_size
    };
    let body = if let Some(mut chunks) = remaining {
        Response::new(Streamed::channel(move |sender| async move {
            sender.send(output.bytes).await?;
            while let Some(chunk) = chunks.recv().await {
                sender.send(chunk?).await?;
            }
            Ok(())
        }))
    } else {
        Response::new(output.bytes)
    };
    let mut resp = body
        .with_status(if output.status_code == 206 {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .with_header("Accept-Ranges", "bytes")
        .with_header("Content-Length", length.to_string())
        .with_header("Content-Type", allowed_stream_mime(&output.mime_type));

    if output.status_code == 206 {
        resp = resp.with_header(
            "Content-Range",
            format!("bytes {}-{}/{}", output.start, output.end_inclusive, output.total_size),
        );
    }
    if output.refreshed_reference {
        resp = resp.with_header("X-Telegram-Reference-Refreshed", "true");
    }

    Ok(stream_security_headers(resp))
}

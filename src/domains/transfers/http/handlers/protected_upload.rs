//! Protected registration and scoped opaque metadata transport. No keys,
//! decryption, plaintext admission or protected forwarding are implemented here.
use super::{
    super::super::{actions, dto::Registration},
    tus,
};
use crate::{
    config::{SpoolStorage, TusProtocol},
    domains::telegram::provider::ProviderError,
    domains::transfers::FileSize,
    models::User,
};
use laravel::{
    auth::Authenticated,
    config::Section,
    http::{Request, Response, StatusCode},
    prelude::Params,
};
use serde::Deserialize;

const MAX_BODY: usize = 128 * 1024;

pub async fn store(
    user: Authenticated<User>,
    spool: Section<SpoolStorage>,
    config: Section<TusProtocol>,
    request: Request,
) -> laravel::Result<Response> {
    if !config.protected_registration {
        return Ok(tus::response(
            StatusCode::NOT_FOUND,
            "Protected registration is disabled.",
        ));
    }
    if tus::duplicate_header(&request) {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Ambiguous registration headers.",
        ));
    }
    if !tus::check_version(&request) {
        return Ok(tus::version_error());
    }
    config.validate()?;
    if request.uri().query().is_some()
        || [
            "content-encoding",
            "upload-defer-length",
            "upload-concat",
            "upload-metadata",
            "upload-length",
            "upload-offset",
            "upload-checksum",
            "roxifile-ciphertext-sha256",
            "roxifile-committed-sha256",
            "roxifile-directory",
            "roxifile-telegram-session",
        ]
        .iter()
        .any(|name| request.headers().contains_key(*name))
    {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Unexpected registration parameters.",
        ));
    }
    if !request.header("content-type").is_some_and(|v| {
        v.split(';')
            .next()
            .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Ok(tus::response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Protected registration requires JSON.",
        ));
    }
    let body = request.content().map(|b| b.as_ref()).unwrap_or_default();
    if body.len() > MAX_BODY {
        return Ok(tus::response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Registration body is too large.",
        ));
    }
    if let Some(length) = request.header("content-length")
        && length != body.len().to_string()
    {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Invalid registration body length.",
        ));
    }
    // Serde's struct visitor may also accept positional sequences. Inspect
    // JSON shape first; the typed parse below still rejects duplicate keys.
    let Ok(shape) = serde_json::from_slice::<serde_json::Value>(body) else {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Invalid protected registration.",
        ));
    };
    if !shape.is_object()
        || shape
            .get("protected_metadata")
            .is_some_and(|v| !v.is_null() && !v.is_object())
    {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Invalid protected registration.",
        ));
    }
    drop(shape);
    let Ok(input) = serde_json::from_slice::<Registration>(body) else {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Invalid protected registration.",
        ));
    };
    if input.length > config.max_file_bytes {
        return Ok(tus::response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Ciphertext exceeds configured maximum.",
        ));
    }
    let Some(descriptor) = input.descriptor() else {
        return Ok(tus::response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid ciphertext descriptor.",
        ));
    };
    let owner = tus::user_id(&user)?;
    let spool = match spool.open() {
        Ok(s) => s,
        Err(e) => return Ok(tus::storage_error(&e)),
    };
    let size = FileSize::new(descriptor.length)?;
    let result = actions::register_protected_upload(owner, &spool, &config, size, descriptor).await;
    match result {
        Ok((public, expires)) => Ok(tus::response(StatusCode::CREATED, "")
            .with_header("Location", format!("/tus/{public}"))
            .with_header("Upload-Offset", "0")
            .with_header("Upload-Expires", tus::http_date(expires))),
        Err(e) => Ok(
            if e.downcast_ref::<crate::domains::transfers::actions::ConcurrentUploadLimitExceeded>()
                .is_some()
            {
                tus::response(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Concurrent upload limit reached for your plan. Wait for active uploads to finish.",
                )
            } else {
                match e.downcast_ref::<ProviderError>() {
                    Some(ProviderError::Unavailable) => {
                        tus::response(StatusCode::NOT_FOUND, "Storage destination unavailable.")
                    }
                    Some(_) => tus::response(StatusCode::CONFLICT, "Storage destination unsupported."),
                    None => tus::storage_error(&e),
                }
            },
        ),
    }
}

#[derive(Deserialize)]
pub struct MetadataPath {
    id: String,
}

/// A dedicated owner-only read boundary for the opaque envelope. Generic
/// status, HEAD, search and file catalog must never echo this descriptor.
pub async fn show(
    user: Authenticated<User>,
    Params(path): Params<MetadataPath>,
    config: Section<TusProtocol>,
    request: Request,
) -> laravel::Result<Response> {
    let unavailable = || tus::response(StatusCode::NOT_FOUND, "Protected metadata unavailable.");
    if !config.protected_registration || !tus::valid_uuid(&path.id) {
        return Ok(unavailable());
    }
    if request.uri().query().is_some() {
        return Ok(tus::response(
            StatusCode::BAD_REQUEST,
            "Unexpected metadata parameters.",
        ));
    }
    let owner = tus::user_id(&user)?;
    let Some(metadata) = actions::get_protected_upload_metadata(owner, &path.id).await? else {
        return Ok(unavailable());
    };
    Ok(Response::new(serde_json::to_string(&serde_json::to_value(metadata)?)?)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

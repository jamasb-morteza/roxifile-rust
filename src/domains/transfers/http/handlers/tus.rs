//! Native TUS 1.0 endpoints. Browser ingress is independently fenced from the
//! Telegram worker and commits its offset only after the private spool is fsynced.
use crate::domains::telegram::provider::ProviderError;
use crate::domains::transfers::actions;
use std::num::NonZeroU32;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::http::{Request, Response, StatusCode};
use laravel::routing::Params;
use serde::Deserialize;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::config::{SpoolStorage, TusProtocol};
use crate::domains::transfers::{
    ByteCount,
    durable::{
        self, DurableError, TusInfo,
        spool::{MAX_CHUNK, SpoolError},
    },
};
use crate::models::User;

const VERSION: &str = "1.0.0";
const CHECKSUM_ALGORITHMS: &str = "sha1,sha256";

#[derive(Deserialize)]
pub struct TusPath {
    id: String,
}

pub(super) fn response(status: StatusCode, message: &'static str) -> Response {
    Response::new(message)
        .with_status(status)
        .with_header("Tus-Resumable", VERSION)
        .with_header("Cache-Control", "no-store")
}

fn response_owned(status: StatusCode, message: String) -> Response {
    Response::new(message)
        .with_status(status)
        .with_header("Tus-Resumable", VERSION)
        .with_header("Cache-Control", "no-store")
}

pub(super) fn version_error() -> Response {
    Response::new("The requested TUS version is not supported.")
        .with_status(StatusCode::PRECONDITION_FAILED)
        .with_header("Tus-Resumable", VERSION)
        .with_header("Tus-Version", VERSION)
        .with_header("Cache-Control", "no-store")
}

pub(super) fn check_version(request: &Request) -> bool {
    request.header("tus-resumable") == Some(VERSION)
}

fn parse_decimal(value: Option<&str>) -> Option<ByteCount> {
    ByteCount::parse_decimal(value?).ok()
}

pub(crate) fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
            }
        })
}

/// Canonical standard base64; decoded metadata is never inserted into headers.
fn decode_base64(value: &str) -> Option<Vec<u8>> {
    STANDARD.decode(value).ok()
}

fn valid_metadata(value: &str, max_bytes: usize) -> bool {
    if value.len() > max_bytes || !value.is_ascii() {
        return false;
    }
    if value.is_empty() {
        return true;
    }
    let mut seen = std::collections::HashSet::new();
    for entry in value.split(',') {
        let mut fields = entry.split_ascii_whitespace();
        let Some(key) = fields.next() else { return false };
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
            || !seen.insert(key)
        {
            return false;
        }
        if let Some(encoded) = fields.next()
            && decode_base64(encoded).is_none()
        {
            return false;
        }
        if fields.next().is_some() {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChecksumError {
    Malformed,
    Mismatch,
}

fn verify_checksum(header: &str, data: &[u8]) -> Result<(), ChecksumError> {
    let (algorithm, encoded) = header.split_once(' ').ok_or(ChecksumError::Malformed)?;
    // Reject oversized/malformed values before decoding. SHA-1 is required
    // by the TUS checksum extension, not used as destination identity evidence.
    let length: usize = match algorithm {
        "sha1" => 20,
        "sha256" => 32,
        _ => return Err(ChecksumError::Malformed),
    };
    if encoded.len() != length.div_ceil(3) * 4 {
        return Err(ChecksumError::Malformed);
    }
    let expected = decode_base64(encoded).ok_or(ChecksumError::Malformed)?;
    if expected.len() != length {
        return Err(ChecksumError::Malformed);
    }
    let valid = match algorithm {
        "sha1" => expected.as_slice() == Sha1::digest(data).as_slice(),
        "sha256" => expected.as_slice() == Sha256::digest(data).as_slice(),
        _ => false,
    };
    if valid { Ok(()) } else { Err(ChecksumError::Mismatch) }
}
pub(super) fn duplicate_header(request: &Request) -> bool {
    [
        "tus-resumable",
        "upload-length",
        "upload-defer-length",
        "upload-concat",
        "content-length",
        "upload-metadata",
        "upload-offset",
        "upload-checksum",
        "roxifile-ciphertext-sha256",
        "roxifile-committed-sha256",
        "roxifile-telegram-session",
        "roxifile-telegram-drive",
        "roxifile-telegram-recipient",
        "roxifile-managed-drive",
        "roxifile-s3-connection",
        "roxifile-directory",
        "content-type",
        "content-encoding",
    ]
    .iter()
    .any(|name| request.headers().get_all(*name).iter().count() > 1)
}

pub(super) fn http_date(timestamp: i64) -> String {
    const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = timestamp.div_euclid(86_400);
    let seconds = timestamp.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let weekday = (days + 4).rem_euclid(7) as usize;
    let hour = seconds / 3_600;
    let minute = (seconds % 3_600) / 60;
    let second = seconds % 60;
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        WEEKDAYS[weekday],
        day,
        MONTHS[(month - 1) as usize],
        year,
        hour,
        minute,
        second
    )
}

fn offset_conflict(offset: ByteCount) -> Response {
    response(
        StatusCode::CONFLICT,
        "The upload offset does not match the current offset.",
    )
    .with_header("Upload-Offset", offset.get().to_string())
}

fn resource_gone() -> Response {
    response(StatusCode::GONE, "The upload resource has expired or was terminated.")
}

fn not_found() -> Response {
    response(StatusCode::NOT_FOUND, "The upload resource was not found.")
}

pub(super) fn storage_error(error: &laravel::Error) -> Response {
    if error
        .downcast_ref::<crate::domains::storage::quota::QuotaExceeded>()
        .is_some()
    {
        return response(
            StatusCode::INSUFFICIENT_STORAGE,
            "Storage quota exceeded. Free verified storage before starting another upload.",
        );
    }
    if laravel::db::is_lost_connection(error)
        || matches!(
            error.downcast_ref::<laravel::db::DatabaseError>(),
            Some(laravel::db::DatabaseError::PoolTimedOut | laravel::db::DatabaseError::PoolClosed)
        )
    {
        return response(
            StatusCode::SERVICE_UNAVAILABLE,
            "Storage database unavailable; reconcile the upload offset before retrying.",
        );
    }

    if let Some(error) = error.downcast_ref::<SpoolError>() {
        return match error {
            SpoolError::Backpressure => response(
                StatusCode::TOO_MANY_REQUESTS,
                "Forwarding backlog is full; retry the same offset.",
            )
            .with_header("Retry-After", "1"),
            SpoolError::HeaderMismatch => response(
                StatusCode::from_u16(460).expect("TUS integrity mismatch status"),
                "Ciphertext header does not match its registration.",
            ),
            SpoolError::ProtectedChecksumMismatch => response(
                StatusCode::from_u16(460).expect("TUS integrity mismatch status"),
                "Ciphertext SHA-256 does not match its registration. Retry only identical ciphertext; restart if the committed prefix differs.",
            ),
            SpoolError::ProtectedChecksumRequired => response(
                StatusCode::CONFLICT,
                "Legacy staging lacks committed ciphertext evidence. Cancel and register the ciphertext again.",
            ),
            SpoolError::ProtectedSizeMismatch => response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The private ciphertext size does not match its registration.",
            ),
            SpoolError::Busy => response(StatusCode::CONFLICT, "The upload is currently being modified."),
            SpoolError::Chunk => response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "The TUS PATCH body is too large or empty.",
            ),
            SpoolError::Quota | SpoolError::DiskSpace => {
                response(StatusCode::INSUFFICIENT_STORAGE, "Insufficient spool capacity.")
            }
            SpoolError::UnsafePath | SpoolError::MissingBytes | SpoolError::Corrupt | SpoolError::DiskIo => {
                response(StatusCode::INTERNAL_SERVER_ERROR, "The private spool is unavailable.")
            }
        };
    }
    if let Some(error) = error.downcast_ref::<DurableError>() {
        return match error {
            DurableError::IngressConflict | DurableError::NotOwned => {
                response(StatusCode::CONFLICT, "The upload lease or offset changed.")
            }
            _ => response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The upload checkpoint could not be updated.",
            ),
        };
    }
    response(StatusCode::INTERNAL_SERVER_ERROR, "The upload could not be stored.")
}

async fn lookup_tus(user_id: i64, public_id: &str) -> Result<TusInfo, Response> {
    if !valid_uuid(public_id) {
        return Err(not_found());
    }
    durable::tus_info(user_id, public_id).await.map_err(|error| {
        if error
            .downcast_ref::<DurableError>()
            .is_some_and(|cause| matches!(cause, DurableError::NotOwned))
        {
            not_found()
        } else {
            storage_error(&error)
        }
    })
}

pub(super) fn user_id(user: &Authenticated<User>) -> laravel::Result<i64> {
    i64::try_from(user.id)
        .map_err(|_| laravel::abort_with(500, "The authenticated user ID is outside PostgreSQL BIGINT range."))
}

pub async fn options(config: Section<TusProtocol>) -> laravel::Result<Response> {
    config.validate()?;
    Ok(Response::new("")
        .with_header("Tus-Version", VERSION)
        .with_header("Tus-Extension", "creation,termination,expiration,checksum")
        .with_header("Tus-Max-Size", config.max_file_bytes.to_string())
        .with_header("Tus-Checksum-Algorithm", CHECKSUM_ALGORITHMS)
        .with_header("Allow", "OPTIONS, POST, HEAD, PATCH, DELETE")
        .with_header("Cache-Control", "no-store"))
}

pub async fn create(
    user: Authenticated<User>,
    spool_config: Section<SpoolStorage>,
    config: Section<TusProtocol>,
    request: Request,
) -> laravel::Result<Response> {
    if duplicate_header(&request) {
        return Ok(response(StatusCode::BAD_REQUEST, "Ambiguous duplicate TUS header."));
    }
    if !check_version(&request) {
        return Ok(version_error());
    }
    config.validate()?;
    if request.header("upload-defer-length").is_some() {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "Deferred upload length is not supported.",
        ));
    }
    let Some(size) = parse_decimal(request.header("upload-length")) else {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "A valid Upload-Length header is required.",
        ));
    };
    if size.get() > config.max_file_bytes {
        return Ok(response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "The declared upload length exceeds the configured maximum.",
        ));
    }
    if request.content().is_some_and(|body| !body.is_empty()) {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "Creation-with-upload is not supported.",
        ));
    }
    let metadata = request.header("upload-metadata").unwrap_or_default();
    if !valid_metadata(metadata, config.max_metadata_bytes as usize) {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "Upload-Metadata is malformed or too large.",
        ));
    }

    let Some(part_size) = NonZeroU32::new(config.part_size_bytes) else {
        return Err(laravel::abort_with(500, "Invalid TUS part size."));
    };
    let Some(provider_limit) = NonZeroU32::new(config.provider_part_limit) else {
        return Err(laravel::abort_with(500, "Invalid TUS provider part limit."));
    };
    let Some(width) = NonZeroU32::new(config.parallel_parts) else {
        return Err(laravel::abort_with(500, "Invalid TUS parallel part width."));
    };
    let session_id = match request.header("roxifile-telegram-session") {
        Some(value) => match parse_decimal(Some(value))
            .map(|bytes| bytes.to_db())
            .filter(|id| *id > 0)
        {
            Some(id) => Some(id),
            None => {
                return Ok(response(
                    StatusCode::BAD_REQUEST,
                    "Invalid Telegram session identifier.",
                ));
            }
        },
        None => None,
    };
    let drive_id = match request.header("roxifile-telegram-drive") {
        Some(value) => match parse_decimal(Some(value))
            .map(|bytes| bytes.to_db())
            .filter(|id| *id > 0)
        {
            Some(id) => Some(id),
            None => {
                return Ok(response(StatusCode::BAD_REQUEST, "Invalid Telegram Drive identifier."));
            }
        },
        None => None,
    };
    let recipient_id = match request.header("roxifile-telegram-recipient") {
        Some(value) => match parse_decimal(Some(value))
            .map(|n| n.to_db())
            .filter(|n| *n > 0 && drive_id.is_some())
        {
            Some(id) => Some(id),
            None => return Ok(response(StatusCode::BAD_REQUEST, "Invalid Telegram Drive recipient.")),
        },
        None => None,
    };
    let managed_drive_id = match request.header("roxifile-managed-drive") {
        Some(value) => match parse_decimal(Some(value))
            .map(|bytes| bytes.to_db())
            .filter(|id| *id > 0)
        {
            Some(id) => Some(id),
            None => {
                return Ok(response(
                    StatusCode::BAD_REQUEST,
                    "Invalid managed Telegram Drive identifier.",
                ));
            }
        },
        None => None,
    };
    if managed_drive_id.is_some() {
        if !crate::domains::telegram::actions::managed_uploads::enabled() {
            return Ok(response(
                StatusCode::SERVICE_UNAVAILABLE,
                "Managed Telegram uploads are not enabled.",
            ));
        }
        if session_id.is_some()
            || drive_id.is_some()
            || request.header(SOURCE_SHA256_HEADER).is_some()
            || request.header(PREFIX_SHA256_HEADER).is_some()
        {
            return Ok(response(
                StatusCode::BAD_REQUEST,
                "Managed storage cannot be combined with another upload destination or protected mode.",
            ));
        }
    }
    let s3_connection_id = match request.header("roxifile-s3-connection") {
        Some(value) => match parse_decimal(Some(value))
            .map(|bytes| bytes.to_db())
            .filter(|id| *id > 0)
        {
            Some(id) => Some(id),
            None => {
                return Ok(response(StatusCode::BAD_REQUEST, "Invalid S3 connection identifier."));
            }
        },
        None => None,
    };
    if s3_connection_id.is_some()
        && (session_id.is_some()
            || drive_id.is_some()
            || recipient_id.is_some()
            || managed_drive_id.is_some()
            || request.header(SOURCE_SHA256_HEADER).is_some()
            || request.header(PREFIX_SHA256_HEADER).is_some())
    {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "Direct S3 upload cannot be combined with another destination or protected mode.",
        ));
    }
    if drive_id.is_some() && session_id.is_none() {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "A storage connection is required for Telegram Drive placement.",
        ));
    }
    let directory = match request.header("roxifile-directory") {
        None => None,
        Some(value) => match parse_decimal(Some(value)).map(|n| n.to_db()).filter(|n| *n > 0) {
            Some(id) => Some(id),
            None => return Ok(response(StatusCode::BAD_REQUEST, "Invalid destination directory.")),
        },
    };
    if directory.is_some() && session_id.is_none() && managed_drive_id.is_none() && s3_connection_id.is_none() {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "A storage connection is required for directory placement.",
        ));
    }
    let spool = match spool_config.open() {
        Ok(spool) => spool,
        Err(error) => return Ok(storage_error(&error)),
    };
    let reserved = actions::create_tus_upload(
        &user,
        &spool,
        actions::TusCreation {
            size,
            part_size,
            provider_limit,
            width,
            metadata,
            ttl_seconds: config.upload_ttl_seconds as i32,
            session_id,
            drive_id,
            recipient_id,
            managed_drive_id,
            s3_connection_id,
            directory,
        },
    )
    .await;
    let (public_id, expires_at) = match reserved {
        Ok(reservation) => reservation,
        Err(error) => {
            if error
                .downcast_ref::<crate::domains::transfers::actions::ConcurrentUploadLimitExceeded>()
                .is_some()
            {
                return Ok(response(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Concurrent upload limit reached for your plan. Wait for active uploads to finish.",
                ));
            }
            if let Some(cause) = error.downcast_ref::<ProviderError>() {
                return Ok(match cause {
                    ProviderError::Unavailable => {
                        response(StatusCode::NOT_FOUND, "Telegram storage connection unavailable.")
                    }
                    ProviderError::Unsupported => response(
                        StatusCode::BAD_REQUEST,
                        "Telegram upload geometry or destination unsupported.",
                    ),
                    ProviderError::ScopeMismatch => {
                        response(StatusCode::CONFLICT, "Telegram storage connection does not match.")
                    }
                });
            }
            if s3_connection_id.is_some()
                && error.downcast_ref::<laravel::db::DatabaseError>().is_none()
                && matches!(
                    error.status(),
                    StatusCode::BAD_REQUEST
                        | StatusCode::NOT_FOUND
                        | StatusCode::CONFLICT
                        | StatusCode::PAYLOAD_TOO_LARGE
                        | StatusCode::UNPROCESSABLE_ENTITY
                        | StatusCode::INSUFFICIENT_STORAGE
                )
            {
                return Ok(response_owned(error.status(), error.to_string()));
            }
            return Ok(storage_error(&error));
        }
    };
    let location = format!("/tus/{public_id}");
    let mut result = response(StatusCode::CREATED, "")
        .with_header("Location", location)
        .with_header("Upload-Offset", "0");
    if size != ByteCount::ZERO {
        result = result.with_header("Upload-Expires", http_date(expires_at));
    }
    Ok(result)
}

const SOURCE_SHA256_HEADER: &str = "Roxifile-Ciphertext-SHA256";
const PREFIX_SHA256_HEADER: &str = "Roxifile-Committed-SHA256";

fn protected_identity(request: &Request, info: &TusInfo, required: bool) -> Result<bool, Response> {
    let supplied = request.header(SOURCE_SHA256_HEADER);
    if !info.protected_registration {
        if request.headers().contains_key(SOURCE_SHA256_HEADER) || request.headers().contains_key(PREFIX_SHA256_HEADER)
        {
            return Err(response(
                StatusCode::BAD_REQUEST,
                "Unexpected protected source identity.",
            ));
        }
        return Ok(false);
    }
    if request.uri().query().is_some()
        || ["upload-metadata", "roxifile-directory", "roxifile-telegram-session"]
            .iter()
            .any(|name| request.headers().contains_key(*name))
    {
        return Err(response(
            StatusCode::BAD_REQUEST,
            "Protected metadata and destination cannot be changed on HEAD or PATCH.",
        ));
    }
    if !info.protected_policy_valid {
        return Err(response(
            StatusCode::CONFLICT,
            "Protected upload mode unavailable. Cancel and register on an explicitly configured protected connection.",
        ));
    }
    if !required && request.headers().contains_key(PREFIX_SHA256_HEADER) {
        return Err(response(StatusCode::BAD_REQUEST, "Unexpected HEAD prefix identity."));
    }
    if !required && !request.headers().contains_key(SOURCE_SHA256_HEADER) {
        return Ok(false);
    }
    let Some(value) =
        supplied.filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    else {
        return Err(response(
            StatusCode::BAD_REQUEST,
            "Protected requests require the exact ciphertext SHA-256.",
        )
        .with_header("Upload-Offset", info.offset.get().to_string()));
    };
    if info.protected_source_sha256.as_deref() != Some(value) {
        return Err(response(
            StatusCode::CONFLICT,
            "Ciphertext source identity does not match the registration.",
        )
        .with_header("Upload-Offset", info.offset.get().to_string()));
    }
    if info.protected_resume_legacy {
        return Err(response(
            StatusCode::CONFLICT,
            "Legacy staging lacks committed ciphertext evidence. Cancel and register again.",
        )
        .with_header("Upload-Offset", info.offset.get().to_string()));
    }
    if required {
        let Some(prefix) = request
            .header(PREFIX_SHA256_HEADER)
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        else {
            return Err(response(
                StatusCode::BAD_REQUEST,
                "Protected PATCH requires the committed-prefix SHA-256.",
            )
            .with_header("Upload-Offset", info.offset.get().to_string()));
        };
        let empty = digest_hex(Sha256::digest([]).into());
        let expected = if info.offset == ByteCount::ZERO {
            Some(empty.as_str())
        } else {
            info.protected_prefix_sha256.as_deref()
        };
        if expected != Some(prefix) {
            return Err(response(
                StatusCode::CONFLICT,
                "Ciphertext prefix identity does not match the committed offset.",
            )
            .with_header("Upload-Offset", info.offset.get().to_string()));
        }
    }
    Ok(true)
}

fn digest_hex(digest: [u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn head(
    user: Authenticated<User>,
    Params(path): Params<TusPath>,
    spool_config: Section<SpoolStorage>,
    request: Request,
) -> laravel::Result<Response> {
    if duplicate_header(&request) {
        return Ok(response(StatusCode::BAD_REQUEST, "Ambiguous duplicate TUS header."));
    }
    if !check_version(&request) {
        return Ok(version_error());
    }
    let info = match lookup_tus(user_id(&user)?, &path.id).await {
        Ok(info) => info,
        Err(response) => return Ok(response),
    };
    if info.terminated
        || info.expired
        || matches!(info.state.as_str(), "cancellation_requested" | "cancelled" | "failed")
    {
        return Ok(resource_gone());
    }
    let identity = match protected_identity(&request, &info, false) {
        Ok(v) => v,
        Err(r) => return Ok(r),
    };
    let prefix = if info.protected_registration {
        if info.offset == ByteCount::ZERO {
            Some(Sha256::digest([]).into())
        } else {
            let spool = match spool_config.open() {
                Ok(s) => s,
                Err(e) => return Ok(storage_error(&e)),
            };
            match spool
                .verify_protected_prefix(user_id(&user)?, info.id, info.offset)
                .await
            {
                Ok(d) => Some(d),
                Err(e) => return Ok(storage_error(&e)),
            }
        }
    } else {
        None
    };
    let mut response = Response::new("")
        .with_header("Tus-Resumable", VERSION)
        .with_header("Upload-Offset", info.offset.get().to_string())
        .with_header("Upload-Length", info.total.get().to_string())
        .with_header("Cache-Control", "no-store");
    if info.offset < info.total || info.protected_registration {
        response = response.with_header("Upload-Expires", http_date(info.expires_at));
    }
    if info.protected_registration && info.offset == info.total {
        response = response.with_header("Roxifile-Protected-Integrity", "sha256-verified");
    }
    if identity {
        response = response.with_header(PREFIX_SHA256_HEADER, digest_hex(prefix.expect("protected identity")));
    }
    if !info.metadata.is_empty() {
        response = response.with_header("Upload-Metadata", info.metadata);
    }
    Ok(response)
}

pub async fn patch(
    user: Authenticated<User>,
    Params(path): Params<TusPath>,
    spool_config: Section<SpoolStorage>,
    config: Section<TusProtocol>,
    request: Request,
) -> laravel::Result<Response> {
    if duplicate_header(&request) {
        return Ok(response(StatusCode::BAD_REQUEST, "Ambiguous duplicate TUS header."));
    }
    if !check_version(&request) {
        return Ok(version_error());
    }
    if !request
        .header("content-type")
        .is_some_and(|value| value.eq_ignore_ascii_case("application/offset+octet-stream"))
    {
        return Ok(response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "PATCH requires application/offset+octet-stream.",
        ));
    }
    let Some(expected) = parse_decimal(request.header("upload-offset")) else {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            "A valid Upload-Offset header is required.",
        ));
    };
    if request
        .header("content-encoding")
        .is_some_and(|value| !value.eq_ignore_ascii_case("identity"))
    {
        return Ok(response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Encoded TUS PATCH bodies are unsupported.",
        ));
    }
    let data = request.content().map(|body| body.to_vec()).unwrap_or_default();
    if data.len() > MAX_CHUNK {
        return Ok(response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "TUS PATCH bodies must not exceed 1 MiB.",
        ));
    }

    let owner = user_id(&user)?;
    let info = match lookup_tus(owner, &path.id).await {
        Ok(info) => info,
        Err(response) => return Ok(response),
    };
    if info.terminated
        || info.expired
        || matches!(info.state.as_str(), "cancellation_requested" | "cancelled" | "failed")
    {
        return Ok(resource_gone());
    }
    if info.protected_registration && !(config.protected_registration && config.protected_header_ingress) {
        return Ok(
            response(StatusCode::CONFLICT, "Protected upload ingress is not enabled.")
                .with_header("Upload-Offset", info.offset.get().to_string()),
        );
    }
    if expected != info.offset {
        return Ok(offset_conflict(info.offset));
    }
    if let Err(r) = protected_identity(&request, &info, true) {
        return Ok(r);
    }
    // Check the exact request body before obtaining an ingress lease or
    // opening the spool. Protected requests cannot downgrade to SHA-1
    // or omit the checksum, including empty PATCH observations.
    let checksum = request.header("upload-checksum");
    if (info.protected_registration && !checksum.is_some_and(|v| v.starts_with("sha256 ")))
        || (request.headers().contains_key("upload-checksum") && checksum.is_none())
    {
        return Ok(response(
            StatusCode::BAD_REQUEST,
            if info.protected_registration {
                "Protected PATCH requires a valid SHA-256 Upload-Checksum."
            } else {
                "Unsupported or malformed Upload-Checksum."
            },
        )
        .with_header("Upload-Offset", info.offset.get().to_string()));
    }
    if let Some(checksum) = checksum {
        let rejected = match verify_checksum(checksum, &data) {
            Ok(()) => None,
            Err(ChecksumError::Malformed) => Some(response(
                StatusCode::BAD_REQUEST,
                "Unsupported or malformed Upload-Checksum.",
            )),
            Err(ChecksumError::Mismatch) => Some(response(
                StatusCode::from_u16(460).expect("TUS checksum mismatch status"),
                "Upload-Checksum does not match the request body.",
            )),
        };
        if let Some(rejected) = rejected {
            return Ok(rejected.with_header("Upload-Offset", info.offset.get().to_string()));
        }
    }
    if data.is_empty() {
        if info.protected_registration && info.offset != ByteCount::ZERO {
            let spool = match spool_config.open() {
                Ok(s) => s,
                Err(e) => return Ok(storage_error(&e)),
            };
            if let Err(e) = spool.verify_protected_prefix(owner, info.id, info.offset).await {
                return Ok(storage_error(&e));
            }
        }
        let mut result =
            response(StatusCode::NO_CONTENT, "").with_header("Upload-Offset", info.offset.get().to_string());
        if info.offset < info.total || info.protected_registration {
            result = result.with_header("Upload-Expires", http_date(info.expires_at));
        }
        if info.protected_registration && info.offset == info.total {
            result = result.with_header("Roxifile-Protected-Integrity", "sha256-verified");
        }
        return Ok(result);
    }
    let spool = match spool_config.open() {
        Ok(spool) => spool,
        Err(error) => return Ok(storage_error(&error)),
    };
    let appended = actions::append_tus_chunk(owner, &path.id, &spool, &info, expected, data).await;
    match appended {
        Ok(progress) => {
            if progress.ingress == progress.total
                && crate::domains::storage::actions::s3_uploads::is_s3_upload(owner, info.id.get())
                    .await
                    .unwrap_or(false)
            {
                let _ = crate::domains::storage::actions::s3_uploads::finalize_s3_upload(
                    owner,
                    info.id.get(),
                    &spool_config,
                )
                .await;
            }
            let mut result =
                response(StatusCode::NO_CONTENT, "").with_header("Upload-Offset", progress.ingress.get().to_string());
            if progress.ingress < progress.total || info.protected_registration {
                result = result.with_header("Upload-Expires", http_date(info.expires_at));
            }
            if info.protected_registration && progress.ingress == progress.total {
                result = result.with_header("Roxifile-Protected-Integrity", "sha256-verified");
            }
            Ok(result)
        }
        Err(actions::AppendFailure::Gone) => Ok(resource_gone()),
        Err(actions::AppendFailure::Offset(offset)) => Ok(offset_conflict(offset)),
        Err(actions::AppendFailure::Storage(error, latest)) => {
            let mut response = storage_error(&error);
            if let Some(offset) = latest {
                response.headers_mut().insert(
                    "upload-offset",
                    offset.get().to_string().parse().expect("decimal is a valid header"),
                );
            }
            Ok(response)
        }
    }
}

pub async fn delete(
    user: Authenticated<User>,
    Params(path): Params<TusPath>,
    request: Request,
) -> laravel::Result<Response> {
    if duplicate_header(&request) {
        return Ok(response(StatusCode::BAD_REQUEST, "Ambiguous duplicate TUS header."));
    }
    if !check_version(&request) {
        return Ok(version_error());
    }
    let owner = user_id(&user)?;
    let info = match lookup_tus(owner, &path.id).await {
        Ok(info) => info,
        Err(response) => return Ok(response),
    };
    if matches!(info.state.as_str(), "publishing" | "verifying" | "needs_review") {
        return Ok(response(
            StatusCode::CONFLICT,
            "The upload is already in its publication or reconciliation phase.",
        ));
    }
    if !info.terminated
        && let Err(error) = durable::terminate_tus(owner, info.id).await
    {
        return Ok(storage_error(&error));
    }
    Ok(Response::new("")
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Tus-Resumable", VERSION)
        .with_header("Cache-Control", "no-store"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_error_responses_distinguish_capacity_from_io() {
        use crate::domains::transfers::durable::spool::classify_disk_io;
        for errno in [rustix::io::Errno::NOSPC, rustix::io::Errno::DQUOT] {
            let error = classify_disk_io(std::io::Error::from_raw_os_error(errno.raw_os_error()).into());
            assert_eq!(storage_error(&error).status(), StatusCode::INSUFFICIENT_STORAGE);
        }
        let error = classify_disk_io(std::io::Error::from_raw_os_error(rustix::io::Errno::IO.raw_os_error()).into());
        assert_eq!(storage_error(&error).status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn base64_decoder_rejects_noncanonical_padding() {
        assert_eq!(decode_base64("YWJj").unwrap(), b"abc");
        assert_eq!(decode_base64("YWI=").unwrap(), b"ab");
        assert_eq!(decode_base64("YQ==").unwrap(), b"a");
        for invalid in ["YQ=", "Y===", "YQ=A", "YR==", "YWI=AAAA", "!!!!"] {
            assert!(decode_base64(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn metadata_parser_checks_tokens_duplicates_and_binary_base64() {
        assert!(valid_metadata("filename dGVzdC50eHQ=,filetype dGV4dC9wbGFpbg==", 128));
        assert!(valid_metadata("empty", 128));
        assert!(valid_metadata("", 128));
        assert!(!valid_metadata("bad key", 128));
        assert!(!valid_metadata("name YQ==,name Yg==", 128));
        assert!(!valid_metadata("name !!!", 128));
        assert!(valid_metadata("name /w==", 128));
        assert!(!valid_metadata("name YQ==", 2));
    }

    #[test]
    fn checksum_algorithms_distinguish_malformed_and_mismatch() {
        for (algorithm, expected) in [
            ("sha1", Sha1::digest(b"hello").to_vec()),
            ("sha256", Sha256::digest(b"hello").to_vec()),
        ] {
            let encoded = format!("{algorithm} {}", STANDARD.encode(expected));
            assert_eq!(verify_checksum(&encoded, b"hello"), Ok(()));
            assert_eq!(verify_checksum(&encoded, b"world"), Err(ChecksumError::Mismatch));
        }
        assert_eq!(verify_checksum("sha1 abc=", b"hello"), Err(ChecksumError::Malformed));
        assert_eq!(verify_checksum("md5 YQ==", b"hello"), Err(ChecksumError::Malformed));
    }

    #[test]
    fn expiry_date_uses_rfc_7231_gmt_format() {
        assert_eq!(http_date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(http_date(1_700_000_000), "Tue, 14 Nov 2023 22:13:20 GMT");
    }

    #[test]
    fn opaque_upload_ids_are_canonical_uuids() {
        assert!(valid_uuid("550e8400-e29b-41d4-a716-446655440000"));
        assert!(!valid_uuid("550E8400-E29B-41D4-A716-446655440000"));
        assert!(!valid_uuid("../../users/1"));
    }
}

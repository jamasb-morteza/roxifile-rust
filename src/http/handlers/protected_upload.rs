//! Protected registration and scoped opaque metadata transport. No keys,
//! decryption, plaintext admission or protected forwarding are implemented here.
use super::tus;
use crate::{
    config::{SpoolStorage, TusProtocol},
    models::User,
    support::{
        catalog,
        telegram::{
            provider::{self, ProviderError},
            registry::ProtectedUploadMode,
        },
        transfers::{
            FileSize,
            durable::{self, spool::TusReservationOptions},
        },
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{
    auth::Authenticated,
    config::Section,
    db,
    http::{Request, Response, StatusCode},
    prelude::Params,
};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

const MAX_BODY: usize = 128 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    length: u64,
    connection_id: i64,
    directory_id: Option<i64>,
    filename: String,
    encryption_header: String,
    expected_sha256: String,
    protected_metadata: Option<OpaqueMetadata>,
    plaintext_mime: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OpaqueMetadata {
    version: u8,
    salt: String,
    iv: String,
    ciphertext: String,
}

struct Descriptor {
    header: Vec<u8>,
    digest: Vec<u8>,
    metadata: Option<String>,
}

fn canonical_base64(value: &str, max: usize) -> Option<Vec<u8>> {
    if value.len() > max {
        return None;
    }
    let bytes = STANDARD.decode(value).ok()?;
    (STANDARD.encode(&bytes) == value).then_some(bytes)
}

impl Registration {
    fn descriptor(&self) -> Option<Descriptor> {
        if self.connection_id <= 0
            || self.directory_id.is_some_and(|id| id <= 0)
            || !catalog::valid_name(&self.filename)
        {
            return None;
        }
        let header = canonical_base64(&self.encryption_header, 88)?;
        let fixed: &[u8; 64] = header.as_slice().try_into().ok()?;
        if crate::support::transfers::protected::ciphertext_size(fixed, self.connection_id as u64) != Some(self.length)
        {
            return None;
        }
        if self.expected_sha256.len() != 64
            || !self
                .expected_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let digest = (0..64)
            .step_by(2)
            .map(|i| u8::from_str_radix(&self.expected_sha256[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let metadata = if let Some(value) = &self.protected_metadata {
            if self.plaintext_mime.is_some()
                || self.filename.len() > 128
                || !self
                    .filename
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || value.version != 1
                || canonical_base64(&value.salt, 44)?.len() != 32
                || canonical_base64(&value.iv, 16)?.len() != 12
                || canonical_base64(&value.ciphertext, 100000)?.len() < 16
            {
                return None;
            }
            Some(serde_json::to_string(value).ok()?)
        } else {
            if let Some(mime) = &self.plaintext_mime {
                let (kind, sub) = mime.split_once('/')?;
                let valid = |s: &str| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&b))
                };
                if mime.len() > 255 || !valid(kind) || !valid(sub) {
                    return None;
                }
            }
            None
        };
        Some(Descriptor {
            header,
            digest,
            metadata,
        })
    }
}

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
    let size = FileSize::new(input.length)?;
    let result = db::transaction(async |_| {
        if input.directory_id.is_some() {
            catalog::lock_owner(owner).await?;
            catalog::require_visible(owner, input.directory_id)
                .await
                .map_err(|_| ProviderError::Unavailable)?;
        }
        let reservation = spool
            .reserve_tus(
                owner,
                size,
                NonZeroU32::new(config.part_size_bytes).unwrap(),
                NonZeroU32::new(config.provider_part_limit).unwrap(),
                NonZeroU32::new(config.parallel_parts).unwrap(),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: config.upload_ttl_seconds as i32,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &reservation.0).await?.id;
        let mode = if descriptor.metadata.is_some() {
            ProtectedUploadMode::ContentsAndMetadata
        } else {
            ProtectedUploadMode::Contents
        };
        provider::bind_protected(owner, id, input.connection_id, mode).await?;
        catalog::set_upload_directory(owner, id.get(), input.directory_id).await?;
        let key = id.get();
        let header = descriptor.header.as_slice();
        let digest = descriptor.digest.as_slice();
        let filename = input.filename.as_str();
        let metadata = descriptor.metadata.as_deref();
        let mime = input.plaintext_mime.as_deref();
        let changed = db::query!(
            "UPDATE upload_transfers SET protected_header={header},expected_ciphertext_sha256={digest},
            protected_filename={filename},protected_metadata=CAST({metadata} AS jsonb),protected_plaintext_mime={mime}
            WHERE id={key} AND user_id={owner} AND protected_header IS NULL AND ingress_bytes=0 AND state='queued'"
        )
        .update()
        .await?;
        if changed != 1 {
            return Err(durable::DurableError::CorruptCheckpoint.into());
        }
        Ok::<_, laravel::Error>(reservation)
    })
    .await;
    match result {
        Ok((public, expires)) => Ok(tus::response(StatusCode::CREATED, "")
            .with_header("Location", format!("/tus/{public}"))
            .with_header("Upload-Offset", "0")
            .with_header("Upload-Expires", tus::http_date(expires))),
        Err(e) => Ok(match e.downcast_ref::<ProviderError>() {
            Some(ProviderError::Unavailable) => {
                tus::response(StatusCode::NOT_FOUND, "Storage destination unavailable.")
            }
            Some(_) => tus::response(StatusCode::CONFLICT, "Storage destination unsupported."),
            None => tus::storage_error(&e),
        }),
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
    let public = path.id.as_str();
    let row = db::query!(
        "SELECT t.protected_filename,t.protected_metadata::text AS envelope,b.session_id
        FROM upload_transfers t
        JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id AND s.telegram_account_id=b.account_id
        WHERE t.user_id={owner} AND t.tus_id=CAST({public} AS uuid) AND t.tus_enabled
        AND t.protected_header IS NOT NULL AND t.protected_metadata IS NOT NULL
        AND t.tus_terminated_at IS NULL AND t.tus_expires_at>clock_timestamp() AND t.state='queued'
        AND s.kind='personal' AND s.state='authorized' AND s.verified_home_dc=b.dc_id
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
        AND s.protected_upload_mode='contents_and_metadata'"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(unavailable());
    };
    let filename = row.try_get::<String>("protected_filename")?;
    let envelope = serde_json::from_str::<OpaqueMetadata>(&row.try_get::<String>("envelope")?)?;
    Ok(Response::new(serde_json::to_string(&serde_json::json!({
        "filename":filename,
        "connection_id":row.try_get::<i64>("session_id")?.to_string(),
        "protected_metadata":envelope,
    }))?)
    .with_header("Content-Type", "application/json")
    .with_header("Cache-Control", "private, no-store"))
}

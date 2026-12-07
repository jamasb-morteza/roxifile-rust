use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use super::links::validate_expiry_seconds;
use crate::domains::protection::dto::devices::validate_fingerprint;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WrappedKeyEnvelope {
    pub version: u8,
    pub algorithm: String,
    #[serde(rename = "wrappedKey")]
    pub wrapped_key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EncryptedGrantSummary {
    pub id: String,
    pub owner_id: String,
    pub file_id: String,
    pub recipient_user_id: String,
    pub recipient_device_id: String,
    pub recipient_fingerprint: String,
    pub header_b64: String,
    pub wrapped_key_envelope: WrappedKeyEnvelope,
    pub replay_nonce: String,
    pub expires_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
    pub access_count: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct EncryptedGrantLists {
    pub outgoing: Vec<EncryptedGrantSummary>,
    pub incoming: Vec<EncryptedGrantSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConsumedEncryptedGrant {
    pub grant: EncryptedGrantSummary,
    pub next_replay_nonce: String,
}

#[derive(Clone, Debug)]
pub struct CreateEncryptedGrantInput {
    pub file_id: i64,
    pub recipient_user_id: i64,
    pub recipient_device_id: i64,
    pub recipient_fingerprint: String,
    pub header_b64: String,
    pub wrapped_key_envelope: WrappedKeyEnvelope,
    pub expires_in_seconds: Option<i64>,
}

pub fn validate_encrypted_grant(input: &CreateEncryptedGrantInput) -> laravel::Result<String> {
    if input.file_id <= 0 || input.recipient_user_id <= 0 || input.recipient_device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid encrypted grant identifiers."));
    }
    let clean_fp = validate_fingerprint(&input.recipient_fingerprint)?;

    if input.header_b64.len() != 88 {
        return Err(laravel::abort_with(
            422,
            "Encrypted grant header must be 64 base64 bytes.",
        ));
    }
    let decoded_header = STANDARD
        .decode(&input.header_b64)
        .map_err(|_| laravel::abort_with(422, "Invalid encrypted grant header encoding."))?;
    if decoded_header.len() != 64 || STANDARD.encode(&decoded_header) != input.header_b64 {
        return Err(laravel::abort_with(422, "Invalid ROXIF001 grant header."));
    }

    if input.wrapped_key_envelope.version != 1 || input.wrapped_key_envelope.algorithm != "RSA-OAEP-256" {
        return Err(laravel::abort_with(422, "Unsupported wrapped key algorithm."));
    }
    if input.wrapped_key_envelope.wrapped_key.len() != 512 {
        return Err(laravel::abort_with(
            422,
            "Wrapped file key must be canonical 384-byte RSA-OAEP ciphertext.",
        ));
    }
    let decoded_wrapped = STANDARD
        .decode(&input.wrapped_key_envelope.wrapped_key)
        .map_err(|_| laravel::abort_with(422, "Invalid wrapped key encoding."))?;
    if decoded_wrapped.len() != 384 || STANDARD.encode(&decoded_wrapped) != input.wrapped_key_envelope.wrapped_key {
        return Err(laravel::abort_with(422, "Invalid wrapped file key envelope."));
    }

    validate_expiry_seconds(input.expires_in_seconds)?;
    Ok(clean_fp)
}

pub fn validate_replay_nonce(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(laravel::abort_with(422, "Invalid encrypted grant replay nonce."));
    }
    Ok(trimmed.to_owned())
}

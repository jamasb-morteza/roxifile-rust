use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub public_key_spki: String,
    pub algorithm: String,
    pub status: String,
    pub challenge_nonce: Option<String>,
    pub verified_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
    pub rotated_from_device_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrustedRecipientSummary {
    pub id: String,
    pub recipient_user_id: String,
    pub recipient_device_id: String,
    pub verified_fingerprint: String,
    pub public_key_spki: String,
    pub label: Option<String>,
    pub device_status: String,
}

#[derive(Clone, Debug)]
pub struct RegisterDeviceInput {
    pub name: String,
    pub fingerprint: String,
    pub public_key_spki: String,
}

#[derive(Clone, Debug)]
pub struct TrustRecipientInput {
    pub recipient_user_id: i64,
    pub recipient_device_id: i64,
    pub verified_fingerprint: String,
    pub label: Option<String>,
}

pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn validate_device_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid device name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_optional_label(raw: Option<&str>) -> laravel::Result<Option<String>> {
    match raw {
        None => Ok(None),
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.chars().count() > 80 || trimmed.chars().any(char::is_control) {
                return Err(laravel::abort_with(422, "Invalid recipient label."));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}

pub fn validate_fingerprint(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(laravel::abort_with(422, "Invalid device fingerprint."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_device_proof_digest(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(laravel::abort_with(422, "Invalid proof-of-possession digest."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_public_key_and_fingerprint(spki_b64: &str, fingerprint: &str) -> laravel::Result<(String, String)> {
    let clean_fp = validate_fingerprint(fingerprint)?;
    let trimmed = spki_b64.trim();
    if trimmed.is_empty()
        || trimmed.contains("PRIVATE KEY")
        || trimmed.contains("-----BEGIN")
        || trimmed.len() < 300
        || trimmed.len() > 2048
    {
        return Err(laravel::abort_with(422, "Invalid public key SPKI encoding."));
    }
    let decoded = STANDARD
        .decode(trimmed)
        .map_err(|_| laravel::abort_with(422, "Invalid public key SPKI base64."))?;
    if decoded.len() < 256 || decoded.len() > 1024 || STANDARD.encode(&decoded) != trimmed {
        return Err(laravel::abort_with(
            422,
            "Public key SPKI must be a canonical RSA-3072 key.",
        ));
    }
    let actual_fp = encode_hex(&Sha256::digest(&decoded));
    if !constant_time_eq(actual_fp.as_bytes(), clean_fp.as_bytes()) {
        return Err(laravel::abort_with(
            422,
            "Device fingerprint does not match public key SPKI.",
        ));
    }
    Ok((trimmed.to_owned(), clean_fp))
}

pub fn compute_device_proof_digest(user_id: i64, fingerprint: &str, challenge_nonce: &str) -> String {
    let payload = format!("roxifile:device-proof:v1:{user_id}:{fingerprint}:{challenge_nonce}");
    encode_hex(&Sha256::digest(payload.as_bytes()))
}

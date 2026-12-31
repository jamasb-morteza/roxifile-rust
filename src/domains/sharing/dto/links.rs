use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::creator_offers::PaywallPitchSummary;
use crate::domains::protection::dto::devices::encode_hex;

#[derive(Clone, Debug, Serialize)]
pub struct ShareLinkSummary {
    pub id: String,
    pub target_kind: String,
    pub target_id: String,
    pub audience: String,
    pub recipient_user_id: Option<String>,
    pub has_password: bool,
    pub allow_download: bool,
    pub max_downloads: Option<i32>,
    pub download_count: i32,
    pub expires_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedShareLink {
    pub link: ShareLinkSummary,
    pub token: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct IncomingShareSummary {
    pub id: String,
    pub owner_id: String,
    pub target_kind: String,
    pub target_id: String,
    pub audience: String,
    pub allow_download: bool,
    pub has_password: bool,
    pub max_downloads: Option<i32>,
    pub download_count: i32,
    pub expires_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AccessedShareResult {
    pub id: String,
    pub target_kind: String,
    pub target_id: String,
    pub allow_download: bool,
    pub download_count: i32,
    pub max_downloads: Option<i32>,
    pub downloaded: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicSharePreview {
    pub status: &'static str,
    pub token: String,
    pub share_id: Option<String>,
    pub target_kind: Option<String>,
    pub display_name: Option<String>,
    pub size_bytes: Option<String>,
    pub mime_type: Option<String>,
    pub is_protected: bool,
    pub has_password: bool,
    pub allow_download: bool,
    pub remaining_downloads: Option<i32>,
    pub expires_at_unix: Option<String>,
    pub deep_link_uri: Option<String>,
    pub paywall: Option<PaywallPitchSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SaveRequestSummary {
    pub id: String,
    pub share_link_id: String,
    pub source_owner_id: String,
    pub source_file_id: String,
    pub destination_directory_id: Option<String>,
    pub copied_name: String,
    pub size_bytes: String,
    pub expected_sha256: String,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct CreateShareLinkInput {
    pub target_kind: String,
    pub target_id: i64,
    pub audience: String,
    pub recipient_user_id: Option<i64>,
    pub password: Option<String>,
    pub expires_in_seconds: Option<i64>,
    pub max_downloads: Option<i32>,
    pub allow_download: bool,
}

pub fn generate_opaque_token() -> laravel::Result<(String, String)> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    let token = URL_SAFE_NO_PAD.encode(raw);
    let hash = encode_hex(&Sha256::digest(token.as_bytes()));
    Ok((token, hash))
}

pub fn hash_opaque_token(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 16 || trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid share token."));
    }
    Ok(encode_hex(&Sha256::digest(trimmed.as_bytes())))
}

pub fn validate_optional_password(raw: Option<&str>) -> laravel::Result<Option<String>> {
    match raw {
        None => Ok(None),
        Some(pw) => {
            if pw.is_empty() {
                return Ok(None);
            }
            if pw.len() < 4 || pw.len() > 72 {
                return Err(laravel::abort_with(422, "Password must be between 4 and 72 bytes."));
            }
            Ok(Some(pw.to_owned()))
        }
    }
}

pub fn validate_expiry_seconds(raw: Option<i64>) -> laravel::Result<Option<i64>> {
    match raw {
        None => Ok(None),
        Some(secs) => {
            if !(60..=31_536_000).contains(&secs) {
                return Err(laravel::abort_with(422, "Expiration window is out of range."));
            }
            Ok(Some(secs))
        }
    }
}

pub fn validate_create_link(input: &CreateShareLinkInput) -> laravel::Result<()> {
    if !matches!(input.target_kind.as_str(), "file" | "directory") || input.target_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid share target."));
    }
    if !matches!(input.audience.as_str(), "public" | "private" | "recipient") {
        return Err(laravel::abort_with(422, "Invalid share audience."));
    }
    if input.audience == "recipient" && input.recipient_user_id.is_none_or(|id| id <= 0) {
        return Err(laravel::abort_with(422, "Recipient account is required."));
    }
    if input.audience != "recipient" && input.recipient_user_id.is_some() {
        return Err(laravel::abort_with(
            422,
            "Recipient account applies only to recipient shares.",
        ));
    }
    if let Some(max) = input.max_downloads
        && !(1..=100_000).contains(&max)
    {
        return Err(laravel::abort_with(422, "Download limit is out of range."));
    }
    validate_expiry_seconds(input.expires_in_seconds)?;
    validate_optional_password(input.password.as_deref())?;
    Ok(())
}

pub fn validate_copied_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 255
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || matches!(trimmed, "." | "..")
        || trimmed.chars().any(char::is_control)
    {
        return Err(laravel::abort_with(422, "Invalid destination file name."));
    }
    Ok(trimmed.to_owned())
}

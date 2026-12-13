use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct S3ConnectionSummary {
    pub id: String,
    pub label: String,
    pub endpoint_url: String,
    pub region: String,
    pub bucket: String,
    pub key_prefix: String,
    pub access_key_id_masked: String,
    pub path_style: bool,
    pub enabled: bool,
    pub last_probe_ok: Option<bool>,
    pub last_probe_at_unix: Option<String>,
}

pub struct CreateS3ConnectionDto {
    pub label: String,
    pub endpoint_url: String,
    pub region: String,
    pub bucket: String,
    pub key_prefix: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub path_style: bool,
}

pub fn mask_access_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 6 {
        return "******".to_owned();
    }
    let head: String = trimmed.chars().take(4).collect();
    let tail: String = trimmed
        .chars()
        .rev()
        .take(2)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{head}…{tail}")
}

pub fn validate_bucket_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 3
        || trimmed.len() > 128
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
    {
        return Err(laravel::abort_with(422, "Invalid S3 bucket name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_region(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(laravel::abort_with(422, "Invalid S3 region."));
    }
    Ok(trimmed.to_owned())
}

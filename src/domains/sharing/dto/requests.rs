use serde::Serialize;

use super::links::{validate_copied_name, validate_expiry_seconds, validate_optional_password};

#[derive(Clone, Debug, Serialize)]
pub struct FileRequestSummary {
    pub id: String,
    pub directory_id: Option<String>,
    pub name: String,
    pub has_password: bool,
    pub max_submissions: Option<i32>,
    pub submission_count: i32,
    pub max_total_bytes: Option<String>,
    pub used_bytes: String,
    pub expires_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedFileRequest {
    pub request: FileRequestSummary,
    pub token: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileRequestSubmissionSummary {
    pub id: String,
    pub filename: String,
    pub size_bytes: String,
    pub sha256: String,
    pub submitted_by_user_id: Option<String>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SubmissionReceipt {
    pub submission_id: String,
    pub receipt_token: String,
    pub filename: String,
    pub size_bytes: String,
    pub sha256: String,
}

#[derive(Clone, Debug)]
pub struct CreateFileRequestInput {
    pub name: String,
    pub directory_id: Option<i64>,
    pub password: Option<String>,
    pub expires_in_seconds: Option<i64>,
    pub max_submissions: Option<i32>,
    pub max_total_bytes: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct SubmitFileRequestInput {
    pub filename: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub password: Option<String>,
}

pub fn validate_request_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid file request name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_create_request(input: &CreateFileRequestInput) -> laravel::Result<String> {
    let clean_name = validate_request_name(&input.name)?;
    if let Some(dir) = input.directory_id
        && dir <= 0
    {
        return Err(laravel::abort_with(422, "Invalid destination folder."));
    }
    if let Some(max) = input.max_submissions
        && !(1..=100_000).contains(&max)
    {
        return Err(laravel::abort_with(422, "Submission limit is out of range."));
    }
    if let Some(max_bytes) = input.max_total_bytes
        && max_bytes <= 0
    {
        return Err(laravel::abort_with(422, "Upload quota must be positive."));
    }
    validate_expiry_seconds(input.expires_in_seconds)?;
    validate_optional_password(input.password.as_deref())?;
    Ok(clean_name)
}

pub fn validate_submission(input: &SubmitFileRequestInput) -> laravel::Result<(String, String)> {
    let clean_name = validate_copied_name(&input.filename)?;
    if input.size_bytes < 0 {
        return Err(laravel::abort_with(422, "Invalid submission size."));
    }
    let sha = input.sha256.trim();
    if sha.len() != 64 || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(laravel::abort_with(422, "Invalid submission SHA-256 digest."));
    }
    Ok((clean_name, sha.to_owned()))
}

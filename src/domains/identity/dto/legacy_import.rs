use serde::{Deserialize, Serialize};

/// Row shape produced by the documented read-only export of the legacy `users` table.
#[derive(Debug, Deserialize)]
pub struct LegacyUser {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<String>,
    pub password: String,
    pub created_at: Option<String>,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct ImportReport {
    pub imported: usize,
    pub skipped_existing: usize,
    pub conflicts: Vec<String>,
    pub invalid: Vec<String>,
}

/// Legacy timestamps are `timestamp without time zone` stored as UTC.
pub fn utc_timestamp(value: &Option<String>) -> Option<String> {
    value.as_ref().map(|raw| {
        let trimmed = raw.trim();
        if trimmed.ends_with('Z') || trimmed.contains('+') {
            trimmed.to_owned()
        } else {
            format!("{trimmed}Z")
        }
    })
}

pub fn is_bcrypt_hash(hash: &str) -> bool {
    hash.len() == 60 && ["$2y$", "$2a$", "$2b$"].iter().any(|prefix| hash.starts_with(prefix))
}

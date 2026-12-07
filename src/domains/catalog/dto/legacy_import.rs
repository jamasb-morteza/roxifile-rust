use serde::Deserialize;

/// Row shape produced by the documented read-only export of the legacy `directories` table.
#[derive(Debug, Deserialize)]
pub struct LegacyDirectory {
    pub id: i64,
    pub user_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub deleted_at: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Default, serde::Serialize, PartialEq, Eq)]
pub struct DirectoryImportReport {
    pub imported: usize,
    pub skipped_existing: usize,
    pub conflicts: Vec<String>,
    pub invalid: Vec<String>,
}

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

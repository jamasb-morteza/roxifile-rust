use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct DuplicateFileEntry {
    pub id: String,
    pub name: String,
    pub directory_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuplicateFileGroup {
    pub sha256: String,
    pub size_bytes: i64,
    pub copy_count: i64,
    pub reclaimable_bytes: i64,
    pub files: Vec<DuplicateFileEntry>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuplicateReport {
    pub total_groups: usize,
    pub total_reclaimable_bytes: i64,
    pub groups: Vec<DuplicateFileGroup>,
}

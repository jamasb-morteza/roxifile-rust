use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct SyncChangeEntry {
    pub kind: String,
    pub id: String,
    pub directory_id: Option<String>,
    pub name: String,
    pub size_bytes: Option<String>,
    pub sha256: Option<String>,
    pub metadata_revision: Option<String>,
    pub trashed: bool,
    pub updated_at_unix: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SyncChangesPage {
    pub changes: Vec<SyncChangeEntry>,
    pub next_cursor_unix: i64,
    pub active_devices: i64,
    pub conflict_policy: &'static str,
}

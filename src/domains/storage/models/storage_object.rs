use laravel::{model::model, time::Timestamp};

/// Immutable content identity; one object per independently verified transfer.
#[model]
pub struct StorageObject {
    pub id: i64,
    pub user_id: i64,
    pub original_name: String,
    pub size_bytes: i64,
    #[serde(skip)]
    pub sha256: Vec<u8>,
    pub mime_type: String,
    pub mime_source: String,
    pub verified_at: Timestamp,
}

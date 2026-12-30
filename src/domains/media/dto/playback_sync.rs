use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct PlaybackSyncStateSummary {
    pub track_identity: Option<String>,
    pub track_id: Option<String>,
    pub playlist_id: Option<String>,
    pub position_ms: i64,
    pub queue_identities: Vec<String>,
    pub device_label: String,
    pub revision: i64,
    pub updated_at_unix: i64,
}

#[derive(Clone, Debug)]
pub struct UpsertPlaybackSyncStateInput {
    pub track_identity: Option<String>,
    pub track_id: Option<i64>,
    pub playlist_id: Option<i64>,
    pub position_ms: i64,
    pub queue_identities: Vec<String>,
    pub device_label: Option<String>,
    pub expected_revision: Option<i64>,
}

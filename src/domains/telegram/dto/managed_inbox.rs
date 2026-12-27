use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateCursor {
    pub pts: i32,
    pub qts: i32,
    pub date: i32,
    pub seq: i32,
    pub resync_required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingInboxMessage {
    pub peer_kind: String,
    pub peer_id: i64,
    pub message_id: i32,
    pub document_id: Option<i64>,
    pub dc_id: i32,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub media_kind: String,
    pub caption: String,
    pub message_date_unix: Option<i64>,
    pub outgoing: bool,
    pub sender_is_bot: bool,
    pub audio_title: Option<String>,
    pub audio_artist: Option<String>,
    pub audio_duration_seconds: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersistBatchResult {
    pub inserted_receipts: usize,
    pub affected_drives: Vec<(i64, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrainBatchResult {
    pub imported: usize,
    pub skipped_echo: usize,
    pub skipped_protected: usize,
    pub skipped_oversize: usize,
    pub skipped_duplicate: usize,
    pub skipped_rule: usize,
    pub quota_exceeded: usize,
    pub source_missing: usize,
    pub music_projected: usize,
    pub gallery_projected: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboxDriveRulesPatch {
    pub inbox_enabled: bool,
    pub inbox_directory_id: Option<i64>,
    pub inbox_import_documents: Option<bool>,
    pub inbox_import_audio: Option<bool>,
    pub inbox_import_video: Option<bool>,
    pub inbox_import_photos: Option<bool>,
    pub inbox_project_music: Option<bool>,
    pub inbox_project_gallery: Option<bool>,
    pub inbox_duplicate_policy: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueChannelInboxDrive {
    pub drive_id: i64,
    pub generation: i64,
    pub channel_chat_id: i64,
    pub cursor_message_id: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct InboxDriveSummary {
    pub id: String,
    pub label: String,
    pub destination_kind: String,
    pub destination_title: Option<String>,
    pub state: String,
    pub inbox_allowed: bool,
    pub inbox_enabled: bool,
    pub inbox_directory_id: Option<String>,
    pub inbox_cursor_message_id: i32,
    pub inbox_last_drained_at_unix: Option<String>,
    pub inbox_last_error: Option<String>,
    pub inbox_import_documents: bool,
    pub inbox_import_audio: bool,
    pub inbox_import_video: bool,
    pub inbox_import_photos: bool,
    pub inbox_project_music: bool,
    pub inbox_project_gallery: bool,
    pub inbox_duplicate_policy: String,
    pub pending_count: i64,
    pub imported_count: i64,
    pub missing_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct InboxReceiptSummary {
    pub id: String,
    pub drive_id: String,
    pub peer_kind: String,
    pub message_id: i32,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: String,
    pub media_kind: String,
    pub is_protected_payload: bool,
    pub audio_title: Option<String>,
    pub audio_artist: Option<String>,
    pub audio_duration_seconds: i32,
    pub state: String,
    pub file_id: Option<String>,
    pub music_track_id: Option<String>,
    pub gallery_projected: bool,
    pub duplicate_of_file_id: Option<String>,
    pub failure_reason: Option<String>,
    pub message_date_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedInboxOverview {
    pub inbox_allowed: bool,
    pub drives: Vec<InboxDriveSummary>,
    pub receipts: Vec<InboxReceiptSummary>,
}

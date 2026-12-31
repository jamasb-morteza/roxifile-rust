use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaChatSummary {
    pub id: String,
    pub session_id: Option<String>,
    pub peer_kind: String,
    pub external_chat_id: String,
    pub title: String,
    pub username: Option<String>,
    pub last_synced_message_id: i64,
    #[serde(default)]
    pub history_complete: bool,
    #[serde(default)]
    pub history_in_progress: bool,
    pub synced_track_count: i64,
    pub last_synced_at_unix: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UpsertMediaChatInput {
    pub session_id: Option<i64>,
    pub peer_kind: String,
    pub external_chat_id: String,
    pub title: String,
    pub username: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DiscoveredMessageTrack {
    pub external_message_id: i64,
    pub telegram_document_id: Option<i64>,
    pub fingerprint: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub duration_seconds: i32,
    pub size_bytes: i64,
    pub mime_type: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SyncChatTracksInput {
    pub full_resync: bool,
    pub playlist_id: Option<i64>,
    pub tracks: Vec<DiscoveredMessageTrack>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub(crate) enum SyncStage {
    Connecting,
    Fetching,
    Indexing {
        scanned: usize,
    },
    Saving {
        tracks: usize,
    },
    PageSaved {
        pages: usize,
        scanned: usize,
        inserted: i64,
        total_tracks: i64,
    },
}

pub(crate) type SyncReporter = tokio::sync::mpsc::Sender<SyncStage>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncChatTracksResult {
    pub chat: MediaChatSummary,
    pub inserted: i64,
    #[serde(default)]
    pub relinked: i64,
    pub duplicates_skipped: i64,
    pub skipped_before_cursor: i64,
    #[serde(default)]
    pub playlist_added: i64,
}

#[derive(Clone, Debug)]
pub struct RegisterStorageTrackInput {
    pub file_id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub duration_seconds: i32,
    pub cover_file_id: Option<i64>,
    pub fingerprint: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackSummary {
    pub id: String,
    pub owner_user_id: String,
    pub source_kind: String,
    pub file_id: Option<String>,
    pub telegram_document_id: Option<String>,
    pub media_chat_id: Option<String>,
    pub external_message_id: Option<i64>,
    pub copied_from_track_id: Option<String>,
    pub track_identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_seconds: i32,
    pub size_bytes: i64,
    pub mime_type: String,
    pub cover_file_id: Option<String>,
    pub favorite: bool,
    pub rating: Option<i16>,
    pub play_count: i64,
    pub total_listened_seconds: i64,
    pub completed_count: i64,
    pub skip_count: i64,
    pub last_played_at_unix: Option<String>,
    pub tags: Vec<String>,
    #[serde(default)]
    pub has_lyrics: bool,
    #[serde(default)]
    pub has_dossier: bool,
    #[serde(default)]
    pub is_public_showcase: bool,
    #[serde(default)]
    pub comment_count: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct TrackListQuery {
    pub q: Option<String>,
    pub source_kind: Option<String>,
    pub favorite: Option<bool>,
    pub min_rating: Option<i16>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub tag: Option<String>,
    pub sort: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrackListResponse {
    pub data: Vec<TrackSummary>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
}

#[derive(Clone, Debug)]
pub struct UpdateTrackPreferenceInput {
    pub favorite: Option<bool>,
    pub rating: Option<Option<i16>>,
}

#[derive(Clone, Debug)]
pub struct RecordPlaybackInput {
    pub listened_seconds: i32,
    pub completed: bool,
    pub skipped: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListeningEventSummary {
    pub id: String,
    pub track_id: String,
    pub track_title: String,
    pub playlist_id: Option<String>,
    pub listener_user_id: Option<String>,
    pub shared_playback: bool,
    pub listened_seconds: i32,
    pub completed: bool,
    pub skipped: bool,
    pub played_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListeningStatsSummary {
    pub total_plays: i64,
    pub total_listened_seconds: i64,
    pub unique_tracks_played: i64,
    pub shared_plays: i64,
    pub shared_listened_seconds: i64,
    pub completed_plays: i64,
    pub skipped_plays: i64,
    pub completion_rate_pct: i64,
    pub top_tracks: Vec<TrackSummary>,
    pub recent_events: Vec<ListeningEventSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListeningWrappedSummary {
    pub period_kind: String,
    pub year: i32,
    pub month: Option<u32>,
    pub period_label: String,
    pub total_plays: i64,
    pub total_listened_seconds: i64,
    pub total_listened_minutes: i64,
    pub unique_tracks: i64,
    pub completion_rate_pct: i64,
    pub peak_hour_utc: Option<u8>,
    pub excluded_protected_count: i64,
    pub top_artists: Vec<roxifile_core::music::WrappedStatItem>,
    pub top_genres: Vec<roxifile_core::music::WrappedStatItem>,
    pub top_tracks: Vec<roxifile_core::music::WrappedStatItem>,
    pub card_svg: String,
}

pub fn validate_text_required(raw: &str, max_chars: usize, label: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max_chars || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_text_optional(raw: Option<&str>, max_chars: usize, label: &str) -> laravel::Result<String> {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.chars().count() > max_chars || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_peer_kind(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "chat" | "channel" | "saved_messages") {
        return Err(laravel::abort_with(422, "Invalid peer kind."));
    }
    Ok(normalized)
}

pub fn validate_fingerprint(raw: Option<&str>) -> laravel::Result<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(hex) => {
            let lower = hex.to_ascii_lowercase();
            if lower.len() != 64 || !lower.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(laravel::abort_with(422, "Invalid track fingerprint."));
            }
            Ok(Some(lower))
        }
    }
}

pub fn validate_mime_type(raw: Option<&str>) -> laravel::Result<String> {
    let trimmed = raw.unwrap_or("audio/mpeg").trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 128
        || !trimmed.contains('/')
        || trimmed.chars().any(char::is_control)
    {
        return Err(laravel::abort_with(422, "Invalid media MIME type."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_rating(rating: Option<i16>) -> laravel::Result<Option<i16>> {
    if let Some(val) = rating
        && !(1..=5).contains(&val)
    {
        return Err(laravel::abort_with(422, "Rating must be between 1 and 5."));
    }
    Ok(rating)
}

pub fn validate_tag_ids(tag_ids: &[i64]) -> laravel::Result<Vec<i64>> {
    if tag_ids.is_empty() || tag_ids.len() > 20 {
        return Err(laravel::abort_with(422, "Provide between 1 and 20 tags."));
    }
    let mut out = Vec::with_capacity(tag_ids.len());
    for &id in tag_ids {
        if id <= 0 {
            return Err(laravel::abort_with(422, "Invalid tag identifier."));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

pub fn validate_sort(raw: Option<&str>) -> laravel::Result<&'static str> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("recent") => Ok("recent"),
        Some("title") => Ok("title"),
        Some("artist") => Ok("artist"),
        Some("plays") => Ok("plays"),
        Some("rating") => Ok("rating"),
        Some(_) => Err(laravel::abort_with(422, "Invalid track sort mode.")),
    }
}

pub fn normalize_pagination(page: Option<i64>, per_page: Option<i64>) -> laravel::Result<(i64, i64, i64)> {
    let p = page.unwrap_or(1);
    let pp = per_page.unwrap_or(25);
    if p < 1 {
        return Err(laravel::abort_with(422, "Page must be at least 1."));
    }
    if !(1..=200).contains(&pp) {
        return Err(laravel::abort_with(422, "per_page must be between 1 and 200."));
    }
    let offset = (p - 1).saturating_mul(pp);
    Ok((p, pp, offset))
}

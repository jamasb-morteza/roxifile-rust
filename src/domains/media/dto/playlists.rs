use crate::domains::media::dto::library::{
    TrackSummary, validate_rating, validate_text_optional, validate_text_required,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistFolderSummary {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SmartPlaylistRules {
    pub favorite: Option<bool>,
    pub min_rating: Option<i16>,
    pub genre: Option<String>,
    pub artist: Option<String>,
    pub tag: Option<String>,
    pub source_kind: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CreatePlaylistInput {
    pub folder_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub kind: String,
    pub smart_rules: Option<SmartPlaylistRules>,
    pub cover_file_id: Option<i64>,
    pub visibility: String,
    pub collaborative: bool,
    pub allow_guest_playback: bool,
    pub allow_contributor_copy: bool,
    pub encrypted: bool,
    pub subscriber_only: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PlaylistListQuery {
    pub q: Option<String>,
    pub folder_id: Option<i64>,
    pub kind: Option<String>,
    pub tag: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistSummary {
    pub id: String,
    pub owner_id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub cover_file_id: Option<String>,
    pub visibility: String,
    pub collaborative: bool,
    pub allow_guest_playback: bool,
    pub allow_contributor_copy: bool,
    pub encrypted: bool,
    pub subscriber_only: bool,
    pub follower_count: i64,
    pub like_count: i64,
    pub track_count: i64,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistCollaboratorSummary {
    pub user_id: String,
    pub name: String,
    pub email: String,
    pub role: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistSnapshotSummary {
    pub id: String,
    pub label: String,
    pub track_ids: Vec<String>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistTrackMeta {
    pub track_id: String,
    pub added_by_user_id: String,
    pub copy_authorized: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistDetail {
    pub playlist: PlaylistSummary,
    pub role: Option<String>,
    pub followed_by_actor: bool,
    pub liked_by_actor: bool,
    pub smart_rules: Option<SmartPlaylistRules>,
    pub tracks: Vec<TrackSummary>,
    pub track_meta: Vec<PlaylistTrackMeta>,
    pub collaborators: Vec<PlaylistCollaboratorSummary>,
    pub snapshots: Vec<PlaylistSnapshotSummary>,
}

#[derive(Clone, Debug, Default)]
pub struct UpdatePlaylistInput {
    pub folder_id: Option<Option<i64>>,
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub smart_rules: Option<SmartPlaylistRules>,
    pub cover_file_id: Option<Option<i64>>,
    pub visibility: Option<String>,
    pub collaborative: Option<bool>,
    pub allow_guest_playback: Option<bool>,
    pub allow_contributor_copy: Option<bool>,
    pub encrypted: Option<bool>,
    pub subscriber_only: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RestoreSnapshotResult {
    pub tracks: Vec<TrackSummary>,
    pub restored_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicPlaylistTrackPreview {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_seconds: Option<i32>,
    pub copy_authorized: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicPlaylistPageData {
    pub id: String,
    pub name: String,
    pub description: String,
    pub curator_name: String,
    pub curator_handle: Option<String>,
    pub tags: Vec<String>,
    pub track_count: i64,
    pub total_duration_seconds: i64,
    pub follower_count: i64,
    pub like_count: i64,
    pub allow_guest_playback: bool,
    pub subscriber_only: bool,
    pub subscriber_locked: bool,
    pub deep_link_uri: String,
    pub tracks: Vec<PublicPlaylistTrackPreview>,
}

#[derive(Clone, Debug)]
pub struct MutatePlaylistTracksInput {
    pub op: String,
    pub track_ids: Vec<i64>,
    pub copy_authorized: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ToggleStateResult {
    pub active: bool,
    pub count: i64,
}

pub fn validate_playlist_name(raw: &str) -> laravel::Result<String> {
    validate_text_required(raw, 120, "playlist name")
}

pub fn validate_folder_name(raw: &str) -> laravel::Result<String> {
    validate_text_required(raw, 120, "folder name")
}

pub fn validate_snapshot_label(raw: &str) -> laravel::Result<String> {
    validate_text_required(raw, 120, "snapshot label")
}

pub fn validate_playlist_description(raw: Option<&str>) -> laravel::Result<String> {
    validate_text_optional(raw, 500, "playlist description")
}

pub fn validate_playlist_kind(raw: &str) -> laravel::Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !matches!(norm.as_str(), "manual" | "smart") {
        return Err(laravel::abort_with(422, "Invalid playlist kind."));
    }
    Ok(norm)
}

pub fn validate_visibility(raw: &str) -> laravel::Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !matches!(norm.as_str(), "private" | "shared" | "public") {
        return Err(laravel::abort_with(422, "Invalid playlist visibility."));
    }
    Ok(norm)
}

pub fn validate_collaborator_role(raw: &str) -> laravel::Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if !matches!(norm.as_str(), "viewer" | "contributor" | "editor") {
        return Err(laravel::abort_with(422, "Invalid collaborator role."));
    }
    Ok(norm)
}

pub fn validate_smart_rules(
    kind: &str,
    rules: Option<SmartPlaylistRules>,
) -> laravel::Result<Option<SmartPlaylistRules>> {
    if kind == "manual" {
        if rules.is_some() {
            return Err(laravel::abort_with(422, "Manual playlists do not accept smart_rules."));
        }
        return Ok(None);
    }
    let Some(mut r) = rules else {
        return Err(laravel::abort_with(422, "Smart playlists require smart_rules."));
    };
    r.min_rating = validate_rating(r.min_rating)?;
    r.genre = r
        .genre
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    r.artist = r
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    r.tag = r
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    r.source_kind = match r.source_kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(sk) if matches!(sk, "storage" | "chat" | "copied") => Some(sk.to_owned()),
        Some(_) => return Err(laravel::abort_with(422, "Invalid smart rule source_kind.")),
    };
    if r.favorite.is_none()
        && r.min_rating.is_none()
        && r.genre.is_none()
        && r.artist.is_none()
        && r.tag.is_none()
        && r.source_kind.is_none()
    {
        return Err(laravel::abort_with(
            422,
            "Smart playlists require at least one rule condition.",
        ));
    }
    Ok(Some(r))
}

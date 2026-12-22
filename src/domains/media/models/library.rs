use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;
use crate::domains::media::models::playlist::{MediaPlaylist, MediaPlaylistTrack};
use crate::domains::telegram::models::session::{TelegramChatDocument, TelegramSession};

#[model(table = "media_chats")]
pub struct MediaChat {
    pub id: i64,
    pub user_id: u64,
    pub peer_kind: String,
    pub external_chat_id: String,
    pub title: String,
    pub username: Option<String>,
    #[default]
    pub last_synced_message_id: i64,
    #[default]
    pub synced_track_count: i64,
    pub last_synced_at: Option<Timestamp>,
    pub session_id: Option<i64>,
    pub history_through_id: Option<i32>,
    pub history_before_id: Option<i32>,
    pub history_peak_id: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "session_id")]
    pub session: BelongsTo<Option<TelegramSession>>,
    #[has_many(foreign_key = "media_chat_id")]
    pub tracks: HasMany<MediaTrack>,
}

pub struct MediaChatPolicy;

#[policy]
impl MediaChatPolicy {
    pub fn view(user: &User, chat: &MediaChat) -> bool {
        user.id == chat.user_id
    }

    pub fn update(user: &User, chat: &MediaChat) -> bool {
        user.id == chat.user_id
    }

    pub fn delete(user: &User, chat: &MediaChat) -> bool {
        user.id == chat.user_id
    }
}

#[model(table = "media_tracks")]
pub struct MediaTrack {
    pub id: i64,
    pub user_id: u64,
    pub source_kind: String,
    pub file_id: Option<i64>,
    pub media_chat_id: Option<i64>,
    pub external_message_id: Option<i64>,
    pub copied_from_track_id: Option<i64>,
    pub track_identity: String,
    pub title: String,
    #[default]
    pub artist: String,
    #[default]
    pub album: String,
    #[default]
    pub genre: String,
    #[default]
    pub duration_seconds: i32,
    #[default]
    pub size_bytes: i64,
    #[default]
    pub mime_type: String,
    pub cover_file_id: Option<i64>,
    #[default]
    pub favorite: bool,
    pub rating: Option<i16>,
    #[default]
    pub play_count: i64,
    #[default]
    pub total_listened_seconds: i64,
    #[default]
    pub completed_count: i64,
    #[default]
    pub skip_count: i64,
    pub last_played_at: Option<Timestamp>,
    pub telegram_document_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub file: BelongsTo<Option<File>>,
    #[belongs_to(foreign_key = "media_chat_id")]
    pub chat: BelongsTo<Option<MediaChat>>,
    #[belongs_to(foreign_key = "copied_from_track_id")]
    pub copied_from: BelongsTo<Option<MediaTrack>>,
    #[belongs_to(foreign_key = "telegram_document_id")]
    pub telegram_document: BelongsTo<Option<TelegramChatDocument>>,
    #[has_many(foreign_key = "track_id")]
    pub listening_events: HasMany<MediaListeningEvent>,
    #[belongs_to_many(foreign_join_key = "track_id", related_join_key = "playlist_id")]
    pub playlists: BelongsToMany<MediaPlaylist, MediaPlaylistTrack>,
}

impl MediaTrack {
    pub fn favorites() -> Condition {
        MediaTrack::favorite.eq(true)
    }
}

pub struct MediaTrackPolicy;

#[policy]
impl MediaTrackPolicy {
    pub fn view(user: &User, track: &MediaTrack) -> bool {
        user.id == track.user_id
    }

    pub fn update(user: &User, track: &MediaTrack) -> bool {
        user.id == track.user_id
    }

    pub fn delete(user: &User, track: &MediaTrack) -> bool {
        user.id == track.user_id
    }
}

#[model(table = "media_listening_events")]
pub struct MediaListeningEvent {
    pub id: i64,
    pub owner_user_id: u64,
    pub listener_user_id: Option<u64>,
    pub track_id: i64,
    pub playlist_id: Option<i64>,
    #[default]
    pub shared_playback: bool,
    pub listened_seconds: i32,
    #[default]
    pub completed: bool,
    #[default]
    pub skipped: bool,
    #[default]
    pub played_at: Timestamp,

    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "listener_user_id")]
    pub listener: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "track_id")]
    pub track: BelongsTo<MediaTrack>,
}

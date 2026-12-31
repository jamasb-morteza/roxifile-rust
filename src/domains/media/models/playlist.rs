use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, join_row, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::identity::models::user::User;
use crate::domains::media::models::library::MediaTrack;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistMemberRole {
    Viewer,
    Contributor,
    Editor,
}

#[join_row(table = "media_playlist_members")]
pub struct MediaPlaylistMember {
    pub role: PlaylistMemberRole,
    #[default]
    pub joined_at: Timestamp,
}

#[join_row(table = "media_playlist_tracks")]
pub struct MediaPlaylistTrack {
    pub position: i32,
    pub added_by_user_id: u64,
    #[default]
    pub copy_authorized: bool,
    #[default]
    pub added_at: Timestamp,
}

#[model(table = "media_playlist_folders")]
pub struct MediaPlaylistFolder {
    pub id: i64,
    pub user_id: u64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "parent_id")]
    pub parent: BelongsTo<Option<MediaPlaylistFolder>>,
    #[has_many(foreign_key = "parent_id")]
    pub children: HasMany<MediaPlaylistFolder>,
    #[has_many(foreign_key = "folder_id")]
    pub playlists: HasMany<MediaPlaylist>,
}

pub struct MediaPlaylistFolderPolicy;

#[policy]
impl MediaPlaylistFolderPolicy {
    pub fn view(user: &User, folder: &MediaPlaylistFolder) -> bool {
        user.id == folder.user_id
    }

    pub fn update(user: &User, folder: &MediaPlaylistFolder) -> bool {
        user.id == folder.user_id
    }

    pub fn delete(user: &User, folder: &MediaPlaylistFolder) -> bool {
        user.id == folder.user_id
    }
}

#[model(table = "media_playlists")]
pub struct MediaPlaylist {
    pub id: i64,
    pub owner_id: u64,
    pub folder_id: Option<i64>,
    pub name: String,
    #[default]
    pub description: String,
    #[default]
    pub kind: String,
    pub smart_rules: Option<serde_json::Value>,
    pub cover_file_id: Option<i64>,
    #[default]
    pub visibility: String,
    #[default]
    pub collaborative: bool,
    #[default]
    pub allow_guest_playback: bool,
    #[default]
    pub allow_contributor_copy: bool,
    #[default]
    pub encrypted: bool,
    #[default]
    pub subscriber_only: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "owner_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to(foreign_key = "folder_id")]
    pub folder: BelongsTo<Option<MediaPlaylistFolder>>,
    #[belongs_to_many(foreign_join_key = "playlist_id", related_join_key = "user_id")]
    pub members: BelongsToMany<User, MediaPlaylistMember>,
    #[belongs_to_many(foreign_join_key = "playlist_id", related_join_key = "track_id")]
    pub tracks: BelongsToMany<MediaTrack, MediaPlaylistTrack>,
    #[belongs_to_many(
        table = "media_playlist_follows",
        foreign_join_key = "playlist_id",
        related_join_key = "user_id"
    )]
    pub followers: BelongsToMany<User>,
    #[belongs_to_many(
        table = "media_playlist_likes",
        foreign_join_key = "playlist_id",
        related_join_key = "user_id"
    )]
    pub likers: BelongsToMany<User>,
    #[has_many(foreign_key = "playlist_id")]
    pub snapshots: HasMany<MediaPlaylistSnapshot>,
}

pub struct MediaPlaylistPolicy;

#[policy]
impl MediaPlaylistPolicy {
    pub async fn view(user: &User, playlist: &MediaPlaylist) -> laravel::Result<bool> {
        if user.id == playlist.owner_id || (playlist.visibility == "public" && !playlist.encrypted) {
            return Ok(true);
        }
        playlist.members().query().filter(User::id.eq(user.id)).exists().await
    }

    pub async fn update(user: &User, playlist: &MediaPlaylist) -> laravel::Result<bool> {
        if user.id == playlist.owner_id {
            return Ok(true);
        }
        playlist
            .members()
            .query()
            .filter(User::id.eq(user.id) & MediaPlaylistMember::role.eq(PlaylistMemberRole::Editor))
            .exists()
            .await
    }

    pub fn delete(user: &User, playlist: &MediaPlaylist) -> bool {
        user.id == playlist.owner_id
    }
}

#[model(table = "media_playlist_snapshots")]
pub struct MediaPlaylistSnapshot {
    pub id: i64,
    pub playlist_id: i64,
    pub created_by_user_id: u64,
    pub label: String,
    pub track_ids: serde_json::Value,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "playlist_id")]
    pub playlist: BelongsTo<MediaPlaylist>,
    #[belongs_to(foreign_key = "created_by_user_id")]
    pub created_by: BelongsTo<User>,
}

use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;
use crate::domains::media::models::library::MediaTrack;

#[model(table = "media_track_dossiers")]
pub struct MediaTrackDossier {
    #[key]
    pub track_id: i64,
    pub user_id: u64,
    #[default]
    pub is_public_showcase: bool,
    #[default]
    pub headline: String,
    #[default]
    pub story: String,
    #[default]
    pub artist_bio: String,
    #[default]
    pub fun_facts_json: serde_json::Value,
    #[default]
    pub credits_json: serde_json::Value,
    pub release_year: Option<i16>,
    #[default]
    pub mood: String,
    #[default]
    pub instruments: String,
    #[default]
    pub lyrics: String,
    #[default]
    pub lyrics_format: String,
    pub published_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "track_id")]
    pub track: BelongsTo<MediaTrack>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct MediaTrackDossierPolicy;

#[policy]
impl MediaTrackDossierPolicy {
    pub fn view(user: &User, dossier: &MediaTrackDossier) -> bool {
        user.id == dossier.user_id || dossier.is_public_showcase
    }

    pub fn update(user: &User, dossier: &MediaTrackDossier) -> bool {
        user.id == dossier.user_id
    }
}

#[model(table = "media_track_comments")]
pub struct MediaTrackComment {
    pub id: i64,
    pub track_id: i64,
    pub user_id: u64,
    pub body: String,
    pub timestamp_seconds: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "track_id")]
    pub track: BelongsTo<MediaTrack>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct MediaTrackCommentPolicy;

#[policy]
impl MediaTrackCommentPolicy {
    pub fn delete(user: &User, comment: &MediaTrackComment) -> bool {
        user.id == comment.user_id
    }
}

#[model(table = "media_track_showcase_reactions")]
pub struct MediaTrackShowcaseReaction {
    pub id: i64,
    pub track_id: i64,
    pub user_id: u64,
    #[default]
    pub liked: bool,
    pub rating: Option<i16>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "track_id")]
    pub track: BelongsTo<MediaTrack>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

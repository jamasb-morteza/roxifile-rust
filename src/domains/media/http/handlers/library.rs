use crate::domains::media::actions::library as actions;
use crate::domains::media::dto::library::{
    DiscoveredMessageTrack, RecordPlaybackInput, RegisterStorageTrackInput, SyncChatTracksInput, TrackListQuery,
    UpdateTrackPreferenceInput, UpsertMediaChatInput,
};
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    let id = raw
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    Ok(id)
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpsertMediaChatPayload {
    session_id: Option<i64>,
    #[validate(required, max_length(16))]
    peer_kind: String,
    #[validate(required, max_length(128))]
    external_chat_id: String,
    #[validate(required, max_length(255))]
    title: String,
    #[validate(max_length(128))]
    username: Option<String>,
}

#[laravel::input]
pub struct DiscoveredTrackPayload {
    #[validate(required, min_value(1))]
    external_message_id: i64,
    #[validate(max_length(64))]
    fingerprint: Option<String>,
    #[validate(required, max_length(255))]
    title: String,
    #[validate(max_length(255))]
    artist: Option<String>,
    #[validate(max_length(255))]
    album: Option<String>,
    #[validate(max_length(128))]
    genre: Option<String>,
    duration_seconds: Option<i32>,
    size_bytes: Option<i64>,
    #[validate(max_length(128))]
    mime_type: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SyncChatTracksPayload {
    full_resync: Option<bool>,
    playlist_id: Option<i64>,
    #[validate(required)]
    tracks: Vec<DiscoveredTrackPayload>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SyncChatLivePayload {
    progress: Option<bool>,
    all_history: Option<bool>,
    session_id: Option<i64>,
    full_resync: Option<bool>,
    limit: Option<i64>,
    playlist_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RegisterStorageTrackPayload {
    #[validate(required, min_value(1))]
    file_id: i64,
    #[validate(required, max_length(255))]
    title: String,
    #[validate(max_length(255))]
    artist: Option<String>,
    #[validate(max_length(255))]
    album: Option<String>,
    #[validate(max_length(128))]
    genre: Option<String>,
    duration_seconds: Option<i32>,
    cover_file_id: Option<i64>,
    #[validate(max_length(64))]
    fingerprint: Option<String>,
}

#[laravel::query]
pub struct TrackListQueryParams {
    q: Option<String>,
    source_kind: Option<String>,
    favorite: Option<bool>,
    min_rating: Option<i16>,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
    page: Option<i64>,
    per_page: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateTrackPreferencePayload {
    favorite: Option<bool>,
    rating: Option<i16>,
    clear_rating: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TrackTagsPayload {
    #[validate(required)]
    tag_ids: Vec<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RecordPlaybackPayload {
    listened_seconds: Option<i32>,
    completed: Option<bool>,
    skipped: Option<bool>,
}

pub async fn list_chats(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_chats(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn upsert_chat(
    user: Authenticated<User>,
    Valid(input): Valid<UpsertMediaChatPayload>,
) -> laravel::Result<Response> {
    let chat = actions::upsert_chat(
        &user,
        UpsertMediaChatInput {
            session_id: input.session_id,
            peer_kind: input.peer_kind,
            external_chat_id: input.external_chat_id,
            title: input.title,
            username: input.username,
        },
    )
    .await?;
    json(chat, StatusCode::CREATED)
}

pub async fn sync_chat_tracks(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<SyncChatTracksPayload>,
) -> laravel::Result<Response> {
    let tracks = input
        .tracks
        .into_iter()
        .map(|item| DiscoveredMessageTrack {
            external_message_id: item.external_message_id,
            telegram_document_id: None,
            fingerprint: item.fingerprint,
            title: item.title,
            artist: item.artist,
            album: item.album,
            genre: item.genre,
            duration_seconds: item.duration_seconds.unwrap_or(0),
            size_bytes: item.size_bytes.unwrap_or(0),
            mime_type: item.mime_type,
        })
        .collect();
    let res = actions::sync_chat_tracks(
        &user,
        parse_id(&id)?,
        SyncChatTracksInput {
            full_resync: input.full_resync.unwrap_or(false),
            playlist_id: input.playlist_id,
            tracks,
        },
    )
    .await?;
    json(res, StatusCode::OK)
}

pub async fn sync_chat_live(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<SyncChatLivePayload>,
) -> laravel::Result<Response> {
    let limit = match (input.all_history.unwrap_or(false), input.limit) {
        (true, None) => None,
        (false, None) => Some(50),
        (false, Some(count)) if (1..=i64::from(i32::MAX)).contains(&count) => Some(count as usize),
        _ => return Err(laravel::abort_with(422, "Invalid sync limit.")),
    };
    let chat_id = parse_id(&id)?;
    let full = input.full_resync.unwrap_or(false);
    let playlist_id = input.playlist_id;
    if input.progress == Some(true) {
        use laravel::http::Streamed;
        use serde_json::json;

        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let job = laravel::task::spawn(async move {
            actions::sync_chat_live_reporting(&user, chat_id, input.session_id, full, limit, playlist_id, Some(&tx))
                .await
        });
        return Ok(Response::new(Streamed::channel(move |sender| async move {
            sender.send("{\"stage\":\"preparing\"}\n").await?;
            while let Some(stage) = rx.recv().await {
                sender.send(format!("{}\n", serde_json::to_string(&stage)?)).await?;
            }
            let outcome = match job.await? {
                Ok(result) => json!({"stage": "complete", "result":result}),
                Err(error) => json!({
                    "stage": "error",
                    "status": error.status().as_u16(),
                    "message": crate::domains::telegram::discovery_service::public_error(&error),
                }),
            };
            sender.send(format!("{outcome}\n")).await?;
            Ok(())
        }))
        .with_header("Content-Type", "application/x-ndjson")
        .with_header("Cache-Control", "private, no-store, no-transform")
        .with_header("X-Accel-Buffering", "no"));
    }
    let res = actions::sync_chat_live(&user, chat_id, input.session_id, full, limit, playlist_id).await?;
    json(res, StatusCode::OK)
}

pub async fn register_storage_track(
    user: Authenticated<User>,
    Valid(input): Valid<RegisterStorageTrackPayload>,
) -> laravel::Result<Response> {
    let track = actions::register_storage_track(
        &user,
        RegisterStorageTrackInput {
            file_id: input.file_id,
            title: input.title,
            artist: input.artist,
            album: input.album,
            genre: input.genre,
            duration_seconds: input.duration_seconds.unwrap_or(0),
            cover_file_id: input.cover_file_id,
            fingerprint: input.fingerprint,
        },
    )
    .await?;
    json(track, StatusCode::CREATED)
}

pub async fn list_tracks(
    user: Authenticated<User>,
    Query(q): Query<TrackListQueryParams>,
) -> laravel::Result<Response> {
    let res = actions::list_tracks(
        &user,
        TrackListQuery {
            q: q.q,
            source_kind: q.source_kind,
            favorite: q.favorite,
            min_rating: q.min_rating,
            artist: q.artist,
            album: q.album,
            genre: q.genre,
            tag: q.tag,
            sort: q.sort,
            page: q.page,
            per_page: q.per_page,
        },
    )
    .await?;
    json(res, StatusCode::OK)
}

pub async fn update_track_preferences(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpdateTrackPreferencePayload>,
) -> laravel::Result<Response> {
    let rating = if input.clear_rating == Some(true) {
        Some(None)
    } else {
        input.rating.map(Some)
    };
    let track = actions::update_track_preferences(
        &user,
        parse_id(&id)?,
        UpdateTrackPreferenceInput {
            favorite: input.favorite,
            rating,
        },
    )
    .await?;
    json(track, StatusCode::OK)
}

pub async fn assign_track_tags(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<TrackTagsPayload>,
) -> laravel::Result<Response> {
    let track = actions::assign_track_tags(&user, parse_id(&id)?, input.tag_ids).await?;
    json(track, StatusCode::OK)
}

pub async fn unassign_track_tags(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<TrackTagsPayload>,
) -> laravel::Result<Response> {
    let track = actions::unassign_track_tags(&user, parse_id(&id)?, input.tag_ids).await?;
    json(track, StatusCode::OK)
}

pub async fn record_playback(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<RecordPlaybackPayload>,
) -> laravel::Result<Response> {
    let track = actions::record_playback(
        &user,
        parse_id(&id)?,
        RecordPlaybackInput {
            listened_seconds: input.listened_seconds.unwrap_or(0),
            completed: input.completed.unwrap_or(false),
            skipped: input.skipped.unwrap_or(false),
        },
    )
    .await?;
    json(track, StatusCode::OK)
}

pub async fn listening_stats(user: Authenticated<User>) -> laravel::Result<Response> {
    let stats = actions::listening_stats(&user).await?;
    json(stats, StatusCode::OK)
}

#[laravel::query]
pub struct WrappedQuery {
    pub period: Option<String>,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub locale: Option<String>,
}

fn parse_wrapped_period(raw: Option<&str>) -> laravel::Result<roxifile_core::music::WrappedPeriodKind> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(roxifile_core::music::WrappedPeriodKind::Monthly),
        Some(v) => roxifile_core::music::WrappedPeriodKind::parse(v)
            .ok_or_else(|| laravel::abort_with(422, "Period must be 'monthly' or 'yearly'.")),
    }
}

pub async fn wrapped(user: Authenticated<User>, Query(q): Query<WrappedQuery>) -> laravel::Result<Response> {
    let period = parse_wrapped_period(q.period.as_deref())?;
    let locale = q.locale.as_deref().unwrap_or("en");
    let data = actions::listening_wrapped(&user, period, q.year, q.month, locale).await?;
    json(data, StatusCode::OK)
}

pub async fn wrapped_svg(user: Authenticated<User>, Query(q): Query<WrappedQuery>) -> laravel::Result<Response> {
    let period = parse_wrapped_period(q.period.as_deref())?;
    let locale = q.locale.as_deref().unwrap_or("en");
    let data = actions::listening_wrapped(&user, period, q.year, q.month, locale).await?;
    Ok(Response::new(data.card_svg)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "image/svg+xml; charset=utf-8")
        .with_header(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; sandbox",
        )
        .with_header("X-Content-Type-Options", "nosniff")
        .with_header("Cache-Control", "private, no-store"))
}

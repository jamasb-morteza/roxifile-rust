use crate::domains::media::actions::playlists as actions;
use crate::domains::media::dto::library::RecordPlaybackInput;
use crate::domains::media::dto::playlists::{
    CreatePlaylistInput, MutatePlaylistTracksInput, PlaylistListQuery, SmartPlaylistRules, UpdatePlaylistInput,
};
use crate::models::User;
use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde::{Deserialize, Serialize};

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

fn parse_opt_i64(val: Option<serde_json::Value>) -> laravel::Result<Option<i64>> {
    let Some(val) = val else {
        return Ok(None);
    };
    match val {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::Number(num) => num
            .as_i64()
            .map(Some)
            .ok_or_else(|| laravel::abort_with(422, "Invalid identifier.")),
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed
                    .parse::<i64>()
                    .map(Some)
                    .map_err(|_| laravel::abort_with(422, "Invalid identifier."))
            }
        }
        _ => Err(laravel::abort_with(422, "Invalid identifier.")),
    }
}

fn parse_patch_i64(val: Sometimes<Option<serde_json::Value>>) -> laravel::Result<Option<Option<i64>>> {
    match val {
        Sometimes::Missing => Ok(None),
        Sometimes::Present(inner) => parse_opt_i64(inner).map(Some),
    }
}

#[derive(Deserialize)]
pub struct PlaylistMemberPath {
    id: String,
    member_id: String,
}

#[derive(Deserialize)]
pub struct PlaylistTrackPath {
    id: String,
    track_id: String,
}

#[derive(Deserialize)]
pub struct PlaylistSnapshotPath {
    id: String,
    snapshot_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateFolderPayload {
    parent_id: Option<i64>,
    #[validate(required, max_length(120))]
    name: String,
}

#[laravel::input]
pub struct SmartRulesPayload {
    favorite: Option<bool>,
    min_rating: Option<i16>,
    #[validate(max_length(128))]
    genre: Option<String>,
    #[validate(max_length(255))]
    artist: Option<String>,
    #[validate(max_length(256))]
    tag: Option<String>,
    #[validate(max_length(16))]
    source_kind: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePlaylistPayload {
    folder_id: Option<i64>,
    #[validate(required, max_length(120))]
    name: String,
    #[validate(max_length(500))]
    description: Option<String>,
    kind: Option<String>,
    smart_rules: Option<SmartRulesPayload>,
    cover_file_id: Option<i64>,
    visibility: Option<String>,
    collaborative: Option<bool>,
    allow_guest_playback: Option<bool>,
    allow_contributor_copy: Option<bool>,
    encrypted: Option<bool>,
    subscriber_only: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePlaylistPayload {
    folder_id: Sometimes<Option<serde_json::Value>>,
    #[validate(max_length(120))]
    name: Option<String>,
    description: Sometimes<Option<String>>,
    smart_rules: Option<SmartRulesPayload>,
    cover_file_id: Sometimes<Option<serde_json::Value>>,
    #[validate(max_length(16))]
    visibility: Option<String>,
    collaborative: Option<bool>,
    allow_guest_playback: Option<bool>,
    allow_contributor_copy: Option<bool>,
    encrypted: Option<bool>,
    subscriber_only: Option<bool>,
}

#[laravel::query]
pub struct PlaylistQueryParams {
    q: Option<String>,
    folder_id: Option<i64>,
    kind: Option<String>,
    tag: Option<String>,
}

#[laravel::query]
pub struct DiscoverQueryParams {
    q: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MutateTracksPayload {
    #[validate(required, max_length(16))]
    op: String,
    #[validate(required)]
    track_ids: Vec<i64>,
    copy_authorized: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateSnapshotPayload {
    #[validate(required, max_length(120))]
    label: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PlaylistTagsPayload {
    #[validate(required)]
    tag_ids: Vec<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpsertCollaboratorPayload {
    #[validate(required, max_length(255))]
    email: String,
    #[validate(required, max_length(16))]
    role: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct PlaylistPlaybackPayload {
    listened_seconds: Option<i32>,
    completed: Option<bool>,
    skipped: Option<bool>,
}

pub async fn list_folders(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_folders(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn create_folder(
    user: Authenticated<User>,
    Valid(input): Valid<CreateFolderPayload>,
) -> laravel::Result<Response> {
    let folder = actions::create_folder(&user, &input.name, input.parent_id).await?;
    json(folder, StatusCode::CREATED)
}

pub async fn delete_folder(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::delete_folder(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn index(user: Authenticated<User>, Query(q): Query<PlaylistQueryParams>) -> laravel::Result<Response> {
    let data = actions::list_playlists(
        &user,
        PlaylistListQuery {
            q: q.q,
            folder_id: q.folder_id,
            kind: q.kind,
            tag: q.tag,
        },
    )
    .await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(user: Authenticated<User>, Valid(input): Valid<CreatePlaylistPayload>) -> laravel::Result<Response> {
    let smart_rules = input.smart_rules.map(|r| SmartPlaylistRules {
        favorite: r.favorite,
        min_rating: r.min_rating,
        genre: r.genre,
        artist: r.artist,
        tag: r.tag,
        source_kind: r.source_kind,
    });
    let created = actions::create_playlist(
        &user,
        CreatePlaylistInput {
            folder_id: input.folder_id,
            name: input.name,
            description: input.description,
            kind: input.kind.unwrap_or_else(|| "manual".to_owned()),
            smart_rules,
            cover_file_id: input.cover_file_id,
            visibility: input.visibility.unwrap_or_else(|| "private".to_owned()),
            collaborative: input.collaborative.unwrap_or(false),
            allow_guest_playback: input.allow_guest_playback.unwrap_or(false),
            allow_contributor_copy: input.allow_contributor_copy.unwrap_or(false),
            encrypted: input.encrypted.unwrap_or(false),
            subscriber_only: input.subscriber_only.unwrap_or(false),
        },
    )
    .await?;
    json(created, StatusCode::CREATED)
}

pub async fn discover(Query(q): Query<DiscoverQueryParams>) -> laravel::Result<Response> {
    let data = actions::discover_public_playlists(q.q.as_deref()).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn show(auth: Auth<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let user = auth.user().await?;
    let detail = actions::show_playlist(user.as_ref(), parse_id(&id)?).await?;
    json(detail, StatusCode::OK)
}

pub async fn update(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpdatePlaylistPayload>,
) -> laravel::Result<Response> {
    let smart_rules = input.smart_rules.map(|r| SmartPlaylistRules {
        favorite: r.favorite,
        min_rating: r.min_rating,
        genre: r.genre,
        artist: r.artist,
        tag: r.tag,
        source_kind: r.source_kind,
    });
    let description = match input.description {
        Sometimes::Missing => None,
        Sometimes::Present(inner) => Some(inner),
    };
    let updated = actions::update_playlist(
        &user,
        parse_id(&id)?,
        UpdatePlaylistInput {
            folder_id: parse_patch_i64(input.folder_id)?,
            name: input.name,
            description,
            smart_rules,
            cover_file_id: parse_patch_i64(input.cover_file_id)?,
            visibility: input.visibility,
            collaborative: input.collaborative,
            allow_guest_playback: input.allow_guest_playback,
            allow_contributor_copy: input.allow_contributor_copy,
            encrypted: input.encrypted,
            subscriber_only: input.subscriber_only,
        },
    )
    .await?;
    json(updated, StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::delete_playlist(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn mutate_tracks(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<MutateTracksPayload>,
) -> laravel::Result<Response> {
    let tracks = actions::mutate_playlist_tracks(
        &user,
        parse_id(&id)?,
        MutatePlaylistTracksInput {
            op: input.op,
            track_ids: input.track_ids,
            copy_authorized: input.copy_authorized.unwrap_or(false),
        },
    )
    .await?;
    json(serde_json::json!({ "tracks": tracks }), StatusCode::OK)
}

pub async fn create_snapshot(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<CreateSnapshotPayload>,
) -> laravel::Result<Response> {
    let snapshot = actions::create_snapshot(&user, parse_id(&id)?, &input.label).await?;
    json(snapshot, StatusCode::CREATED)
}

pub async fn restore_snapshot(
    user: Authenticated<User>,
    Params(path): Params<PlaylistSnapshotPath>,
) -> laravel::Result<Response> {
    let res = actions::restore_snapshot(&user, parse_id(&path.id)?, parse_id(&path.snapshot_id)?).await?;
    json(res, StatusCode::OK)
}

pub async fn assign_tags(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<PlaylistTagsPayload>,
) -> laravel::Result<Response> {
    let summary = actions::assign_playlist_tags(&user, parse_id(&id)?, input.tag_ids).await?;
    json(summary, StatusCode::OK)
}

pub async fn unassign_tags(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<PlaylistTagsPayload>,
) -> laravel::Result<Response> {
    let summary = actions::unassign_playlist_tags(&user, parse_id(&id)?, input.tag_ids).await?;
    json(summary, StatusCode::OK)
}

pub async fn upsert_member(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpsertCollaboratorPayload>,
) -> laravel::Result<Response> {
    let member = actions::upsert_collaborator(&user, parse_id(&id)?, &input.email, &input.role).await?;
    json(member, StatusCode::OK)
}

pub async fn remove_member(
    user: Authenticated<User>,
    Params(path): Params<PlaylistMemberPath>,
) -> laravel::Result<Response> {
    actions::remove_collaborator(&user, parse_id(&path.id)?, parse_id(&path.member_id)?).await?;
    json(serde_json::json!({ "removed": true }), StatusCode::OK)
}

pub async fn toggle_follow(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let res = actions::toggle_follow(&user, parse_id(&id)?).await?;
    json(res, StatusCode::OK)
}

pub async fn toggle_like(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let res = actions::toggle_like(&user, parse_id(&id)?).await?;
    json(res, StatusCode::OK)
}

pub async fn copy_track(
    user: Authenticated<User>,
    Params(path): Params<PlaylistTrackPath>,
) -> laravel::Result<Response> {
    let copied = actions::copy_contributor_track(&user, parse_id(&path.id)?, parse_id(&path.track_id)?).await?;
    json(copied, StatusCode::CREATED)
}

pub async fn record_play(
    auth: Auth<User>,
    Params(path): Params<PlaylistTrackPath>,
    Valid(input): Valid<PlaylistPlaybackPayload>,
) -> laravel::Result<Response> {
    let user = auth.user().await?;
    let updated = actions::record_playlist_playback(
        user.as_ref(),
        parse_id(&path.id)?,
        parse_id(&path.track_id)?,
        RecordPlaybackInput {
            listened_seconds: input.listened_seconds.unwrap_or(0),
            completed: input.completed.unwrap_or(false),
            skipped: input.skipped.unwrap_or(false),
        },
    )
    .await?;
    json(updated, StatusCode::OK)
}

pub async fn public_page(
    auth: Auth<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<laravel::inertia::Page> {
    let actor = auth.user().await?;
    let playlist = actions::get_public_playlist_page(actor.as_ref(), parse_id(&id)?).await?;
    let origin = crate::domains::storage::actions::clients::resolve_public_origin(&request.origin())
        .unwrap_or_else(|_| request.origin());
    let catalog = crate::domains::storage::actions::clients::build_client_catalog(&origin);
    let android_apk_available = catalog
        .platforms
        .iter()
        .find(|p| p.platform == "android")
        .is_some_and(|p| p.available);
    Ok(laravel::inertia::render(
        "Public/Playlist",
        laravel::inertia::props! {
            "playlist" => playlist,
            "app_download_url" => "/app",
            "android_apk_available" => android_apk_available,
        },
    ))
}

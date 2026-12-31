use crate::domains::media::actions::{
    playback_sync as sync_actions, playlists as playlist_actions, recommendations as rec_actions,
};
use crate::domains::media::dto::playback_sync::UpsertPlaybackSyncStateInput;
use crate::domains::media::dto::playlists::{
    CreatePlaylistInput, MutatePlaylistTracksInput, PlaylistListQuery, SmartPlaylistRules, UpdatePlaylistInput,
};
use crate::domains::media::dto::recommendations::ClientTasteSignalInput;
use crate::http::middleware::require_api_scope;
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::{Sometimes, ValidRequest};
use serde::{Deserialize, Serialize};

fn json_api(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

#[laravel::query]
pub struct ApiPlaylistQuery {
    q: Option<String>,
    folder_id: Option<i64>,
    kind: Option<String>,
    tag: Option<String>,
}

#[laravel::query]
pub struct ApiDiscoverQuery {
    q: Option<String>,
}

#[laravel::input]
pub struct ApiSmartRulesPayload {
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
#[validate(anyone)]
pub struct ApiCreatePlaylistPayload {
    folder_id: Option<i64>,
    #[validate(required, max_length(120))]
    name: String,
    #[validate(max_length(500))]
    description: Option<String>,
    kind: Option<String>,
    smart_rules: Option<ApiSmartRulesPayload>,
    cover_file_id: Option<i64>,
    visibility: Option<String>,
    collaborative: Option<bool>,
    allow_guest_playback: Option<bool>,
    allow_contributor_copy: Option<bool>,
    encrypted: Option<bool>,
    subscriber_only: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiUpdatePlaylistPayload {
    folder_id: Sometimes<Option<serde_json::Value>>,
    #[validate(max_length(120))]
    name: Option<String>,
    description: Sometimes<Option<String>>,
    smart_rules: Option<ApiSmartRulesPayload>,
    cover_file_id: Sometimes<Option<serde_json::Value>>,
    #[validate(max_length(16))]
    visibility: Option<String>,
    collaborative: Option<bool>,
    allow_guest_playback: Option<bool>,
    allow_contributor_copy: Option<bool>,
    encrypted: Option<bool>,
    subscriber_only: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiMutateTracksPayload {
    #[validate(required, max_length(16))]
    op: String,
    #[validate(required)]
    track_ids: Vec<i64>,
    copy_authorized: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiUpsertCollaboratorPayload {
    #[validate(required, max_length(255))]
    email: String,
    #[validate(required, max_length(16))]
    role: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiPlaybackSyncPayload {
    #[validate(max_length(255))]
    track_identity: Option<String>,
    track_id: Option<i64>,
    playlist_id: Option<i64>,
    #[validate(required, min_value(0))]
    position_ms: i64,
    queue_identities: Option<Vec<String>>,
    #[validate(max_length(120))]
    device_label: Option<String>,
    expected_revision: Option<i64>,
}

#[laravel::query]
pub struct ApiRecommendationsQuery {
    limit: Option<i64>,
}

#[laravel::input]
pub struct ApiTasteSignalItemPayload {
    #[validate(required, max_length(64))]
    fingerprint_hex: String,
    #[validate(required, min_value(1), max_value(10000))]
    play_weight: i32,
    #[validate(required, min_value(0), max_value(10000))]
    completion_ratio_bp: i16,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiTasteSignalsPayload {
    #[validate(required)]
    signals: Vec<ApiTasteSignalItemPayload>,
}

pub async fn list_playlists(
    user: Authenticated<User>,
    Query(q): Query<ApiPlaylistQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let data = playlist_actions::list_playlists(
        &user,
        PlaylistListQuery {
            q: q.q,
            folder_id: q.folder_id,
            kind: q.kind,
            tag: q.tag,
        },
    )
    .await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn discover_playlists(
    _user: Authenticated<User>,
    Query(q): Query<ApiDiscoverQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let data = playlist_actions::discover_public_playlists(q.q.as_deref()).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn show_playlist(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let detail = playlist_actions::show_playlist(Some(&user), parse_id(&id)?).await?;
    json_api(detail, StatusCode::OK)
}

pub async fn create_playlist(
    user: Authenticated<User>,
    form: ValidRequest<ApiCreatePlaylistPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "media:write")?;
    let smart_rules = input.smart_rules.map(|r| SmartPlaylistRules {
        favorite: r.favorite,
        min_rating: r.min_rating,
        genre: r.genre,
        artist: r.artist,
        tag: r.tag,
        source_kind: r.source_kind,
    });
    let created = playlist_actions::create_playlist(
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
    json_api(created, StatusCode::CREATED)
}

pub async fn update_playlist(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiUpdatePlaylistPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "media:write")?;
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
    let updated = playlist_actions::update_playlist(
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
    json_api(updated, StatusCode::OK)
}

pub async fn delete_playlist(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:write")?;
    playlist_actions::delete_playlist(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn mutate_playlist_tracks(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiMutateTracksPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "media:write")?;
    let tracks = playlist_actions::mutate_playlist_tracks(
        &user,
        parse_id(&id)?,
        MutatePlaylistTracksInput {
            op: input.op,
            track_ids: input.track_ids,
            copy_authorized: input.copy_authorized.unwrap_or(false),
        },
    )
    .await?;
    json_api(serde_json::json!({ "tracks": tracks }), StatusCode::OK)
}

pub async fn toggle_follow(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:write")?;
    let res = playlist_actions::toggle_follow(&user, parse_id(&id)?).await?;
    json_api(res, StatusCode::OK)
}

pub async fn toggle_like(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:write")?;
    let res = playlist_actions::toggle_like(&user, parse_id(&id)?).await?;
    json_api(res, StatusCode::OK)
}

pub async fn upsert_collaborator(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiUpsertCollaboratorPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "media:write")?;
    let member = playlist_actions::upsert_collaborator(&user, parse_id(&id)?, &input.email, &input.role).await?;
    json_api(member, StatusCode::OK)
}

pub async fn remove_collaborator(
    user: Authenticated<User>,
    Params(path): Params<PlaylistMemberPath>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:write")?;
    playlist_actions::remove_collaborator(&user, parse_id(&path.id)?, parse_id(&path.member_id)?).await?;
    json_api(serde_json::json!({ "removed": true }), StatusCode::OK)
}

pub async fn get_playback_sync(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sync:read")?;
    let state = sync_actions::get_playback_sync_state(&user).await?;
    json_api(serde_json::json!({ "state": state }), StatusCode::OK)
}

pub async fn upsert_playback_sync(
    user: Authenticated<User>,
    form: ValidRequest<ApiPlaybackSyncPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "sync:write")?;
    let state = sync_actions::upsert_playback_sync_state(
        &user,
        UpsertPlaybackSyncStateInput {
            track_identity: input.track_identity,
            track_id: input.track_id,
            playlist_id: input.playlist_id,
            position_ms: input.position_ms,
            queue_identities: input.queue_identities.unwrap_or_default(),
            device_label: input.device_label,
            expected_revision: input.expected_revision,
        },
    )
    .await?;
    json_api(serde_json::json!({ "state": state }), StatusCode::OK)
}

pub async fn get_recommendations(
    user: Authenticated<User>,
    Query(q): Query<ApiRecommendationsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let res = rec_actions::get_three_layer_recommendations(&user, q.limit).await?;
    json_api(res, StatusCode::OK)
}

pub async fn submit_taste_signals(
    user: Authenticated<User>,
    form: ValidRequest<ApiTasteSignalsPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "media:write")?;
    let mapped = input
        .signals
        .into_iter()
        .map(|s| ClientTasteSignalInput {
            fingerprint_hex: s.fingerprint_hex,
            play_weight: s.play_weight,
            completion_ratio_bp: s.completion_ratio_bp,
        })
        .collect();
    let status = rec_actions::submit_mobile_taste_signals(&user, mapped).await?;
    json_api(status, StatusCode::OK)
}

pub async fn withdraw_taste_signals(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "media:write")?;
    let status = rec_actions::withdraw_mobile_taste_signals(&user).await?;
    json_api(status, StatusCode::OK)
}

#[laravel::query]
pub struct WrappedApiQuery {
    pub period: Option<String>,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub locale: Option<String>,
}

pub async fn get_wrapped(
    user: Authenticated<User>,
    Query(q): Query<WrappedApiQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let period = match q.period.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => roxifile_core::music::WrappedPeriodKind::Monthly,
        Some(v) => roxifile_core::music::WrappedPeriodKind::parse(v)
            .ok_or_else(|| laravel::abort_with(422, "Period must be 'monthly' or 'yearly'."))?,
    };
    let data = crate::domains::media::actions::library::listening_wrapped(
        &user,
        period,
        q.year,
        q.month,
        q.locale.as_deref().unwrap_or("en"),
    )
    .await?;
    json_api(data, StatusCode::OK)
}

#[laravel::query]
pub struct ApiCuratorQuery {
    q: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiUpsertCuratorProfilePayload {
    #[validate(required, max_length(48))]
    handle: String,
    #[validate(required, max_length(120))]
    display_name: String,
    #[validate(max_length(500))]
    bio: Option<String>,
    accepts_fan_support: Option<bool>,
    default_market: Option<String>,
    support_currency: Option<String>,
    suggested_tip_minor: Option<i64>,
    subscriber_monthly_minor: Option<i64>,
    original_content_attested: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiCreateCuratorSupportPayload {
    #[validate(required, max_length(32))]
    support_kind: String,
    #[validate(required, max_length(24))]
    market: String,
    distribution_channel: Option<String>,
    #[validate(required, max_length(32))]
    payment_rail: String,
    amount_minor: Option<i64>,
    #[validate(max_length(280))]
    message: Option<String>,
    #[validate(required, max_length(128))]
    idempotency_key: String,
}

pub async fn list_curators(
    _user: Authenticated<User>,
    Query(q): Query<ApiCuratorQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let data = crate::domains::media::actions::curators::list_verified_curators(q.q.as_deref()).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn get_my_curator_profile(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "media:read")?;
    let studio = crate::domains::media::actions::curators::get_my_curator_profile(&user).await?;
    json_api(studio, StatusCode::OK)
}

pub async fn upsert_my_curator_profile(
    user: Authenticated<User>,
    form: ValidRequest<ApiUpsertCuratorProfilePayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "media:write")?;
    let market = match input.default_market.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => roxifile_core::billing::BillingMarket::International,
        Some(v) => roxifile_core::billing::BillingMarket::parse(v)
            .ok_or_else(|| laravel::abort_with(422, "Invalid billing market."))?,
    };
    let currency = match input
        .support_currency
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => roxifile_core::billing::CurrencyCode::Usd,
        Some(v) => roxifile_core::billing::CurrencyCode::parse(v)
            .ok_or_else(|| laravel::abort_with(422, "Invalid currency code."))?,
    };
    let profile = crate::domains::media::actions::curators::upsert_curator_profile(
        &user,
        crate::domains::media::dto::curators::UpsertCuratorProfileInput {
            handle: input.handle,
            display_name: input.display_name,
            bio: input.bio,
            accepts_fan_support: input.accepts_fan_support.unwrap_or(false),
            default_market: market,
            support_currency: currency,
            suggested_tip_minor: input.suggested_tip_minor.unwrap_or(0),
            subscriber_monthly_minor: input.subscriber_monthly_minor,
            original_content_attested: input.original_content_attested.unwrap_or(false),
        },
    )
    .await?;
    json_api(profile, StatusCode::OK)
}

pub async fn create_curator_support(
    user: Authenticated<User>,
    Params(handle): Params<String>,
    billing_cfg: laravel::config::Section<crate::config::BillingConfig>,
    form: ValidRequest<ApiCreateCuratorSupportPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "billing:write")?;
    let market = roxifile_core::billing::BillingMarket::parse(&input.market)
        .ok_or_else(|| laravel::abort_with(422, "Invalid billing market."))?;
    let channel = match input
        .distribution_channel
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => roxifile_core::billing::DistributionChannel::AndroidDirectApk,
        Some(v) => roxifile_core::billing::DistributionChannel::parse(v)
            .ok_or_else(|| laravel::abort_with(422, "Invalid distribution channel."))?,
    };
    let rail = roxifile_core::billing::PaymentRail::parse(&input.payment_rail)
        .ok_or_else(|| laravel::abort_with(422, "Unsupported payment rail."))?;
    let app_url = laravel::config().app.url.clone();
    let order = crate::domains::media::actions::curators::create_curator_support_order(
        &user,
        &handle,
        crate::domains::media::dto::curators::CreateCuratorSupportInput {
            support_kind: input.support_kind,
            market,
            distribution_channel: channel,
            payment_rail: rail,
            amount_minor: input.amount_minor,
            message: input.message,
            idempotency_key: input.idempotency_key,
        },
        &billing_cfg,
        &app_url,
    )
    .await?;
    let status = if order.idempotent_replay {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    json_api(order, status)
}

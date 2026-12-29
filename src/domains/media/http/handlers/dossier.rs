use crate::domains::media::actions::dossier as actions;
use crate::domains::media::dto::dossier::{
    ShowcaseListQuery, ShowcaseReactionInput, TrackCreditItem, UpsertTrackDossierInput,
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

#[laravel::query]
pub struct ShowcaseQueryParams {
    q: Option<String>,
    genre: Option<String>,
    mood: Option<String>,
    sort: Option<String>,
    page: Option<i64>,
    per_page: Option<i64>,
}

#[laravel::input]
pub struct CreditItemPayload {
    #[serde(default)]
    role: String,
    #[serde(default)]
    name: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpsertTrackDossierPayload {
    #[serde(default)]
    is_public_showcase: bool,
    #[serde(default)]
    headline: String,
    #[serde(default)]
    story: String,
    #[serde(default)]
    artist_bio: String,
    #[serde(default)]
    fun_facts: Vec<String>,
    #[serde(default)]
    credits: Vec<CreditItemPayload>,
    release_year: Option<i16>,
    #[serde(default)]
    mood: String,
    #[serde(default)]
    instruments: String,
    #[serde(default)]
    lyrics: String,
    #[serde(default = "default_plain")]
    lyrics_format: String,
}

fn default_plain() -> String {
    "plain".to_owned()
}

#[laravel::input]
#[validate(authenticated)]
pub struct DraftDossierPayload {
    #[serde(default = "default_en")]
    locale: String,
}

fn default_en() -> String {
    "en".to_owned()
}

#[laravel::input]
#[validate(authenticated)]
pub struct ShowcaseReactionPayload {
    liked: Option<bool>,
    rating: Option<i16>,
    clear_rating: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateCommentPayload {
    #[validate(required)]
    body: String,
    timestamp_seconds: Option<i32>,
}

pub async fn showcase_index(
    user: Authenticated<User>,
    Query(q): Query<ShowcaseQueryParams>,
) -> laravel::Result<Response> {
    let res = actions::list_showcase(
        &user,
        ShowcaseListQuery {
            q: q.q,
            genre: q.genre,
            mood: q.mood,
            sort: q.sort,
            page: q.page,
            per_page: q.per_page,
        },
    )
    .await?;
    json(res, StatusCode::OK)
}

pub async fn show(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let detail = actions::get_track_dossier(&user, parse_id(&id)?).await?;
    json(detail, StatusCode::OK)
}

pub async fn upsert(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpsertTrackDossierPayload>,
) -> laravel::Result<Response> {
    let detail = actions::upsert_track_dossier(
        &user,
        parse_id(&id)?,
        UpsertTrackDossierInput {
            is_public_showcase: input.is_public_showcase,
            headline: input.headline,
            story: input.story,
            artist_bio: input.artist_bio,
            fun_facts: input.fun_facts,
            credits: input
                .credits
                .into_iter()
                .map(|c| TrackCreditItem {
                    role: c.role,
                    name: c.name,
                })
                .collect(),
            release_year: input.release_year,
            mood: input.mood,
            instruments: input.instruments,
            lyrics: input.lyrics,
            lyrics_format: input.lyrics_format,
        },
    )
    .await?;
    json(detail, StatusCode::OK)
}

pub async fn draft(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<DraftDossierPayload>,
) -> laravel::Result<Response> {
    let res = actions::draft_track_dossier(&user, parse_id(&id)?, &input.locale).await?;
    json(res, StatusCode::OK)
}

pub async fn react(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<ShowcaseReactionPayload>,
) -> laravel::Result<Response> {
    let rating = if input.clear_rating == Some(true) {
        Some(None)
    } else {
        input.rating.map(Some)
    };
    let summary = actions::upsert_showcase_reaction(
        &user,
        parse_id(&id)?,
        ShowcaseReactionInput {
            liked: input.liked,
            rating,
        },
    )
    .await?;
    json(summary, StatusCode::OK)
}

pub async fn store_comment(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<CreateCommentPayload>,
) -> laravel::Result<Response> {
    let comment = actions::create_track_comment(&user, parse_id(&id)?, &input.body, input.timestamp_seconds).await?;
    json(comment, StatusCode::CREATED)
}

pub async fn destroy_comment(
    user: Authenticated<User>,
    Params((id, comment_id)): Params<(String, String)>,
) -> laravel::Result<Response> {
    actions::delete_track_comment(&user, parse_id(&id)?, parse_id(&comment_id)?).await?;
    json(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

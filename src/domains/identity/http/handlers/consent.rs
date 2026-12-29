use super::super::super::actions::consent as actions;
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

fn parse_dir_id_list(raw: Option<&str>) -> laravel::Result<Vec<i64>> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(parse_id)
        .collect()
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateConsentPayload {
    granted: bool,
    policy_version: Option<i32>,
    scope_json: Option<serde_json::Value>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ContributionPayload {
    file_id: i64,
    #[serde(default = "default_true")]
    share_metadata_only: bool,
}

fn default_true() -> bool {
    true
}

#[laravel::query]
pub struct AiMcpPreviewQuery {
    access_mode: Option<String>,
    directory_ids: Option<String>,
    allow_model_training: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateAiMcpTokenPayload {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, max_length(24))]
    access_mode: String,
    #[serde(default)]
    scoped_directory_ids: Vec<i64>,
    #[serde(default)]
    allow_model_training: bool,
    #[serde(default = "default_expiry_days")]
    expires_in_days: i64,
    max_uses: Option<i32>,
}

fn default_expiry_days() -> i64 {
    14
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let summary = actions::get_consent_center(&user).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn update_purpose(
    user: Authenticated<User>,
    Params(purpose): Params<String>,
    Valid(input): Valid<UpdateConsentPayload>,
) -> laravel::Result<Response> {
    let status =
        actions::update_consent(&user, &purpose, input.granted, input.policy_version, input.scope_json).await?;
    json_response(status, StatusCode::OK)
}

pub async fn revoke_all(user: Authenticated<User>) -> laravel::Result<Response> {
    let summary = actions::revoke_all_consents(&user).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn sync_music_taste(user: Authenticated<User>) -> laravel::Result<Response> {
    let status = actions::sync_music_taste_signals(&user).await?;
    json_response(status, StatusCode::OK)
}

pub async fn withdraw_music_taste(user: Authenticated<User>) -> laravel::Result<Response> {
    let status = actions::withdraw_music_taste_signals(&user).await?;
    json_response(status, StatusCode::OK)
}

pub async fn store_contribution(
    user: Authenticated<User>,
    Valid(input): Valid<ContributionPayload>,
) -> laravel::Result<Response> {
    let summary = actions::contribute_selected_file(&user, input.file_id, input.share_metadata_only).await?;
    json_response(summary, StatusCode::CREATED)
}

pub async fn destroy_contribution(
    user: Authenticated<User>,
    Params(file_id): Params<String>,
) -> laravel::Result<Response> {
    let summary = actions::remove_file_contribution(&user, parse_id(&file_id)?).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn preview_ai_mcp(
    user: Authenticated<User>,
    Query(query): Query<AiMcpPreviewQuery>,
) -> laravel::Result<Response> {
    let access_mode = query.access_mode.as_deref().unwrap_or("mcp_read");
    let dir_ids = parse_dir_id_list(query.directory_ids.as_deref())?;
    let preview = actions::preview_ai_mcp_access(
        &user,
        access_mode,
        &dir_ids,
        query.allow_model_training.unwrap_or(false),
    )
    .await?;
    json_response(preview, StatusCode::OK)
}

pub async fn store_ai_mcp_token(
    user: Authenticated<User>,
    Valid(input): Valid<CreateAiMcpTokenPayload>,
) -> laravel::Result<Response> {
    let created = actions::create_ai_mcp_token(
        &user,
        &input.name,
        &input.access_mode,
        &input.scoped_directory_ids,
        input.allow_model_training,
        input.expires_in_days,
        input.max_uses,
    )
    .await?;
    json_response(created, StatusCode::CREATED)
}

pub async fn destroy_ai_mcp_token(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::revoke_ai_mcp_token(&user, parse_id(&id)?).await?;
    json_response(serde_json::json!({ "revoked": true }), StatusCode::OK)
}

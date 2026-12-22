use crate::domains::telegram::{
    actions::{connection_details, consolidation},
    dto::connection_details::TransferDependenciesDto,
};
use crate::models::User;
use laravel::prelude::*;

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

fn json_response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::query]
pub struct ConsolidationPreviewQuery {
    pub target_session_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TransferDependenciesInput {
    #[validate(required, max_length(24))]
    target_session_id: String,
    #[validate(required, max_length(24))]
    expected_account_id: String,
    #[serde(default)]
    confirm: bool,
}

pub async fn show(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let details = connection_details::get_connection_details(&actor, parse_id(&id)?).await?;
    json_response(details, StatusCode::OK)
}

pub async fn consolidation_preview(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Query(query): Query<ConsolidationPreviewQuery>,
) -> laravel::Result<Response> {
    let target_raw = query
        .target_session_id
        .as_deref()
        .ok_or_else(|| laravel::abort_with(422, "target_session_id query parameter is required."))?;
    let preview = consolidation::preview_consolidation(&actor, parse_id(&id)?, parse_id(target_raw)?).await?;
    json_response(preview, StatusCode::OK)
}

pub async fn transfer_dependencies(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<TransferDependenciesInput>,
) -> laravel::Result<Response> {
    let result = consolidation::transfer_dependencies(
        &actor,
        parse_id(&id)?,
        TransferDependenciesDto {
            target_session_id: parse_id(&form.target_session_id)?,
            expected_account_id: parse_id(&form.expected_account_id)?,
            confirm: form.confirm,
        },
    )
    .await?;
    json_response(result, StatusCode::OK)
}

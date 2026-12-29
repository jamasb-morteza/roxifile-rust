use super::super::super::actions::consent as actions;
use crate::http::middleware::require_ai_mcp_token;
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

fn json_api(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::query]
pub struct McpFilesQuery {
    directory_id: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct McpCreateDirectoryPayload {
    parent_id: Option<i64>,
    #[validate(required, max_length(255))]
    name: String,
}

pub async fn files(
    user: Authenticated<User>,
    Query(query): Query<McpFilesQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let token = require_ai_mcp_token(&request)?;
    let result = actions::mcp_list_files(&user, &token, query.directory_id).await?;
    json_api(result, StatusCode::OK)
}

pub async fn create_directory(
    user: Authenticated<User>,
    form: ValidRequest<McpCreateDirectoryPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let token = require_ai_mcp_token(&request)?;
    let id = actions::mcp_create_directory(&user, &token, input.parent_id, &input.name).await?;
    json_api(
        serde_json::json!({ "id": id.to_string(), "name": input.name }),
        StatusCode::CREATED,
    )
}

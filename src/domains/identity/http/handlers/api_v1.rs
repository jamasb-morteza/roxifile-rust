use crate::domains::catalog::{self, dto::Listing};
use crate::domains::discovery::{self, Definition};
use crate::domains::identity::actions::{
    account as account_actions, api_tokens::authenticate_bearer_token, webhooks as webhook_actions,
};
use crate::domains::sharing::actions::{links as sharing_links, workspaces as sharing_workspaces};
use crate::domains::transfers::actions::status as transfer_status;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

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

#[laravel::query]
pub struct FilesQuery {
    before: Option<i64>,
    directory: Option<i64>,
    trash: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct CreateDirectoryPayload {
    parent_id: Option<i64>,
    #[validate(required, max_length(255))]
    name: String,
}

#[laravel::query]
pub struct SearchQuery {
    spec: Option<String>,
    cursor: Option<String>,
}

#[laravel::query]
pub struct SyncQuery {
    since: Option<i64>,
    directory_id: Option<i64>,
    limit: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct CreateWebhookPayload {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, max_length(512))]
    target_url: String,
    #[validate(required)]
    events: Vec<String>,
    max_retries: Option<i16>,
}

#[laravel::input]
#[validate(anyone)]
pub struct TestWebhookPayload {
    #[validate(required, max_length(64))]
    event_type: String,
    payload: Option<serde_json::Value>,
}

pub async fn openapi() -> laravel::Result<Response> {
    let spec = serde_json::json!({
        "openapi": "3.1.0",
        "info": {
            "title": "RoxiFile REST API",
            "version": "1.0.0"
        },
        "servers": [{ "url": "/api/v1" }],
        "components": {
            "securitySchemes": {
                "bearerAuth": { "type": "http", "scheme": "bearer" }
            }
        },
        "paths": {
            "/files": { "get": { "summary": "List verified files (scope: files:read)" } },
            "/directories": {
                "get": { "summary": "List folders (scope: files:read)" },
                "post": { "summary": "Create folder (scope: files:write)" }
            },
            "/connections": { "get": { "summary": "List redacted storage connections (scope: files:read)" } },
            "/transfers": { "get": { "summary": "Get transfer status snapshot (scope: transfers:read)" } },
            "/search": { "get": { "summary": "Search verified catalog entries (scope: search:read)" } },
            "/sharing/links": { "get": { "summary": "List outgoing shares (scope: sharing:read)" } },
            "/workspaces": { "get": { "summary": "List workspaces (scope: workspaces:read)" } },
            "/sync/changes": { "get": { "summary": "Desktop sync delta cursor (scope: sync:read)" } },
            "/webhooks": {
                "get": { "summary": "List webhook subscriptions (scope: webhooks:write)" },
                "post": { "summary": "Create HTTPS webhook subscription (scope: webhooks:write)" }
            },
            "/webhooks/{id}/test": { "post": { "summary": "Enqueue signed test delivery (scope: webhooks:write)" } },
            "/webhooks/{id}/deliveries": { "get": { "summary": "List webhook delivery history (scope: webhooks:write)" } },
            "/webhooks/{id}": { "delete": { "summary": "Delete webhook subscription (scope: webhooks:write)" } },
            "/tts": { "post": { "summary": "Synthesize audio/wav speech (scope: tts:synthesize)" } }
        }
    });
    json_api(spec, StatusCode::OK)
}

pub async fn files(Query(q): Query<FilesQuery>, request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "files:read").await?;
    let page =
        catalog::actions::list_files(&user, Listing::for_api(q.before, q.directory, q.trash.unwrap_or(false))).await?;
    json_api(page, StatusCode::OK)
}

pub async fn directories(Query(q): Query<FilesQuery>, request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "files:read").await?;
    let page =
        catalog::actions::list_directories(&user, Listing::for_api(q.before, q.directory, q.trash.unwrap_or(false)))
            .await?;
    json_api(page, StatusCode::OK)
}

pub async fn create_directory(form: ValidRequest<CreateDirectoryPayload>) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let user = authenticate_bearer_token(request.header("authorization"), "files:write").await?;
    if let Some(pid) = input.parent_id
        && pid <= 0
    {
        return Err(laravel::abort_with(422, "Invalid parent folder identifier."));
    }
    let id = catalog::create_directory(&user, input.parent_id, &input.name).await?;
    json_api(
        serde_json::json!({ "id": id.to_string(), "name": input.name }),
        StatusCode::CREATED,
    )
}

pub async fn connections(request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "files:read").await?;
    let data = account_actions::list_connections_for_user(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn transfers(request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "transfers:read").await?;
    let status = transfer_status::get_transfer_status(&user).await?;
    json_api(status, StatusCode::OK)
}

pub async fn search(Query(q): Query<SearchQuery>, request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "search:read").await?;
    let definition = Definition::parse(q.spec.as_deref().unwrap_or("{}"))?;
    let page = discovery::search(&user, definition, q.cursor.as_deref()).await?;
    json_api(page, StatusCode::OK)
}

pub async fn sharing_links(request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "sharing:read").await?;
    let data = sharing_links::list_outgoing_shares(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn workspaces(request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "workspaces:read").await?;
    let data = sharing_workspaces::list_workspaces(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn sync_changes(Query(q): Query<SyncQuery>, request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "sync:read").await?;
    let page =
        catalog::actions::sync::delta_changes(&user, q.since.unwrap_or(0), q.directory_id, q.limit.unwrap_or(50))
            .await?;
    json_api(page, StatusCode::OK)
}

pub async fn list_webhooks(request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "webhooks:write").await?;
    let data = webhook_actions::list_webhooks(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn create_webhook(form: ValidRequest<CreateWebhookPayload>) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let user = authenticate_bearer_token(request.header("authorization"), "webhooks:write").await?;
    let created = webhook_actions::create_webhook(
        &user,
        &input.name,
        &input.target_url,
        input.events,
        input.max_retries.unwrap_or(3),
    )
    .await?;
    json_api(created, StatusCode::CREATED)
}

pub async fn test_webhook(
    Params(id): Params<String>,
    form: ValidRequest<TestWebhookPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let user = authenticate_bearer_token(request.header("authorization"), "webhooks:write").await?;
    let delivery = webhook_actions::enqueue_delivery(
        &user,
        parse_id(&id)?,
        &input.event_type,
        input.payload.unwrap_or_else(|| serde_json::json!({ "ping": true })),
    )
    .await?;
    json_api(delivery, StatusCode::ACCEPTED)
}

pub async fn list_deliveries(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "webhooks:write").await?;
    let data = webhook_actions::list_deliveries(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn delete_webhook(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let user = authenticate_bearer_token(request.header("authorization"), "webhooks:write").await?;
    webhook_actions::delete_webhook(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

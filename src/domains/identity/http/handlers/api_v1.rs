use crate::domains::catalog::{self, dto::Listing};
use crate::domains::discovery::{self, Definition};
use crate::domains::identity::actions::{account as account_actions, webhooks as webhook_actions};
use crate::domains::sharing::actions::{links as sharing_links, workspaces as sharing_workspaces};
use crate::domains::transfers::actions::status as transfer_status;
use crate::http::middleware::require_api_scope;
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
    let mut paths = serde_json::Map::new();
    let entries = [
        (
            "/files",
            serde_json::json!({ "get": { "summary": "List verified files (scope: files:read)" } }),
        ),
        (
            "/directories",
            serde_json::json!({
                "get": { "summary": "List folders (scope: files:read)" },
                "post": { "summary": "Create folder (scope: files:write)" }
            }),
        ),
        (
            "/connections",
            serde_json::json!({ "get": { "summary": "List redacted storage connections (scope: files:read)" } }),
        ),
        (
            "/transfers",
            serde_json::json!({ "get": { "summary": "Get transfer status snapshot (scope: transfers:read)" } }),
        ),
        (
            "/search",
            serde_json::json!({ "get": { "summary": "Search verified catalog entries (scope: search:read)" } }),
        ),
        (
            "/sharing/links",
            serde_json::json!({
                "get": { "summary": "List outgoing shares (scope: sharing:read)" },
                "post": { "summary": "Create share link (scope: sharing:write)" }
            }),
        ),
        (
            "/sharing/links/{id}",
            serde_json::json!({ "delete": { "summary": "Revoke share link (scope: sharing:write)" } }),
        ),
        (
            "/sharing/links/{id}/save",
            serde_json::json!({ "post": { "summary": "Save shared file to library (scope: sharing:write)" } }),
        ),
        (
            "/sharing/incoming",
            serde_json::json!({ "get": { "summary": "List incoming shares (scope: sharing:read)" } }),
        ),
        (
            "/sharing/requests",
            serde_json::json!({
                "get": { "summary": "List file requests (scope: sharing:read)" },
                "post": { "summary": "Create file request (scope: sharing:write)" }
            }),
        ),
        (
            "/sharing/requests/{id}",
            serde_json::json!({ "delete": { "summary": "Revoke file request (scope: sharing:write)" } }),
        ),
        (
            "/sharing/requests/{id}/submissions",
            serde_json::json!({ "get": { "summary": "List file request submissions (scope: sharing:read)" } }),
        ),
        (
            "/sharing/encrypted-grants",
            serde_json::json!({
                "get": { "summary": "List encrypted grants (scope: sharing:read)" },
                "post": { "summary": "Create encrypted grant (scope: sharing:write)" }
            }),
        ),
        (
            "/sharing/encrypted-grants/{id}/consume",
            serde_json::json!({ "post": { "summary": "Consume encrypted grant with replay nonce rotation (scope: sharing:write)" } }),
        ),
        (
            "/sharing/encrypted-grants/{id}",
            serde_json::json!({ "delete": { "summary": "Revoke encrypted grant (scope: sharing:write)" } }),
        ),
        (
            "/sharing/devices",
            serde_json::json!({ "get": { "summary": "List protection devices (scope: sharing:read)" } }),
        ),
        (
            "/sharing/trusted-recipients",
            serde_json::json!({ "get": { "summary": "List trusted recipient devices (scope: sharing:read)" } }),
        ),
        (
            "/workspaces",
            serde_json::json!({
                "get": { "summary": "List workspaces (scope: workspaces:read)" },
                "post": { "summary": "Create workspace (scope: workspaces:write)" }
            }),
        ),
        (
            "/workspaces/{id}",
            serde_json::json!({ "get": { "summary": "Show workspace detail (scope: workspaces:read)" } }),
        ),
        (
            "/workspaces/{id}/invitations",
            serde_json::json!({ "post": { "summary": "Invite workspace member (scope: workspaces:write)" } }),
        ),
        (
            "/workspaces/invitations/{token}/accept",
            serde_json::json!({ "post": { "summary": "Accept workspace invitation (scope: workspaces:write)" } }),
        ),
        (
            "/workspaces/{id}/members/{member_id}",
            serde_json::json!({
                "patch": { "summary": "Update workspace member role (scope: workspaces:write)" },
                "delete": { "summary": "Remove workspace member (scope: workspaces:write)" }
            }),
        ),
        (
            "/workspaces/{id}/files",
            serde_json::json!({ "post": { "summary": "Attach file to workspace (scope: workspaces:write)" } }),
        ),
        (
            "/workspaces/{id}/comments",
            serde_json::json!({ "post": { "summary": "Post workspace comment (scope: workspaces:write)" } }),
        ),
        (
            "/workspaces/{id}/read",
            serde_json::json!({ "post": { "summary": "Mark workspace activity read (scope: workspaces:write)" } }),
        ),
        (
            "/media/playlists",
            serde_json::json!({
                "get": { "summary": "List owned/collaborative playlists (scope: media:read)" },
                "post": { "summary": "Create playlist (scope: media:write)" }
            }),
        ),
        (
            "/media/playlists/discover",
            serde_json::json!({ "get": { "summary": "Discover public playlists (scope: media:read)" } }),
        ),
        (
            "/media/playlists/{id}",
            serde_json::json!({
                "get": { "summary": "Show playlist detail (scope: media:read)" },
                "patch": { "summary": "Update playlist (scope: media:write)" },
                "delete": { "summary": "Delete playlist (scope: media:write)" }
            }),
        ),
        (
            "/media/playlists/{id}/tracks",
            serde_json::json!({ "post": { "summary": "Mutate playlist tracks (scope: media:write)" } }),
        ),
        (
            "/media/playlists/{id}/follow",
            serde_json::json!({ "post": { "summary": "Toggle playlist follow (scope: media:write)" } }),
        ),
        (
            "/media/playlists/{id}/like",
            serde_json::json!({ "post": { "summary": "Toggle playlist like (scope: media:write)" } }),
        ),
        (
            "/media/playlists/{id}/members",
            serde_json::json!({ "post": { "summary": "Add/update playlist collaborator (scope: media:write)" } }),
        ),
        (
            "/media/playlists/{id}/members/{member_id}",
            serde_json::json!({ "delete": { "summary": "Remove playlist collaborator (scope: media:write)" } }),
        ),
        (
            "/media/recommendations",
            serde_json::json!({ "get": { "summary": "Get public playlists and opt-in music recommendations (scope: media:read)" } }),
        ),
        (
            "/media/recommendations/taste-signals",
            serde_json::json!({
                "post": { "summary": "Replace opt-in mobile music taste fingerprints (scope: media:write)" },
                "delete": { "summary": "Withdraw music taste consent and clear signals (scope: media:write)" }
            }),
        ),
        (
            "/media/wrapped",
            serde_json::json!({ "get": { "summary": "Get monthly or yearly Listening Wrapped stats and SVG card (scope: media:read)" } }),
        ),
        (
            "/media/curators",
            serde_json::json!({ "get": { "summary": "List verified music curator profiles (scope: media:read)" } }),
        ),
        (
            "/media/curator/profile",
            serde_json::json!({
                "get": { "summary": "Get authenticated user's curator studio profile and ROXI-16H analytics (scope: media:read)" },
                "put": { "summary": "Create or update attested curator profile (scope: media:write)" }
            }),
        ),
        (
            "/media/curators/{handle}/support",
            serde_json::json!({ "post": { "summary": "Create fan tip or monthly subscription checkout order (scope: billing:write)" } }),
        ),
        (
            "/sharing/creator-offers",
            serde_json::json!({
                "get": { "summary": "List authenticated user's paywalled share links and creator packs (scope: sharing:read)" },
                "post": { "summary": "Create attested paywalled share link or creator pack offer (scope: sharing:write)" }
            }),
        ),
        (
            "/sharing/creator-offers/{id}",
            serde_json::json!({ "delete": { "summary": "Deactivate creator offer (scope: sharing:write)" } }),
        ),
        (
            "/sharing/creator-offers/{id}/checkout",
            serde_json::json!({ "post": { "summary": "Create creator offer purchase checkout order (scope: billing:write)" } }),
        ),
        (
            "/sync/changes",
            serde_json::json!({ "get": { "summary": "Desktop sync delta cursor (scope: sync:read)" } }),
        ),
        (
            "/billing/entitlements",
            serde_json::json!({ "get": { "summary": "Get effective plan tier, entitlements, S3 Edge storage, and AI credits (scope: billing:read)" } }),
        ),
        (
            "/billing/catalog",
            serde_json::json!({ "get": { "summary": "List dual-market billing offers and allowed payment rails (scope: billing:read)" } }),
        ),
        (
            "/billing/checkout",
            serde_json::json!({ "post": { "summary": "Create idempotent checkout order with store-channel compliance (scope: billing:write)" } }),
        ),
        (
            "/billing/iap/verify",
            serde_json::json!({ "post": { "summary": "Verify signed store IAP receipt with replay protection (scope: billing:write)" } }),
        ),
        (
            "/billing/subscription/cancel",
            serde_json::json!({ "post": { "summary": "Schedule active subscription cancellation at period end (scope: billing:write)" } }),
        ),
        (
            "/sync/playback",
            serde_json::json!({
                "get": { "summary": "Get cross-device playback resume state (scope: sync:read)" },
                "put": { "summary": "Update cross-device playback resume state with revision fencing (scope: sync:write)" }
            }),
        ),
        (
            "/webhooks",
            serde_json::json!({
                "get": { "summary": "List webhook subscriptions (scope: webhooks:write)" },
                "post": { "summary": "Create HTTPS webhook subscription (scope: webhooks:write)" }
            }),
        ),
        (
            "/webhooks/{id}/test",
            serde_json::json!({ "post": { "summary": "Enqueue signed test delivery (scope: webhooks:write)" } }),
        ),
        (
            "/webhooks/{id}/deliveries",
            serde_json::json!({ "get": { "summary": "List webhook delivery history (scope: webhooks:write)" } }),
        ),
        (
            "/webhooks/{id}",
            serde_json::json!({ "delete": { "summary": "Delete webhook subscription (scope: webhooks:write)" } }),
        ),
        (
            "/tts",
            serde_json::json!({ "post": { "summary": "Synthesize audio/wav speech (scope: tts:synthesize)" } }),
        ),
        (
            "/mcp/files",
            serde_json::json!({ "get": { "summary": "List non-protected files within scoped AI/MCP token directories (scope: ai:read or mcp:read)" } }),
        ),
        (
            "/mcp/directories",
            serde_json::json!({ "post": { "summary": "Create folder inside scoped read/write MCP token directory (scope: mcp:write)" } }),
        ),
    ];
    for (path, def) in entries {
        paths.insert(path.to_owned(), def);
    }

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
        "paths": serde_json::Value::Object(paths)
    });
    json_api(spec, StatusCode::OK)
}

pub async fn files(
    user: Authenticated<User>,
    Query(q): Query<FilesQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "files:read")?;
    let page =
        catalog::actions::list_files(&user, Listing::for_api(q.before, q.directory, q.trash.unwrap_or(false))).await?;
    json_api(page, StatusCode::OK)
}

pub async fn directories(
    user: Authenticated<User>,
    Query(q): Query<FilesQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "files:read")?;
    let page =
        catalog::actions::list_directories(&user, Listing::for_api(q.before, q.directory, q.trash.unwrap_or(false)))
            .await?;
    json_api(page, StatusCode::OK)
}

pub async fn create_directory(
    user: Authenticated<User>,
    form: ValidRequest<CreateDirectoryPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "files:write")?;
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

pub async fn connections(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "files:read")?;
    let data = account_actions::list_connections_for_user(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn transfers(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "transfers:read")?;
    let status = transfer_status::get_transfer_status(&user).await?;
    json_api(status, StatusCode::OK)
}

pub async fn search(
    user: Authenticated<User>,
    Query(q): Query<SearchQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "search:read")?;
    let definition = Definition::parse(q.spec.as_deref().unwrap_or("{}"))?;
    let page = discovery::search(&user, definition, q.cursor.as_deref()).await?;
    json_api(page, StatusCode::OK)
}

pub async fn sharing_links(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let data = sharing_links::list_outgoing_shares(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn workspaces(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "workspaces:read")?;
    let data = sharing_workspaces::list_workspaces(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn sync_changes(
    user: Authenticated<User>,
    Query(q): Query<SyncQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "sync:read")?;
    let page =
        catalog::actions::sync::delta_changes(&user, q.since.unwrap_or(0), q.directory_id, q.limit.unwrap_or(50))
            .await?;
    json_api(page, StatusCode::OK)
}

pub async fn list_webhooks(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "webhooks:write")?;
    let data = webhook_actions::list_webhooks(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn create_webhook(
    user: Authenticated<User>,
    form: ValidRequest<CreateWebhookPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "webhooks:write")?;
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
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<TestWebhookPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "webhooks:write")?;
    let delivery = webhook_actions::enqueue_delivery(
        &user,
        parse_id(&id)?,
        &input.event_type,
        input.payload.unwrap_or_else(|| serde_json::json!({ "ping": true })),
    )
    .await?;
    json_api(delivery, StatusCode::ACCEPTED)
}

pub async fn list_deliveries(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "webhooks:write")?;
    let data = webhook_actions::list_deliveries(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn delete_webhook(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "webhooks:write")?;
    webhook_actions::delete_webhook(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

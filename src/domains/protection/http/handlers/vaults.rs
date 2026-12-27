use crate::domains::protection::actions::vaults as actions;
use crate::domains::protection::dto::vaults::VaultEnvelope;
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
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

fn envelope_from(request: &Request) -> laravel::Result<VaultEnvelope> {
    let body = request.content().map(|b| b.as_ref()).unwrap_or_default();
    serde_json::from_slice(body).map_err(|_| laravel::abort_with(422, "Invalid vault envelope."))
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_vaults(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Params(connection_id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    actions::create_vault(&user, parse_id(&connection_id)?, &envelope_from(&request)?).await?;
    json(serde_json::json!({ "created": true }), StatusCode::CREATED)
}

pub async fn update(
    user: Authenticated<User>,
    Params(connection_id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    actions::replace_vault(&user, parse_id(&connection_id)?, &envelope_from(&request)?).await?;
    json(serde_json::json!({ "updated": true }), StatusCode::OK)
}

pub async fn store_managed(
    user: Authenticated<User>,
    Params(drive_id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    actions::create_managed_vault(&user, parse_id(&drive_id)?, &envelope_from(&request)?).await?;
    json(serde_json::json!({ "created": true }), StatusCode::CREATED)
}

pub async fn update_managed(
    user: Authenticated<User>,
    Params(drive_id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    actions::replace_managed_vault(&user, parse_id(&drive_id)?, &envelope_from(&request)?).await?;
    json(serde_json::json!({ "updated": true }), StatusCode::OK)
}

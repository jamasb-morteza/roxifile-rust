use crate::domains::networking::{
    actions::web_proxies,
    dto::proxies::{CreateProxyDto, UpdateProxyDto},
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

#[laravel::input]
#[validate(authenticated)]
pub struct CreateProxyPayload {
    #[validate(required, max_length(64))]
    name: String,
    #[validate(required, max_length(2048))]
    url: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProxyPayload {
    #[validate(max_length(64))]
    name: Option<String>,
    #[validate(max_length(2048))]
    url: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfigureProxyPayload {
    enabled: bool,
    scheduled: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RunProbePayload {
    extended: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AssignProxyPayload {
    proxy_id: Option<i64>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let proxies = web_proxies::list_proxies(&user).await?;
    json_response(serde_json::json!({ "data": proxies }), StatusCode::OK)
}

pub async fn store(user: Authenticated<User>, Valid(input): Valid<CreateProxyPayload>) -> laravel::Result<Response> {
    let created = web_proxies::create_proxy(
        &user,
        CreateProxyDto {
            name: input.name,
            url: input.url,
        },
    )
    .await?;
    json_response(created, StatusCode::CREATED)
}

pub async fn update(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpdateProxyPayload>,
) -> laravel::Result<Response> {
    let updated = web_proxies::update_proxy(
        &user,
        parse_id(&id)?,
        UpdateProxyDto {
            name: input.name,
            url: input.url,
        },
    )
    .await?;
    json_response(updated, StatusCode::OK)
}

pub async fn configure(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<ConfigureProxyPayload>,
) -> laravel::Result<Response> {
    let updated = web_proxies::configure_proxy(&user, parse_id(&id)?, input.enabled, input.scheduled).await?;
    json_response(updated, StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    web_proxies::delete_proxy(&user, parse_id(&id)?).await?;
    Ok(Response::new("")
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}

pub async fn probe(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<RunProbePayload>,
) -> laravel::Result<Response> {
    let result = web_proxies::run_manual_probe(&user, parse_id(&id)?, input.extended.unwrap_or(false)).await?;
    json_response(result, StatusCode::OK)
}

pub async fn diagnostics(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let detail = web_proxies::get_proxy_diagnostics(&user, parse_id(&id)?).await?;
    json_response(detail, StatusCode::OK)
}

pub async fn assign_connection_proxy(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AssignProxyPayload>,
) -> laravel::Result<Response> {
    let assigned = web_proxies::assign_proxy_to_session(&user, parse_id(&id)?, input.proxy_id).await?;
    json_response(serde_json::json!({ "proxy_id": assigned }), StatusCode::OK)
}

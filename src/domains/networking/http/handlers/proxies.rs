use crate::domains::networking::{
    actions::{proxy_registry::DEFAULT_PROXY_ATTEMPTS, web_proxies},
    dto::proxies::{CreateProxyDto, UpdateProxyDto},
};
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::Sometimes;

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
    proxy_id: Sometimes<Option<serde_json::Value>>,
    proxy_ids: Option<Vec<String>>,
    proxy_failure_limit: Option<u8>,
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
    let ids = match input.proxy_ids {
        Some(ids) => {
            if !matches!(input.proxy_id, Sometimes::Missing) {
                return Err(laravel::abort_with(422, "Choose proxy_ids or legacy proxy_id."));
            }
            ids.into_iter()
                .map(|id| parse_id(&id))
                .collect::<laravel::Result<Vec<_>>>()?
        }
        None => match input.proxy_id {
            Sometimes::Present(None) | Sometimes::Present(Some(serde_json::Value::Null)) => Vec::new(),
            Sometimes::Present(Some(value)) => vec![
                value
                    .as_i64()
                    .filter(|id| *id > 0)
                    .ok_or_else(|| laravel::abort_with(422, "Invalid proxy identifier."))?,
            ],
            Sometimes::Missing => return Err(laravel::abort_with(422, "Proxy assignment is required.")),
        },
    };
    let failure_limit = input.proxy_failure_limit.unwrap_or(DEFAULT_PROXY_ATTEMPTS);
    let assigned = web_proxies::assign_proxies_to_session(&user, parse_id(&id)?, ids, failure_limit).await?;
    json_response(
        serde_json::json!({ "proxy_id": assigned.first(), "proxy_ids": assigned, "proxy_failure_limit": failure_limit }),
        StatusCode::OK,
    )
}

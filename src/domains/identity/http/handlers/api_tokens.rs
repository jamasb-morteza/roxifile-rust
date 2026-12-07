use crate::domains::identity::actions::api_tokens as actions;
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

#[laravel::input]
#[validate(authenticated)]
pub struct CreateApiTokenPayload {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required)]
    scopes: Vec<String>,
    expires_in_days: Option<i64>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_api_tokens(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(user: Authenticated<User>, Valid(input): Valid<CreateApiTokenPayload>) -> laravel::Result<Response> {
    let created = actions::create_api_token(&user, &input.name, input.scopes, input.expires_in_days).await?;
    json(created, StatusCode::CREATED)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::revoke_api_token(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "revoked": true }), StatusCode::OK)
}

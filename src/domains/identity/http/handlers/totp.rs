use super::super::super::actions::totp as actions;
use crate::models::User;
use laravel::hash::Password;
use laravel::prelude::*;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct TotpSetupInput {
    #[validate(required, max_length(1024))]
    current_password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TotpCodeInput {
    #[validate(required, max_length(32))]
    code: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TotpDisableInput {
    #[validate(required, max_length(1024))]
    current_password: Password,
    #[validate(required, max_length(32))]
    code: String,
}

pub async fn status(user: Authenticated<User>) -> laravel::Result<Response> {
    let summary = actions::status(&user).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn setup(user: Authenticated<User>, Valid(form): Valid<TotpSetupInput>) -> laravel::Result<Response> {
    let summary = actions::setup(&user, &form.current_password).await?;
    json_response(summary, StatusCode::CREATED)
}

pub async fn confirm(user: Authenticated<User>, Valid(form): Valid<TotpCodeInput>) -> laravel::Result<Response> {
    let summary = actions::confirm(&user, &form.code).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn verify(user: Authenticated<User>, Valid(form): Valid<TotpCodeInput>) -> laravel::Result<Response> {
    let summary = actions::verify(&user, &form.code).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn disable(user: Authenticated<User>, Valid(form): Valid<TotpDisableInput>) -> laravel::Result<Response> {
    actions::disable(&user, &form.current_password, &form.code).await?;
    json_response(serde_json::json!({ "enabled": false }), StatusCode::OK)
}

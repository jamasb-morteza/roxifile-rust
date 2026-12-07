use crate::domains::sharing::actions::requests as actions;
use crate::domains::sharing::dto::requests::{CreateFileRequestInput, SubmitFileRequestInput};
use crate::models::User;
use laravel::auth::Auth;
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
pub struct CreateFileRequestPayload {
    #[validate(required, max_length(120))]
    name: String,
    directory_id: Option<i64>,
    #[validate(max_length(72))]
    password: Option<String>,
    expires_in_seconds: Option<i64>,
    max_submissions: Option<i32>,
    max_total_bytes: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct SubmitFileRequestPayload {
    #[validate(required, max_length(255))]
    filename: String,
    #[validate(required, min_value(0))]
    size_bytes: i64,
    #[validate(required, max_length(64))]
    sha256: String,
    #[validate(max_length(72))]
    password: Option<String>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_file_requests(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateFileRequestPayload>,
) -> laravel::Result<Response> {
    let created = actions::create_file_request(
        &user,
        CreateFileRequestInput {
            name: input.name,
            directory_id: input.directory_id,
            password: input.password,
            expires_in_seconds: input.expires_in_seconds,
            max_submissions: input.max_submissions,
            max_total_bytes: input.max_total_bytes,
        },
    )
    .await?;
    json(created, StatusCode::CREATED)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let revoked = actions::revoke_file_request(&user, parse_id(&id)?).await?;
    json(revoked, StatusCode::OK)
}

pub async fn submissions(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let data = actions::list_request_submissions(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn submit(
    auth: Auth<User>,
    Params(token): Params<String>,
    Valid(input): Valid<SubmitFileRequestPayload>,
) -> laravel::Result<Response> {
    let actor = auth.user().await?;
    let receipt = actions::submit_to_file_request(
        actor.as_ref(),
        &token,
        SubmitFileRequestInput {
            filename: input.filename,
            size_bytes: input.size_bytes,
            sha256: input.sha256,
            password: input.password,
        },
    )
    .await?;
    json(receipt, StatusCode::CREATED)
}

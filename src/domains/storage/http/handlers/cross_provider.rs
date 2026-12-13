use crate::domains::storage::{actions::cross_provider as actions, dto::cross_provider::CreateCrossTransferDto};
use crate::{config::SpoolStorage, models::User};
use laravel::{config::Section, prelude::*};
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

#[laravel::input]
#[validate(authenticated)]
pub struct CreateCrossTransferPayload {
    #[validate(required, max_length(64))]
    request_id: String,
    #[validate(required, max_length(16))]
    operation: String,
    #[validate(required, max_length(16))]
    source_kind: String,
    source_file_id: Option<i64>,
    source_connection_id: Option<i64>,
    #[validate(max_length(512))]
    source_object_key: Option<String>,
    source_device_id: Option<i64>,
    source_root_id: Option<i64>,
    #[validate(required, max_length(16))]
    destination_kind: String,
    destination_connection_id: Option<i64>,
    #[validate(max_length(512))]
    destination_object_key: Option<String>,
    destination_device_id: Option<i64>,
    destination_root_id: Option<i64>,
    destination_directory_id: Option<i64>,
    #[validate(max_length(255))]
    destination_name: Option<String>,
}

pub async fn capabilities(user: Authenticated<User>) -> laravel::Result<Response> {
    let overview = actions::capabilities_overview(&user).await?;
    json_response(overview, StatusCode::OK)
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let items = actions::list_cross_transfers(&user).await?;
    let replicas = actions::list_s3_replicas(&user).await?;
    json_response(
        serde_json::json!({ "data": items, "replicas": replicas }),
        StatusCode::OK,
    )
}

pub async fn store(
    user: Authenticated<User>,
    spool: Section<SpoolStorage>,
    Valid(input): Valid<CreateCrossTransferPayload>,
) -> laravel::Result<Response> {
    let transfer = actions::create_cross_transfer(
        &user,
        &spool,
        CreateCrossTransferDto {
            request_id: input.request_id,
            operation: input.operation,
            source_kind: input.source_kind,
            source_file_id: input.source_file_id,
            source_connection_id: input.source_connection_id,
            source_object_key: input.source_object_key,
            source_device_id: input.source_device_id,
            source_root_id: input.source_root_id,
            destination_kind: input.destination_kind,
            destination_connection_id: input.destination_connection_id,
            destination_object_key: input.destination_object_key,
            destination_device_id: input.destination_device_id,
            destination_root_id: input.destination_root_id,
            destination_directory_id: input.destination_directory_id,
            destination_name: input.destination_name,
        },
    )
    .await?;
    let status = if transfer.status == "completed" {
        StatusCode::CREATED
    } else {
        StatusCode::ACCEPTED
    };
    json_response(transfer, status)
}

pub async fn cancel(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let cancelled = actions::cancel_cross_transfer(&user, parse_id(&id)?).await?;
    json_response(cancelled, StatusCode::OK)
}

pub async fn execute(
    user: Authenticated<User>,
    spool: Section<SpoolStorage>,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    let executed = actions::execute_cross_transfer(&user, &spool, parse_id(&id)?).await?;
    json_response(executed, StatusCode::OK)
}

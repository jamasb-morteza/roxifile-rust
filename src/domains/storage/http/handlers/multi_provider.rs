use crate::domains::storage::{
    actions::multi_provider as actions,
    dto::multi_provider::{RecoverReplicaDto, UpdateStorageSelectionDto},
};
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
pub struct UpdateStorageSelectionPayload {
    #[validate(required, max_length(16))]
    default_provider: String,
    telegram_session_id: Option<i64>,
    s3_connection_id: Option<i64>,
    mesh_device_id: Option<i64>,
    mesh_root_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RecoverReplicaPayload {
    #[validate(required, max_length(64))]
    request_id: String,
    destination_telegram_session_id: Option<i64>,
    destination_directory_id: Option<i64>,
    #[validate(max_length(255))]
    destination_name: Option<String>,
}

pub async fn overview(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::overview(&user).await?;
    json_response(data, StatusCode::OK)
}

pub async fn selection(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::get_storage_selection(&user).await?;
    json_response(data, StatusCode::OK)
}

pub async fn update_selection(
    user: Authenticated<User>,
    Valid(input): Valid<UpdateStorageSelectionPayload>,
) -> laravel::Result<Response> {
    let updated = actions::update_storage_selection(
        &user,
        UpdateStorageSelectionDto {
            default_provider: input.default_provider,
            telegram_session_id: input.telegram_session_id,
            s3_connection_id: input.s3_connection_id,
            mesh_device_id: input.mesh_device_id,
            mesh_root_id: input.mesh_root_id,
        },
    )
    .await?;
    json_response(updated, StatusCode::OK)
}

pub async fn quotas(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::multi_provider_quotas(&user).await?;
    json_response(data, StatusCode::OK)
}

pub async fn health(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::provider_health(&user).await?;
    json_response(data, StatusCode::OK)
}

pub async fn reconciliation(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::reconcile_multi_provider(&user).await?;
    json_response(data, StatusCode::OK)
}

pub async fn backup_manifest(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::export_backup_manifest(&user).await?;
    json_response(data, StatusCode::OK)
}

pub async fn verify_replica(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let data = actions::verify_s3_replica(&user, parse_id(&id)?).await?;
    json_response(data, StatusCode::OK)
}

pub async fn recover_replica(
    user: Authenticated<User>,
    spool: Section<SpoolStorage>,
    Params(id): Params<String>,
    Valid(input): Valid<RecoverReplicaPayload>,
) -> laravel::Result<Response> {
    let transfer = actions::recover_s3_replica(
        &user,
        &spool,
        parse_id(&id)?,
        RecoverReplicaDto {
            request_id: input.request_id,
            destination_telegram_session_id: input.destination_telegram_session_id,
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

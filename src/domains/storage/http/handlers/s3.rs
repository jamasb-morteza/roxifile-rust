use super::super::super::actions::s3 as actions;
use super::super::super::dto::s3::{CreateS3ConnectionDto, UpdateS3ConnectionPolicyDto};
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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
pub struct CreateS3ConnectionInput {
    #[validate(required, max_length(100))]
    label: String,
    #[validate(required, max_length(512))]
    endpoint_url: String,
    #[validate(required, max_length(64))]
    region: String,
    #[validate(required, max_length(128))]
    bucket: String,
    #[serde(default)]
    #[validate(max_length(255))]
    key_prefix: Option<String>,
    #[validate(required, max_length(255))]
    access_key_id: String,
    #[validate(required, max_length(512))]
    secret_access_key: String,
    #[serde(default = "default_true")]
    path_style: bool,
    #[serde(default)]
    quota_bytes: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateS3ConnectionPolicyInput {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    quota_bytes: Option<i64>,
    #[serde(default)]
    clear_quota: bool,
}

fn default_true() -> bool {
    true
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let items = actions::list_s3_connections(&user).await?;
    json_response(serde_json::json!({ "data": items }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(form): Valid<CreateS3ConnectionInput>,
) -> laravel::Result<Response> {
    let created = actions::create_s3_connection(
        &user,
        CreateS3ConnectionDto {
            label: form.label,
            endpoint_url: form.endpoint_url,
            region: form.region,
            bucket: form.bucket,
            key_prefix: form.key_prefix.unwrap_or_default(),
            access_key_id: form.access_key_id,
            secret_access_key: form.secret_access_key,
            path_style: form.path_style,
            quota_bytes: form.quota_bytes,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": created }), StatusCode::CREATED)
}

pub async fn update_policy(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateS3ConnectionPolicyInput>,
) -> laravel::Result<Response> {
    let conn_id = parse_id(&id)?;
    let updated = actions::update_s3_connection_policy(
        &user,
        conn_id,
        UpdateS3ConnectionPolicyDto {
            enabled: form.enabled,
            quota_bytes: form.quota_bytes,
            clear_quota: form.clear_quota,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": updated }), StatusCode::OK)
}

pub async fn probe(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let conn_id = parse_id(&id)?;
    let updated = actions::probe_s3_connection(&user, conn_id).await?;
    json_response(serde_json::json!({ "data": updated }), StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let conn_id = parse_id(&id)?;
    actions::delete_s3_connection(&user, conn_id).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

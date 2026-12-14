use crate::domains::storage::{
    actions::mesh_pools as actions,
    dto::mesh_pools::{CreateStoragePoolDto, PoolMemberInput},
};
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
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateStoragePoolInput {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, max_length(32))]
    placement_policy: String,
    #[serde(default = "default_one")]
    min_verified_replicas: i16,
    #[serde(default = "default_true")]
    allow_failover: bool,
    #[serde(default)]
    members: Vec<PoolMemberInput>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ResolvePlacementInput {
    #[serde(default)]
    required_bytes: i64,
}

fn default_one() -> i16 {
    1
}

fn default_true() -> bool {
    true
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let pools = actions::list_pools(&user).await?;
    json_response(serde_json::json!({ "data": pools }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateStoragePoolInput>,
) -> laravel::Result<Response> {
    let pool = actions::create_pool(
        &user,
        CreateStoragePoolDto {
            name: input.name,
            placement_policy: input.placement_policy,
            min_verified_replicas: input.min_verified_replicas,
            allow_failover: input.allow_failover,
            members: input.members,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": pool }), StatusCode::CREATED)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::delete_pool(&user, parse_id(&id)?).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn resolve_placement(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<ResolvePlacementInput>,
) -> laravel::Result<Response> {
    let res = actions::resolve_placement(&user, parse_id(&id)?, input.required_bytes).await?;
    json_response(res, StatusCode::OK)
}

pub async fn file_availability(
    user: Authenticated<User>,
    Params((id, file_id)): Params<(String, String)>,
) -> laravel::Result<Response> {
    let report = actions::evaluate_file_availability(&user, parse_id(&id)?, parse_id(&file_id)?).await?;
    json_response(report, StatusCode::OK)
}

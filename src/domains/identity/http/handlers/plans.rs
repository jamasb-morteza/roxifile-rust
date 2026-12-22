use crate::domains::identity::{
    actions::plans,
    dto::plans::{AssignUserLimitsDto, CreatePlanDto, UpdatePlanDto},
};
use crate::models::User;
use laravel::{hash::Password, prelude::*};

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
pub struct CreatePlanInput {
    #[validate(required, max_length(48))]
    slug: String,
    #[validate(required, max_length(100))]
    name: String,
    #[serde(default)]
    #[validate(max_length(255))]
    description: String,
    max_telegram_connections: i32,
    max_drives_per_connection: i32,
    max_channel_drives: i32,
    max_bot_connections: i32,
    max_concurrent_uploads: i32,
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePlanInput {
    #[validate(max_length(100))]
    name: Option<String>,
    #[validate(max_length(255))]
    description: Option<String>,
    max_telegram_connections: Option<i32>,
    max_drives_per_connection: Option<i32>,
    max_channel_drives: Option<i32>,
    max_bot_connections: Option<i32>,
    max_concurrent_uploads: Option<i32>,
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPlanActionInput {
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AssignUserLimitsInput {
    #[serde(default)]
    plan_id: Option<String>,
    #[serde(default)]
    max_telegram_connections: Option<i32>,
    #[serde(default)]
    max_drives_per_connection: Option<i32>,
    #[serde(default)]
    max_channel_drives: Option<i32>,
    #[serde(default)]
    max_bot_connections: Option<i32>,
    #[serde(default)]
    max_concurrent_uploads: Option<i32>,
    #[validate(required)]
    password: Password,
}

pub async fn my_limits(actor: Authenticated<User>) -> laravel::Result<Response> {
    let summary = plans::user_limits_and_usage(&actor).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    let items = plans::list_plans(&actor).await?;
    json_response(serde_json::json!({ "plans": items }), StatusCode::OK)
}

pub async fn store(actor: Authenticated<User>, Valid(form): Valid<CreatePlanInput>) -> laravel::Result<Response> {
    let plan = plans::create_plan(
        &actor,
        CreatePlanDto {
            slug: form.slug,
            name: form.name,
            description: form.description,
            max_telegram_connections: form.max_telegram_connections,
            max_drives_per_connection: form.max_drives_per_connection,
            max_channel_drives: form.max_channel_drives,
            max_bot_connections: form.max_bot_connections,
            max_concurrent_uploads: form.max_concurrent_uploads,
        },
        &form.password,
    )
    .await?;
    json_response(plan, StatusCode::CREATED)
}

pub async fn update(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdatePlanInput>,
) -> laravel::Result<Response> {
    let plan = plans::update_plan(
        &actor,
        parse_id(&id)?,
        UpdatePlanDto {
            name: form.name,
            description: form.description,
            max_telegram_connections: form.max_telegram_connections,
            max_drives_per_connection: form.max_drives_per_connection,
            max_channel_drives: form.max_channel_drives,
            max_bot_connections: form.max_bot_connections,
            max_concurrent_uploads: form.max_concurrent_uploads,
        },
        &form.password,
    )
    .await?;
    json_response(plan, StatusCode::OK)
}

pub async fn set_default(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<ConfirmPlanActionInput>,
) -> laravel::Result<Response> {
    let items = plans::set_default_plan(&actor, parse_id(&id)?, &form.password).await?;
    json_response(serde_json::json!({ "plans": items }), StatusCode::OK)
}

pub async fn update_user_limits(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<AssignUserLimitsInput>,
) -> laravel::Result<Response> {
    let plan_id = match form.plan_id.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(parse_id(raw)?),
    };
    let (effective_limits, overrides) = plans::assign_user_limits(
        &actor,
        parse_id(&id)?,
        AssignUserLimitsDto {
            plan_id,
            max_telegram_connections: form.max_telegram_connections,
            max_drives_per_connection: form.max_drives_per_connection,
            max_channel_drives: form.max_channel_drives,
            max_bot_connections: form.max_bot_connections,
            max_concurrent_uploads: form.max_concurrent_uploads,
        },
        &form.password,
    )
    .await?;
    json_response(
        serde_json::json!({ "effective_limits": effective_limits, "overrides": overrides }),
        StatusCode::OK,
    )
}

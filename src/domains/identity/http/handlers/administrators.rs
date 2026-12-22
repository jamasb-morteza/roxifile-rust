use super::super::super::actions::{administrators, system_messaging};
use crate::models::User;
use laravel::{
    hash::Password,
    inertia::{self, Page, props},
    prelude::*,
};
use serde::Serialize;

fn json_response(value: impl Serialize) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::query]
pub struct Filters {
    after: Option<String>,
}

#[laravel::query]
pub struct AuditFilters {
    limit: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateUser {
    #[validate(required, max_length(255))]
    name: String,
    #[serde(default)]
    verify: bool,
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SuspendUser {
    suspend: bool,
    #[validate(max_length(255))]
    reason: Option<String>,
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateTelegramMessaging {
    #[validate(required, max_length(24))]
    transport: String,
    admin_telegram_session_id: Option<String>,
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TestTelegramMessaging {
    #[validate(required, max_length(255))]
    recipient: String,
    #[validate(max_length(500))]
    message: Option<String>,
}

pub async fn dashboard(actor: Authenticated<User>) -> laravel::Result<Page> {
    let overview = administrators::admin_dashboard_overview(&actor).await?;
    let audit_logs = administrators::list_audit_logs(&actor, 50).await?;
    let telegram_messaging = system_messaging::get_admin_settings(&actor).await?;
    let plans = super::super::super::actions::plans::list_plans(&actor).await?;
    Ok(inertia::render(
        "Admin/Dashboard",
        props! {
            "overview" => overview,
            "audit_logs" => audit_logs,
            "telegram_messaging" => telegram_messaging,
            "plans" => plans,
        },
    ))
}

pub async fn index(actor: Authenticated<User>, Query(filters): Query<Filters>) -> laravel::Result<Page> {
    let after = filters
        .after
        .as_deref()
        .unwrap_or("0")
        .parse()
        .map_err(|_| laravel::abort(422))?;
    let (users, next) = administrators::list_users(&actor, after).await?;
    let plans = super::super::super::actions::plans::list_plans(&actor).await?;
    Ok(inertia::render(
        "Admin/Users",
        props! {"users"=>users,"next"=>next,"plans"=>plans},
    ))
}

pub async fn update(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateUser>,
) -> laravel::Result<Redirect> {
    let target = id.parse().map_err(|_| laravel::abort(422))?;
    administrators::update_user(&actor, target, form.name, form.verify, &form.password).await?;
    Ok(Redirect::back().with("status", "User updated."))
}

pub async fn overview(actor: Authenticated<User>) -> laravel::Result<Response> {
    let data = administrators::admin_dashboard_overview(&actor).await?;
    json_response(data)
}

pub async fn metrics(actor: Authenticated<User>) -> laravel::Result<Response> {
    let body = administrators::admin_prometheus_metrics(&actor).await?;
    Ok(Response::new(body)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "text/plain; version=0.0.4; charset=utf-8")
        .with_header("Cache-Control", "private, no-store"))
}

pub async fn audit_logs(actor: Authenticated<User>, Query(filters): Query<AuditFilters>) -> laravel::Result<Response> {
    let data = administrators::list_audit_logs(&actor, filters.limit.unwrap_or(50)).await?;
    json_response(serde_json::json!({ "data": data }))
}

pub async fn update_suspension(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<SuspendUser>,
) -> laravel::Result<Response> {
    let target = id.parse().map_err(|_| laravel::abort(422))?;
    let suspended =
        administrators::set_user_suspension(&actor, target, form.suspend, form.reason, &form.password).await?;
    json_response(serde_json::json!({ "suspended": suspended }))
}

pub async fn update_telegram_messaging(
    actor: Authenticated<User>,
    Valid(form): Valid<UpdateTelegramMessaging>,
) -> laravel::Result<Response> {
    let session_id = match form.admin_telegram_session_id.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(raw.parse::<i64>().map_err(|_| laravel::abort(422))?),
    };
    let updated = system_messaging::update_admin_settings(&actor, &form.transport, session_id, &form.password).await?;
    json_response(serde_json::json!({ "telegram_messaging": updated }))
}

pub async fn send_test_telegram_message(
    actor: Authenticated<User>,
    Valid(form): Valid<TestTelegramMessaging>,
) -> laravel::Result<Response> {
    let id = system_messaging::send_admin_test_message(&actor, &form.recipient, form.message).await?;
    json_response(serde_json::json!({ "message_id": id.to_string() }))
}

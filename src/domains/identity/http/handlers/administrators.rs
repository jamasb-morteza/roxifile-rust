use super::super::super::actions::administrators;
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

pub async fn dashboard(actor: Authenticated<User>) -> laravel::Result<Page> {
    let overview = administrators::admin_dashboard_overview(&actor).await?;
    let audit_logs = administrators::list_audit_logs(&actor, 50).await?;
    Ok(inertia::render(
        "Admin/Dashboard",
        props! { "overview" => overview, "audit_logs" => audit_logs },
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
    Ok(inertia::render("Admin/Users", props! {"users"=>users,"next"=>next}))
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

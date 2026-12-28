use super::super::super::actions::trust::{self as actions, DeleteAccount};
use crate::config::SpoolStorage;
use crate::models::User;
use laravel::auth::Auth;
use laravel::config::Section;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::query]
pub struct ExportQuery {
    download: Option<String>,
}

pub async fn overview(user: Authenticated<User>, session: Session) -> laravel::Result<Response> {
    let summary = actions::security_overview(&user, &session.id()).await?;
    json_response(summary, StatusCode::OK)
}

pub async fn export(user: Authenticated<User>, Query(query): Query<ExportQuery>) -> laravel::Result<Response> {
    let payload = actions::export_account_data(&user).await?;
    let mut response = json_response(payload, StatusCode::OK)?;
    if query.download.as_deref() == Some("1") {
        response = response.with_header(
            "Content-Disposition",
            "attachment; filename=\"roxifile-account-export.json\"",
        );
    }
    Ok(response)
}

pub async fn destroy_account(
    auth: Auth<User>,
    spool: Section<SpoolStorage>,
    form: ValidRequest<DeleteAccount>,
) -> laravel::Result<Response> {
    let wants_json = form.request().expects_json() && form.request().header("x-inertia").is_none();
    actions::hard_delete_account(auth, form, &spool).await?;
    if wants_json {
        return json_response(serde_json::json!({ "deleted": true, "redirect": "/" }), StatusCode::OK);
    }
    Ok(Redirect::to("/").into_response())
}

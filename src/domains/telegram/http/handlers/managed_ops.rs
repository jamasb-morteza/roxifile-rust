use crate::domains::telegram::actions::managed_ops;
use crate::models::User;
use laravel::prelude::*;

#[laravel::query]
pub struct ExportQuery {
    #[default]
    download: String,
}

fn json_response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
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

pub async fn admin_overview(actor: Authenticated<User>) -> laravel::Result<Response> {
    json_response(managed_ops::admin_ops_overview(&actor).await?, StatusCode::OK)
}

pub async fn admin_reconcile(actor: Authenticated<User>) -> laravel::Result<Response> {
    json_response(managed_ops::admin_run_reconciliation(&actor).await?, StatusCode::OK)
}

pub async fn admin_acknowledge_alert(
    actor: Authenticated<User>,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    json_response(
        managed_ops::acknowledge_alert(&actor, parse_id(&id)?).await?,
        StatusCode::OK,
    )
}

pub async fn beneficiary_export(
    actor: Authenticated<User>,
    Query(query): Query<ExportQuery>,
) -> laravel::Result<Response> {
    let payload = managed_ops::export_beneficiary_backup(&actor).await?;
    let mut response = json_response(payload, StatusCode::OK)?;
    if matches!(query.download.as_str(), "1" | "true") {
        response = response.with_header(
            "Content-Disposition",
            "attachment; filename=\"roxifile-managed-export.json\"",
        );
    }
    Ok(response)
}

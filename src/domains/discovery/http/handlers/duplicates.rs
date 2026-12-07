use super::super::super::actions::duplicates as actions;
use crate::models::User;
use laravel::prelude::*;

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let report = actions::detect_duplicates(&user).await?;
    Ok(Response::new(serde_json::to_string(&report)?)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

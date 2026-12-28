use crate::config::SpoolStorage;
use crate::domains::media::actions::gallery as actions;
use crate::models::User;
use laravel::config::Section;
use laravel::prelude::*;
use serde::Serialize;

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

pub async fn store(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
) -> laravel::Result<Response> {
    let file_id = parse_id(&id)?;
    let res = actions::extract_item_exif(&user, file_id, &spool).await?;
    json(res, StatusCode::OK)
}

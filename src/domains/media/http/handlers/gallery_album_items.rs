use crate::domains::media::actions::gallery_albums as actions;
use crate::models::User;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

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

fn parse_id_value(val: &serde_json::Value) -> laravel::Result<i64> {
    match val {
        serde_json::Value::Number(num) => num
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(|| laravel::abort_with(422, "Invalid identifier.")),
        serde_json::Value::String(s) => parse_id(s.trim()),
        _ => Err(laravel::abort_with(422, "Invalid identifier.")),
    }
}

#[derive(Deserialize)]
pub struct AlbumItemPath {
    id: String,
    file_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AddGalleryAlbumItemsPayload {
    file_ids: Vec<serde_json::Value>,
}

pub async fn store(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AddGalleryAlbumItemsPayload>,
) -> laravel::Result<Response> {
    let album_id = parse_id(&id)?;
    let file_ids = input
        .file_ids
        .iter()
        .map(parse_id_value)
        .collect::<laravel::Result<Vec<_>>>()?;
    let res = actions::add_album_items(&user, album_id, file_ids).await?;
    json(res, StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(path): Params<AlbumItemPath>) -> laravel::Result<Response> {
    let album_id = parse_id(&path.id)?;
    let file_id = parse_id(&path.file_id)?;
    actions::remove_album_item(&user, album_id, file_id).await?;
    Ok(Response::new(String::new())
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}

use crate::domains::media::actions::gallery_albums as actions;
use crate::domains::media::dto::gallery::{CreateGalleryAlbumInput, UpdateGalleryAlbumInput};
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::Sometimes;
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

fn parse_opt_id(val: Option<serde_json::Value>) -> laravel::Result<Option<i64>> {
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(ref v) => parse_id_value(v).map(Some),
    }
}

fn parse_patch_opt_id(val: Sometimes<Option<serde_json::Value>>) -> laravel::Result<Option<Option<i64>>> {
    match val {
        Sometimes::Missing => Ok(None),
        Sometimes::Present(inner) => parse_opt_id(inner).map(Some),
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateGalleryAlbumPayload {
    #[validate(required, max_length(120))]
    name: String,
    #[validate(max_length(500))]
    description: Option<String>,
    cover_file_id: Option<serde_json::Value>,
    file_ids: Option<Vec<serde_json::Value>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateGalleryAlbumPayload {
    #[validate(max_length(120))]
    name: Option<String>,
    #[validate(max_length(500))]
    description: Option<String>,
    cover_file_id: Sometimes<Option<serde_json::Value>>,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let res = actions::list_albums(&user).await?;
    json(res, StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateGalleryAlbumPayload>,
) -> laravel::Result<Response> {
    let cover_file_id = parse_opt_id(input.cover_file_id)?;
    let file_ids = input
        .file_ids
        .unwrap_or_default()
        .iter()
        .map(parse_id_value)
        .collect::<laravel::Result<Vec<_>>>()?;
    let album = actions::create_album(
        &user,
        CreateGalleryAlbumInput {
            name: input.name,
            description: input.description,
            cover_file_id,
            file_ids,
        },
    )
    .await?;
    json(album, StatusCode::CREATED)
}

pub async fn update(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpdateGalleryAlbumPayload>,
) -> laravel::Result<Response> {
    let album_id = parse_id(&id)?;
    let cover_file_id = parse_patch_opt_id(input.cover_file_id)?;
    let album = actions::update_album(
        &user,
        album_id,
        UpdateGalleryAlbumInput {
            name: input.name,
            description: input.description,
            cover_file_id,
        },
    )
    .await?;
    json(album, StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let album_id = parse_id(&id)?;
    actions::delete_album(&user, album_id).await?;
    Ok(Response::new(String::new())
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}

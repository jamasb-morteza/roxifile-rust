use crate::domains::media::actions::gallery as actions;
use crate::domains::media::dto::gallery::GalleryListQuery;
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::query]
pub struct GalleryQueryParams {
    kind: Option<String>,
    favorite: Option<bool>,
    q: Option<String>,
    album_id: Option<i64>,
    month: Option<String>,
    camera: Option<String>,
    page: Option<i64>,
    per_page: Option<i64>,
}

pub async fn index(user: Authenticated<User>, Query(q): Query<GalleryQueryParams>) -> laravel::Result<Response> {
    let res = actions::list_gallery_items(
        &user,
        GalleryListQuery {
            kind: q.kind,
            favorite: q.favorite,
            q: q.q,
            album_id: q.album_id,
            month: q.month,
            camera: q.camera,
            page: q.page,
            per_page: q.per_page,
        },
    )
    .await?;
    json(res, StatusCode::OK)
}

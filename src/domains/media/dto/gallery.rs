use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
pub struct GalleryItemSummary {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: String,
    pub favorite: bool,
    pub created_at_unix: String,
    pub current_version: i32,
    pub sha256: String,
    pub preview_url: String,
    pub download_url: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GalleryListQuery {
    pub kind: Option<String>,
    pub favorite: Option<bool>,
    pub q: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GalleryListResponse {
    pub data: Vec<GalleryItemSummary>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
}

pub fn validate_gallery_kind(raw: Option<&str>) -> laravel::Result<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(k) if k.eq_ignore_ascii_case("image") => Ok(Some("image".to_owned())),
        Some(k) if k.eq_ignore_ascii_case("video") => Ok(Some("video".to_owned())),
        Some(_) => Err(laravel::abort_with(422, "Invalid gallery media kind.")),
    }
}

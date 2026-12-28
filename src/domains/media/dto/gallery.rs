use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GalleryExifSummary {
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub orientation: Option<i16>,
    pub taken_at_unix: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub iso: Option<i32>,
    pub f_number: Option<f64>,
    pub exposure_time: Option<String>,
    pub focal_length_mm: Option<f64>,
    pub gps_latitude: Option<f64>,
    pub gps_longitude: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GalleryItemSummary {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: String,
    pub favorite: bool,
    pub created_at_unix: String,
    pub taken_at_unix: Option<String>,
    pub current_version: i32,
    pub sha256: String,
    pub preview_url: String,
    pub download_url: String,
    pub exif: Option<GalleryExifSummary>,
    pub album_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GalleryListQuery {
    pub kind: Option<String>,
    pub favorite: Option<bool>,
    pub q: Option<String>,
    pub album_id: Option<i64>,
    pub month: Option<String>,
    pub camera: Option<String>,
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

#[derive(Clone, Debug, Serialize)]
pub struct GalleryAlbumSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub cover_file_id: Option<String>,
    pub cover_preview_url: Option<String>,
    pub item_count: i64,
    pub created_at_unix: String,
    pub updated_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct GalleryAlbumListResponse {
    pub data: Vec<GalleryAlbumSummary>,
}

#[derive(Clone, Debug)]
pub struct CreateGalleryAlbumInput {
    pub name: String,
    pub description: Option<String>,
    pub cover_file_id: Option<i64>,
    pub file_ids: Vec<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateGalleryAlbumInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub cover_file_id: Option<Option<i64>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MutateGalleryAlbumItemsResponse {
    pub album: GalleryAlbumSummary,
    pub added: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExtractGalleryExifResponse {
    pub file_id: String,
    pub exif: Option<GalleryExifSummary>,
    pub extracted: bool,
}

pub fn validate_gallery_kind(raw: Option<&str>) -> laravel::Result<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(k) if k.eq_ignore_ascii_case("image") => Ok(Some("image".to_owned())),
        Some(k) if k.eq_ignore_ascii_case("video") => Ok(Some("video".to_owned())),
        Some(_) => Err(laravel::abort_with(422, "Invalid gallery media kind.")),
    }
}

pub fn validate_gallery_month(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let bytes = s.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return Err(laravel::abort_with(422, "Invalid gallery month filter."));
    }
    let year: i32 = s[0..4]
        .parse()
        .map_err(|_| laravel::abort_with(422, "Invalid gallery month filter."))?;
    let month: u32 = s[5..7]
        .parse()
        .map_err(|_| laravel::abort_with(422, "Invalid gallery month filter."))?;
    if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) {
        return Err(laravel::abort_with(422, "Invalid gallery month filter."));
    }
    Ok(Some(format!("{year:04}-{month:02}")))
}

pub fn validate_album_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid album name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_album_description(raw: Option<&str>) -> laravel::Result<String> {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.chars().count() > 500
        || trimmed
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(laravel::abort_with(422, "Invalid album description."));
    }
    Ok(trimmed.to_owned())
}

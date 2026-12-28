use laravel::auth::policy;
use laravel::model::{BelongsTo, join_row, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "gallery_albums")]
pub struct GalleryAlbum {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub description: String,
    pub cover_file_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct GalleryAlbumPolicy;

#[policy]
impl GalleryAlbumPolicy {
    pub fn view(user: &User, album: &GalleryAlbum) -> bool {
        user.id == album.user_id
    }

    pub fn update(user: &User, album: &GalleryAlbum) -> bool {
        user.id == album.user_id
    }

    pub fn delete(user: &User, album: &GalleryAlbum) -> bool {
        user.id == album.user_id
    }
}

#[join_row(table = "gallery_album_items")]
pub struct GalleryAlbumItem {
    #[default]
    pub position: i32,
    #[default]
    pub added_at: Timestamp,
}

#[model(table = "media_object_exif")]
pub struct MediaObjectExif {
    #[key]
    pub object_id: i64,
    pub user_id: u64,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub orientation: Option<i16>,
    pub taken_at: Option<Timestamp>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub iso: Option<i32>,
    pub f_number: Option<f64>,
    pub exposure_time: Option<String>,
    pub focal_length_mm: Option<f64>,
    pub gps_latitude: Option<f64>,
    pub gps_longitude: Option<f64>,
    #[default]
    pub extracted_at: Timestamp,
}

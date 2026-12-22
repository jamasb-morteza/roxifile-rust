use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::directory::Directory;
use crate::domains::discovery::models::ai::FileAiSuggestion;
use crate::domains::identity::models::user::User;
use crate::domains::media::models::library::MediaTrack;
use crate::domains::sharing::models::workspace::{SharingWorkspace, SharingWorkspaceItem};
use crate::domains::storage::models::storage_object::StorageObject;

#[model(table = "files")]
pub struct File {
    pub id: i64,
    pub user_id: u64,
    pub directory_id: Option<i64>,
    pub name: String,
    pub object_id: i64,
    #[default]
    pub custom_metadata: serde_json::Value,
    #[default]
    pub metadata_revision: i64,
    #[default]
    pub favorite: bool,
    #[default]
    pub current_version: i32,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub directory: BelongsTo<Option<Directory>>,
    #[belongs_to(foreign_key = "object_id")]
    pub storage_object: BelongsTo<StorageObject>,
    #[has_many]
    pub ai_suggestions: HasMany<FileAiSuggestion>,
    #[has_many]
    pub media_tracks: HasMany<MediaTrack>,
    #[belongs_to_many(foreign_join_key = "file_id", related_join_key = "workspace_id")]
    pub workspaces: BelongsToMany<SharingWorkspace, SharingWorkspaceItem>,
}

impl File {
    pub fn active() -> Condition {
        File::deleted_at.is_null()
    }

    pub fn trashed() -> Condition {
        File::deleted_at.is_not_null()
    }

    pub fn favorites() -> Condition {
        File::favorite.eq(true) & File::deleted_at.is_null()
    }
}

pub struct FilePolicy;

#[policy]
impl FilePolicy {
    pub fn view(user: &User, file: &File) -> bool {
        user.id == file.user_id
    }

    pub fn create(user: &User) -> bool {
        user.suspended_at.is_none()
    }

    pub fn update(user: &User, file: &File) -> bool {
        user.id == file.user_id
    }

    pub fn delete(user: &User, file: &File) -> bool {
        user.id == file.user_id
    }

    pub fn restore(user: &User, file: &File) -> bool {
        user.id == file.user_id
    }

    pub fn force_delete(user: &User, file: &File) -> bool {
        user.id == file.user_id
    }
}

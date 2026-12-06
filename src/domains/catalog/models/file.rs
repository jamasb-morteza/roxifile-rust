use crate::models::User;
use laravel::{auth::policy, model::model, time::Timestamp};

#[model(table = "files")]
pub struct File {
    pub id: i64,
    pub user_id: i64,
    pub directory_id: Option<i64>,
    pub name: String,
    pub object_id: i64,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
pub struct FilePolicy;
#[policy]
impl FilePolicy {
    pub fn update(user: &User, file: &File) -> bool {
        i64::try_from(user.id).ok() == Some(file.user_id)
    }
}

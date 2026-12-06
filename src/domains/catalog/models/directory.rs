use crate::models::User;
use laravel::{auth::policy, model::model, time::Timestamp};

#[model]
pub struct Directory {
    pub id: i64,
    pub user_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct DirectoryPolicy;
#[policy]
impl DirectoryPolicy {
    pub fn update(user: &User, directory: &Directory) -> bool {
        i64::try_from(user.id).ok() == Some(directory.user_id)
    }
}

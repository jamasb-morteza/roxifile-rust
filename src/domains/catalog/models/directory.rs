use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;
use crate::domains::sharing::models::file_request::SharingFileRequest;

#[model]
pub struct Directory {
    pub id: i64,
    pub user_id: u64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "parent_id")]
    pub parent: BelongsTo<Option<Directory>>,
    #[has_many(foreign_key = "parent_id")]
    pub children: HasMany<Directory>,
    #[has_many]
    pub files: HasMany<File>,
    #[has_many]
    pub file_requests: HasMany<SharingFileRequest>,
}

impl Directory {
    pub fn active() -> Condition {
        Directory::deleted_at.is_null()
    }

    pub fn trashed() -> Condition {
        Directory::deleted_at.is_not_null()
    }

    pub fn roots() -> Condition {
        Directory::parent_id.is_null() & Directory::deleted_at.is_null()
    }
}

pub struct DirectoryPolicy;

#[policy]
impl DirectoryPolicy {
    pub fn view(user: &User, directory: &Directory) -> bool {
        user.id == directory.user_id
    }

    pub fn create(user: &User) -> bool {
        user.suspended_at.is_none()
    }

    pub fn update(user: &User, directory: &Directory) -> bool {
        user.id == directory.user_id
    }

    pub fn delete(user: &User, directory: &Directory) -> bool {
        user.id == directory.user_id
    }

    pub fn restore(user: &User, directory: &Directory) -> bool {
        user.id == directory.user_id
    }

    pub fn force_delete(user: &User, directory: &Directory) -> bool {
        user.id == directory.user_id
    }
}

#[factory(Directory)]
pub struct DirectoryFactory;

impl DirectoryFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Directory> {
        create!(Directory {
            user: User::factory(),
            name: format!("folder-{}", fake.unique().number::<u32>(1..999_999)),
        })
    }

    pub fn trashed(self) -> Self {
        self.state(|dir, _| dir.deleted_at(laravel::now()))
    }
}

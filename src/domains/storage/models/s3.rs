use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;

#[model(table = "s3_storage_connections")]
pub struct S3StorageConnection {
    pub id: i64,
    pub user_id: u64,
    pub label: String,
    pub endpoint_url: String,
    #[default]
    pub region: String,
    pub bucket: String,
    #[default]
    pub key_prefix: String,
    #[serde(skip)]
    pub access_key_id: String,
    #[serde(skip)]
    pub secret_access_key: String,
    #[default]
    pub path_style: bool,
    #[default]
    pub enabled: bool,
    pub last_probe_ok: Option<bool>,
    pub last_probe_at: Option<Timestamp>,
    pub quota_bytes: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "s3_connection_id")]
    pub replicas: HasMany<S3ObjectReplica>,
}

pub struct S3StorageConnectionPolicy;

#[policy]
impl S3StorageConnectionPolicy {
    pub fn view(user: &User, connection: &S3StorageConnection) -> bool {
        user.id == connection.user_id
    }

    pub fn update(user: &User, connection: &S3StorageConnection) -> bool {
        user.id == connection.user_id
    }

    pub fn delete(user: &User, connection: &S3StorageConnection) -> bool {
        user.id == connection.user_id
    }
}

#[model(table = "s3_object_replicas")]
pub struct S3ObjectReplica {
    pub id: i64,
    pub user_id: u64,
    pub s3_connection_id: i64,
    pub file_id: Option<i64>,
    pub object_key: String,
    pub size_bytes: i64,
    #[serde(skip)]
    pub sha256: Vec<u8>,
    #[default]
    pub verified_at: Timestamp,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "s3_connection_id")]
    pub connection: BelongsTo<S3StorageConnection>,
    #[belongs_to]
    pub file: BelongsTo<Option<File>>,
}

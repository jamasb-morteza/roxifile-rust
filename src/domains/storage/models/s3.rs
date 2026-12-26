use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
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

impl S3StorageConnection {
    pub fn active() -> Condition {
        S3StorageConnection::enabled.eq(true)
    }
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

#[factory(S3StorageConnection)]
pub struct S3StorageConnectionFactory;

impl S3StorageConnectionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<S3StorageConnection> {
        let n = fake.unique().number::<u32>(1..999_999);
        create!(S3StorageConnection {
            user: User::factory(),
            label: format!("S3 Connection {n}"),
            endpoint_url: "https://s3.example.com",
            bucket: format!("roxi-bucket-{n}"),
            access_key_id: "AKIAFACTORYTESTKEY",
            secret_access_key: "factory-secret-access-key",
        })
    }

    pub fn disabled(self) -> Self {
        self.state(|conn, _| conn.enabled(false))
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

use laravel::auth::policy;
use laravel::db::Condition;
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::Enum;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;
use crate::domains::storage::models::storage_object::StorageObject;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StorageProviderKind {
    Telegram,
    S3,
    Mesh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StorageDeletionState {
    Pending,
    NeedsReview,
    Verified,
    Reclaimed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StorageAuditRunState {
    Running,
    Completed,
    Superseded,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StorageAuditIncidentState {
    Open,
    Acknowledged,
    Resolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StorageProviderTransferOperation {
    Copy,
    Move,
    Migrate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StorageProviderTransferStatus {
    Pending,
    InProgress,
    Verified,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StoragePoolPlacementPolicy {
    PrimaryWithFailover,
    MostFreeSpace,
    RedundantMirror,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StoragePoolMemberRole {
    Primary,
    Replica,
    Failover,
}

#[model(table = "storage_quota_limits")]
pub struct StorageQuotaLimit {
    #[key]
    pub user_id: u64,
    pub limit_bytes: i64,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "storage_provider_preferences")]
pub struct StorageProviderPreference {
    #[key]
    pub user_id: u64,
    #[default]
    pub default_provider: StorageProviderKind,
    pub default_telegram_session_id: Option<i64>,
    pub default_s3_connection_id: Option<i64>,
    pub default_mesh_device_id: Option<i64>,
    pub default_mesh_root_id: Option<i64>,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "storage_object_deletion_requests")]
pub struct StorageObjectDeletionRequest {
    #[key]
    pub object_id: i64,
    pub user_id: u64,
    #[default]
    pub requested_at: Timestamp,
    #[default]
    pub state: StorageDeletionState,
    #[serde(skip)]
    pub lease_token: Option<Uuid>,
    pub lease_expires_at: Option<Timestamp>,
    pub dispatched_at: Option<Timestamp>,
    pub dispatched_locator: Option<String>,
    pub acknowledged_at: Option<Timestamp>,
    pub verified_at: Option<Timestamp>,
    pub reclaimed_at: Option<Timestamp>,

    #[belongs_to(foreign_key = "object_id")]
    pub storage_object: BelongsTo<StorageObject>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[model(table = "storage_audit_runs")]
pub struct StorageAuditRun {
    pub id: i64,
    pub user_id: u64,
    pub transfer_id: i64,
    pub source: String,
    #[default]
    pub full_hash: bool,
    #[default]
    pub state: StorageAuditRunState,
    #[default]
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub evidence: Option<serde_json::Value>,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "last_run_id")]
    pub incidents: HasMany<StorageAuditIncident>,
}

#[model(table = "storage_audit_incidents")]
pub struct StorageAuditIncident {
    pub id: i64,
    pub user_id: u64,
    pub transfer_id: i64,
    pub check_kind: String,
    pub code: String,
    pub state: StorageAuditIncidentState,
    pub occurrences: i64,
    pub first_run_id: i64,
    pub last_run_id: i64,
    pub resolved_run_id: Option<i64>,
    pub acknowledged_at: Option<Timestamp>,

    #[belongs_to(foreign_key = "last_run_id")]
    pub run: BelongsTo<StorageAuditRun>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl StorageAuditIncident {
    pub fn open() -> Condition {
        StorageAuditIncident::state.eq(StorageAuditIncidentState::Open)
    }
}

#[model(table = "storage_provider_transfers")]
pub struct StorageProviderTransfer {
    pub id: i64,
    pub user_id: u64,
    pub request_id: Uuid,
    pub operation: StorageProviderTransferOperation,
    pub source_kind: StorageProviderKind,
    pub source_ref: String,
    pub source_file_id: Option<i64>,
    pub destination_kind: StorageProviderKind,
    pub destination_ref: String,
    pub destination_object_key: Option<String>,
    pub destination_file_id: Option<i64>,
    #[default]
    pub bytes_total: i64,
    #[default]
    pub bytes_transferred: i64,
    pub source_sha256: Option<String>,
    pub destination_sha256: Option<String>,
    #[default]
    pub verified: bool,
    pub status: StorageProviderTransferStatus,
    pub error_message: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub completed_at: Option<Timestamp>,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "destination_file_id")]
    pub destination_file: BelongsTo<Option<File>>,
}

impl StorageProviderTransfer {
    pub fn in_flight() -> Condition {
        StorageProviderTransfer::status.is_in([
            StorageProviderTransferStatus::Pending,
            StorageProviderTransferStatus::InProgress,
            StorageProviderTransferStatus::Verified,
        ])
    }

    pub fn completed() -> Condition {
        StorageProviderTransfer::status.eq(StorageProviderTransferStatus::Completed)
    }
}

#[model(table = "storage_pools")]
pub struct StoragePool {
    pub id: i64,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub placement_policy: StoragePoolPlacementPolicy,
    #[default]
    pub min_verified_replicas: i16,
    #[default]
    pub allow_failover: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "pool_id")]
    pub members: HasMany<StoragePoolMember>,
}

pub struct StoragePoolPolicy;

#[policy]
impl StoragePoolPolicy {
    pub fn view(user: &User, pool: &StoragePool) -> bool {
        user.id == pool.user_id
    }

    pub fn update(user: &User, pool: &StoragePool) -> bool {
        user.id == pool.user_id
    }

    pub fn delete(user: &User, pool: &StoragePool) -> bool {
        user.id == pool.user_id
    }
}

#[factory(StoragePool)]
pub struct StoragePoolFactory;

impl StoragePoolFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<StoragePool> {
        create!(StoragePool {
            user: User::factory(),
            name: format!("Pool {}", fake.unique().number::<u32>(1..999_999)),
        })
    }
}

#[model(table = "storage_pool_members")]
pub struct StoragePoolMember {
    pub id: i64,
    pub pool_id: i64,
    pub user_id: u64,
    pub provider_kind: StorageProviderKind,
    pub telegram_session_id: Option<i64>,
    pub s3_connection_id: Option<i64>,
    pub mesh_device_id: Option<i64>,
    pub mesh_root_id: Option<i64>,
    #[default]
    pub priority: i16,
    #[default]
    pub role: StoragePoolMemberRole,
    #[default]
    pub enabled: bool,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "pool_id")]
    pub pool: BelongsTo<StoragePool>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl StoragePoolMember {
    pub fn active() -> Condition {
        StoragePoolMember::enabled.eq(true)
    }
}

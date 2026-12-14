use laravel::validation::Validate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Validate)]
pub struct PoolMemberInput {
    pub provider_kind: String,
    pub telegram_session_id: Option<i64>,
    pub s3_connection_id: Option<i64>,
    pub mesh_device_id: Option<i64>,
    pub mesh_root_id: Option<i64>,
    pub priority: Option<i16>,
    pub role: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct CreateStoragePoolDto {
    pub name: String,
    pub placement_policy: String,
    pub min_verified_replicas: i16,
    pub allow_failover: bool,
    pub members: Vec<PoolMemberInput>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PoolMemberStatus {
    pub id: String,
    pub provider_kind: String,
    pub target_id: String,
    pub label: String,
    pub role: String,
    pub priority: i16,
    pub enabled: bool,
    pub eligible: bool,
    pub health_status: &'static str,
    pub reason: Option<String>,
    pub remaining_bytes: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StoragePoolSummary {
    pub id: String,
    pub name: String,
    pub placement_policy: String,
    pub min_verified_replicas: i16,
    pub allow_failover: bool,
    pub status: &'static str,
    pub eligible_member_count: usize,
    pub members: Vec<PoolMemberStatus>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlacementResolution {
    pub pool_id: String,
    pub placement_policy: String,
    pub required_bytes: String,
    pub failover_activated: bool,
    pub selected_targets: Vec<PoolMemberStatus>,
    pub skipped_members: Vec<PoolMemberStatus>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PoolAvailabilityCopy {
    pub member_id: String,
    pub provider_kind: String,
    pub target_id: String,
    pub label: String,
    pub role: String,
    pub priority: i16,
    pub verified_copy_present: bool,
    pub accessible_now: bool,
    pub status_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PoolFileAvailabilityReport {
    pub pool_id: String,
    pub file_id: String,
    pub sha256_hex: String,
    pub size_bytes: String,
    pub available_now: bool,
    pub meets_redundancy_target: bool,
    pub min_verified_replicas: i16,
    pub verified_accessible_copies: usize,
    pub verified_offline_copies: usize,
    pub read_failover_active: bool,
    pub recommended_read_target: Option<PoolAvailabilityCopy>,
    pub copies: Vec<PoolAvailabilityCopy>,
}

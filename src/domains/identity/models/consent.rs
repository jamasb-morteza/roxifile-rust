use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::api_token::ApiPersonalToken;
use crate::domains::identity::models::security::AccountSecurityAuditLog;
use crate::domains::identity::models::user::User;

#[model(table = "consent_records")]
pub struct ConsentRecord {
    pub id: i64,
    pub user_id: u64,
    pub purpose_key: String,
    #[default]
    pub policy_version: i32,
    pub state: String,
    #[default]
    pub scope_json: serde_json::Value,
    pub granted_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub audit_event_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "audit_event_id")]
    pub audit_event: BelongsTo<Option<AccountSecurityAuditLog>>,
}

pub struct ConsentRecordPolicy;

#[policy]
impl ConsentRecordPolicy {
    pub fn view(user: &User, record: &ConsentRecord) -> bool {
        user.id == record.user_id
    }

    pub fn update(user: &User, record: &ConsentRecord) -> bool {
        user.id == record.user_id
    }
}

#[model(table = "voluntary_file_contributions")]
pub struct VoluntaryFileContribution {
    pub id: i64,
    pub user_id: u64,
    pub file_id: i64,
    #[default]
    pub share_metadata_only: bool,
    #[default]
    pub points_awarded: i32,
    #[default]
    pub rating_sum: i32,
    #[default]
    pub rating_count: i32,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub file: BelongsTo<File>,
}

pub struct VoluntaryFileContributionPolicy;

#[policy]
impl VoluntaryFileContributionPolicy {
    pub fn view(user: &User, contribution: &VoluntaryFileContribution) -> bool {
        user.id == contribution.user_id
    }

    pub fn delete(user: &User, contribution: &VoluntaryFileContribution) -> bool {
        user.id == contribution.user_id
    }
}

#[model(table = "ai_mcp_access_audit_logs")]
pub struct AiMcpAccessAuditLog {
    pub id: i64,
    pub user_id: u64,
    pub token_id: Option<i64>,
    pub tool_name: String,
    pub access_mode: String,
    pub directory_id: Option<i64>,
    #[default]
    pub returned_items_count: i32,
    #[default]
    pub excluded_protected_count: i32,
    pub status: String,
    pub reason: Option<String>,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "token_id")]
    pub token: BelongsTo<Option<ApiPersonalToken>>,
}

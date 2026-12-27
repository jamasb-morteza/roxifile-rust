use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupProof {
    pub owner_verified: bool,
    pub service_rights_verified: bool,
    pub group_private_verified: bool,
}

impl GroupProof {
    pub const fn complete() -> Self {
        Self {
            owner_verified: true,
            service_rights_verified: true,
            group_private_verified: true,
        }
    }

    pub const fn is_complete(self) -> bool {
        self.owner_verified && self.service_rights_verified && self.group_private_verified
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct GroupChallengeStatus {
    pub id: String,
    pub label: String,
    pub deletion_policy: String,
    pub workspace_id: Option<String>,
    pub state: String,
    pub group_chat_id: Option<String>,
    pub group_title: Option<String>,
    pub owner_verified: bool,
    pub service_rights_verified: bool,
    pub group_private_verified: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct StartedGroupChallenge {
    pub id: String,
    pub label: String,
    pub deletion_policy: String,
    pub workspace_id: Option<String>,
    pub service_username: String,
    pub code: String,
    pub quota_mib: i64,
    pub max_file_mib: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedGroupGrantSummary {
    pub id: String,
    pub drive_id: String,
    pub grantee_email: String,
    pub grantee_name: String,
    pub scope: String,
    pub workspace_id: Option<String>,
    pub workspace_name: Option<String>,
    pub role: String,
    pub state: String,
    pub is_self: bool,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedGroupDriveSummary {
    pub id: String,
    pub label: String,
    pub destination_chat_id: String,
    pub destination_title: Option<String>,
    pub state: String,
    pub deletion_policy: String,
    pub workspace_id: Option<String>,
    pub workspace_name: Option<String>,
    pub access_role: String,
    pub permission_loss_reason: Option<String>,
    pub recovery_requested: bool,
    pub rights_verified_at_unix: Option<String>,
    pub quota_mib: i64,
    pub max_file_mib: i64,
    pub used_bytes: String,
    pub transfers_enabled: bool,
    pub can_write: bool,
    pub grants: Vec<ManagedGroupGrantSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManagedGroupOverview {
    pub paired: bool,
    pub group_drives_allowed: bool,
    pub service_username: Option<String>,
    pub active_challenge: Option<GroupChallengeStatus>,
    pub owned_drives: Vec<ManagedGroupDriveSummary>,
    pub shared_drives: Vec<ManagedGroupDriveSummary>,
}

#[derive(Clone, Debug)]
pub struct DueGroupCheck {
    pub drive_id: i64,
    pub group_chat_id: i64,
    pub beneficiary_peer_id: i64,
    pub permission_lost: bool,
}

#[derive(Clone, Debug)]
pub struct DueGroupWork {
    pub pending_challenge_peers: Vec<i64>,
    pub drive_checks: Vec<DueGroupCheck>,
}

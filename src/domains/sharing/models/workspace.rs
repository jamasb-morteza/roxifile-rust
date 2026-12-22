use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, join_row, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domains::catalog::models::file::File;
use crate::domains::identity::models::user::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceRole {
    Viewer,
    Downloader,
    Uploader,
    Editor,
    Manager,
    Owner,
}

#[join_row(table = "sharing_workspace_members")]
pub struct SharingWorkspaceMember {
    pub role: WorkspaceRole,
    #[default]
    pub last_read_activity_id: i64,
    #[default]
    pub joined_at: Timestamp,
}

#[join_row(table = "sharing_workspace_items")]
pub struct SharingWorkspaceItem {
    pub added_by_user_id: u64,
    pub display_name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "sharing_workspaces")]
pub struct SharingWorkspace {
    pub id: i64,
    pub owner_id: u64,
    pub name: String,
    #[default]
    pub description: String,
    #[default]
    pub encrypted: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "owner_id")]
    pub owner: BelongsTo<User>,
    #[belongs_to_many(foreign_join_key = "workspace_id", related_join_key = "user_id")]
    pub members: BelongsToMany<User, SharingWorkspaceMember>,
    #[belongs_to_many(foreign_join_key = "workspace_id", related_join_key = "file_id")]
    pub files: BelongsToMany<File, SharingWorkspaceItem>,
    #[has_many(foreign_key = "workspace_id")]
    pub invitations: HasMany<SharingWorkspaceInvitation>,
    #[has_many(foreign_key = "workspace_id")]
    pub comments: HasMany<SharingWorkspaceComment>,
    #[has_many(foreign_key = "workspace_id")]
    pub activities: HasMany<SharingWorkspaceActivity>,
}

pub struct SharingWorkspacePolicy;

#[policy]
impl SharingWorkspacePolicy {
    pub async fn view(user: &User, workspace: &SharingWorkspace) -> laravel::Result<bool> {
        if user.id == workspace.owner_id {
            return Ok(true);
        }
        workspace.members().query().filter(User::id.eq(user.id)).exists().await
    }

    pub async fn update(user: &User, workspace: &SharingWorkspace) -> laravel::Result<bool> {
        if user.id == workspace.owner_id {
            return Ok(true);
        }
        workspace
            .members()
            .query()
            .filter(
                User::id.eq(user.id)
                    & SharingWorkspaceMember::role.is_in([WorkspaceRole::Manager, WorkspaceRole::Owner]),
            )
            .exists()
            .await
    }

    pub fn delete(user: &User, workspace: &SharingWorkspace) -> bool {
        user.id == workspace.owner_id
    }
}

#[model(table = "sharing_workspace_invitations")]
pub struct SharingWorkspaceInvitation {
    pub id: i64,
    pub workspace_id: i64,
    pub invited_by_user_id: u64,
    pub email: String,
    pub role: WorkspaceRole,
    #[serde(skip)]
    pub token_hash: String,
    #[default]
    pub state: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "workspace_id")]
    pub workspace: BelongsTo<SharingWorkspace>,
    #[belongs_to(foreign_key = "invited_by_user_id")]
    pub invited_by: BelongsTo<User>,
}

#[model(table = "sharing_workspace_comments")]
pub struct SharingWorkspaceComment {
    pub id: i64,
    pub workspace_id: i64,
    pub file_id: Option<i64>,
    pub author_user_id: u64,
    pub body: String,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "workspace_id")]
    pub workspace: BelongsTo<SharingWorkspace>,
    #[belongs_to]
    pub file: BelongsTo<Option<File>>,
    #[belongs_to(foreign_key = "author_user_id")]
    pub author: BelongsTo<User>,
}

#[model(table = "sharing_workspace_activities")]
pub struct SharingWorkspaceActivity {
    pub id: i64,
    pub workspace_id: i64,
    pub actor_user_id: u64,
    pub action: String,
    pub summary: String,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "workspace_id")]
    pub workspace: BelongsTo<SharingWorkspace>,
    #[belongs_to(foreign_key = "actor_user_id")]
    pub actor: BelongsTo<User>,
}

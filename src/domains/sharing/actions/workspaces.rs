//! Collaborative workspaces, role hierarchy, invitations, delegated files, comments, activity, and unread tracking.
use crate::domains::sharing::dto::links::{generate_opaque_token, hash_opaque_token, validate_copied_name};
use crate::domains::sharing::dto::workspaces::{
    CreatedWorkspaceInvitation, WorkspaceActivitySummary, WorkspaceCommentSummary, WorkspaceDetail,
    WorkspaceInvitationSummary, WorkspaceItemSummary, WorkspaceMemberSummary, WorkspaceSummary, can_assign_role,
    can_manage_member, permits, validate_comment_body, validate_email, validate_workspace_description,
    validate_workspace_name,
};
use crate::domains::{catalog, identity};
use crate::models::{
    File, ProtectionDevice, ProtectionDeviceStatus, SharingWorkspace, SharingWorkspaceActivity,
    SharingWorkspaceComment, SharingWorkspaceInvitation, User, WorkspaceRole,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Dates, ToSpan};

fn workspace_role_str(role: WorkspaceRole) -> &'static str {
    match role {
        WorkspaceRole::Viewer => "viewer",
        WorkspaceRole::Downloader => "downloader",
        WorkspaceRole::Uploader => "uploader",
        WorkspaceRole::Editor => "editor",
        WorkspaceRole::Manager => "manager",
        WorkspaceRole::Owner => "owner",
    }
}

fn parse_workspace_role(role: &str) -> laravel::Result<WorkspaceRole> {
    match role {
        "viewer" => Ok(WorkspaceRole::Viewer),
        "downloader" => Ok(WorkspaceRole::Downloader),
        "uploader" => Ok(WorkspaceRole::Uploader),
        "editor" => Ok(WorkspaceRole::Editor),
        "manager" => Ok(WorkspaceRole::Manager),
        "owner" => Ok(WorkspaceRole::Owner),
        _ => Err(laravel::abort_with(422, "Invalid workspace role.")),
    }
}

async fn record_activity(
    workspace_id: i64,
    actor_uid: u64,
    action: &str,
    summary: &str,
) -> laravel::Result<SharingWorkspaceActivity> {
    let clean_summary: String = summary.chars().take(255).collect();
    let activity = create!(SharingWorkspaceActivity {
        workspace_id,
        actor_user_id: actor_uid,
        action: action.to_owned(),
        summary: clean_summary,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let _ = crate::events::WorkspaceActivityCreated {
        workspace_id: activity.workspace_id,
        activity_id: activity.id,
        actor_user_id: activity.actor_user_id,
        action: activity.action.clone(),
        summary: activity.summary.clone(),
    }
    .dispatch()
    .await;
    Ok(activity)
}

async fn require_member_role(workspace_id: i64, actor: i64) -> laravel::Result<String> {
    db::query!("SELECT role FROM sharing_workspace_members WHERE workspace_id = {workspace_id} AND user_id = {actor}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Workspace not found."))
}

pub async fn create_workspace(
    user: &User,
    name: &str,
    description: Option<&str>,
    encrypted: bool,
) -> laravel::Result<WorkspaceSummary> {
    let owner = identity::owner(user)?;
    let clean_name = validate_workspace_name(name)?;
    let clean_desc = validate_workspace_description(description)?;
    if encrypted {
        identity::require_workspace_entitlement(owner, 1, true).await?;
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if encrypted {
            let active_dev = ProtectionDevice::query()
                .filter(
                    ProtectionDevice::user_id.eq(user.id) & ProtectionDevice::status.eq(ProtectionDeviceStatus::Active),
                )
                .exists()
                .await?;
            if !active_dev {
                return Err(laravel::abort_with(
                    422,
                    "Encrypted workspace requires a verified active sharing device.",
                ));
            }
        }

        let now = laravel::now().timestamp();
        let ws = create!(SharingWorkspace {
            owner_id: user.id,
            name: clean_name.clone(),
            description: clean_desc.clone(),
            encrypted,
            created_at: now,
            updated_at: now,
        })
        .await?;
        let ws_id = ws.id;

        db::query!(
            "INSERT INTO sharing_workspace_members(workspace_id, user_id, role, last_read_activity_id)
             VALUES({ws_id}, {owner}, 'owner', 0)"
        )
        .insert()
        .await?;

        let created_activity = record_activity(
            ws_id,
            user.id,
            "workspace.created",
            &format!("Created workspace {clean_name}"),
        )
        .await?;
        let latest = created_activity.id;
        db::query!(
            "UPDATE sharing_workspace_members SET last_read_activity_id = {latest}
             WHERE workspace_id = {ws_id} AND user_id = {owner}"
        )
        .update()
        .await?;

        Ok(WorkspaceSummary {
            id: ws_id.to_string(),
            name: clean_name,
            description: clean_desc,
            encrypted,
            role: "owner".to_owned(),
            unread_count: 0,
        })
    })
    .await
}

pub async fn list_workspaces(user: &User) -> laravel::Result<Vec<WorkspaceSummary>> {
    let actor = identity::owner(user)?;
    let rows = db::query!(
        "SELECT w.id, w.name, w.description, w.encrypted, m.role,
            (SELECT count(*)::bigint FROM sharing_workspace_activities a
             WHERE a.workspace_id = w.id AND a.id > m.last_read_activity_id AND a.actor_user_id <> {actor}) AS unread_count
         FROM sharing_workspaces w
         JOIN sharing_workspace_members m ON m.workspace_id = w.id AND m.user_id = {actor}
         ORDER BY w.id DESC"
    )
    .select()
    .await?;

    rows.iter()
        .map(|row| {
            Ok(WorkspaceSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                description: row.try_get("description")?,
                encrypted: row.try_get("encrypted")?,
                role: row.try_get("role")?,
                unread_count: row.try_get("unread_count")?,
            })
        })
        .collect()
}

pub async fn get_workspace(user: &User, workspace_id: i64) -> laravel::Result<WorkspaceDetail> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid workspace identifier."));
    }

    let head = db::query!(
        "SELECT w.id, w.name, w.description, w.encrypted, m.role,
            (SELECT count(*)::bigint FROM sharing_workspace_activities a
             WHERE a.workspace_id = w.id AND a.id > m.last_read_activity_id AND a.actor_user_id <> {actor}) AS unread_count
         FROM sharing_workspaces w
         JOIN sharing_workspace_members m ON m.workspace_id = w.id AND m.user_id = {actor}
         WHERE w.id = {workspace_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Workspace not found."))?;

    let member_rows = db::query!(
        "SELECT m.user_id, u.name, u.email, m.role
         FROM sharing_workspace_members m
         JOIN users u ON u.id = m.user_id
         WHERE m.workspace_id = {workspace_id}
         ORDER BY m.joined_at, m.user_id"
    )
    .select()
    .await?;
    let members = member_rows
        .iter()
        .map(|r| {
            Ok(WorkspaceMemberSummary {
                user_id: r.try_get::<i64>("user_id")?.to_string(),
                name: r.try_get("name")?,
                email: r.try_get("email")?,
                role: r.try_get("role")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let role: String = head.try_get("role")?;
    let invitations = if permits(&role, "manager") {
        SharingWorkspaceInvitation::query()
            .filter(SharingWorkspaceInvitation::workspace_id.eq(workspace_id))
            .order_by(SharingWorkspaceInvitation::id.desc())
            .get()
            .await?
            .into_iter()
            .map(|inv| WorkspaceInvitationSummary {
                id: inv.id.to_string(),
                email: inv.email,
                role: workspace_role_str(inv.role).to_owned(),
                state: inv.state,
                expires_at_unix: inv.expires_at.as_second().to_string(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let items = db::query!(
        "SELECT file_id, added_by_user_id, display_name
         FROM sharing_workspace_items
         WHERE workspace_id = {workspace_id}
         ORDER BY created_at DESC, file_id DESC"
    )
    .select()
    .await?
    .iter()
    .map(|r| {
        Ok(WorkspaceItemSummary {
            file_id: r.try_get::<i64>("file_id")?.to_string(),
            added_by_user_id: r.try_get::<i64>("added_by_user_id")?.to_string(),
            display_name: r.try_get("display_name")?,
        })
    })
    .collect::<laravel::Result<Vec<_>>>()?;

    let comments = SharingWorkspaceComment::query()
        .filter(SharingWorkspaceComment::workspace_id.eq(workspace_id))
        .order_by(SharingWorkspaceComment::id.desc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .map(|c| WorkspaceCommentSummary {
            id: c.id.to_string(),
            file_id: c.file_id.map(|v| v.to_string()),
            author_user_id: c.author_user_id.to_string(),
            body: c.body,
            created_at_unix: c.created_at.as_second().to_string(),
        })
        .collect();

    let activity = SharingWorkspaceActivity::query()
        .filter(SharingWorkspaceActivity::workspace_id.eq(workspace_id))
        .order_by(SharingWorkspaceActivity::id.desc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .map(|a| WorkspaceActivitySummary {
            id: a.id.to_string(),
            actor_user_id: a.actor_user_id.to_string(),
            action: a.action,
            summary: a.summary,
            created_at_unix: a.created_at.as_second().to_string(),
        })
        .collect();

    Ok(WorkspaceDetail {
        id: head.try_get::<i64>("id")?.to_string(),
        name: head.try_get("name")?,
        description: head.try_get("description")?,
        encrypted: head.try_get("encrypted")?,
        actor_id: actor.to_string(),
        role,
        unread_count: head.try_get("unread_count")?,
        members,
        invitations,
        items,
        comments,
        activity,
    })
}

pub async fn invite_member(
    user: &User,
    workspace_id: i64,
    email: &str,
    target_role: &str,
) -> laravel::Result<CreatedWorkspaceInvitation> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid workspace identifier."));
    }
    let clean_email = validate_email(email)?;
    let (token, token_hash) = generate_opaque_token()?;

    let created = db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        if !permits(&actor_role, "manager") || !can_assign_role(&actor_role, target_role) {
            return Err(laravel::abort_with(
                403,
                "Insufficient workspace role to invite member.",
            ));
        }
        if identity::billing_gates_enforced() {
            let ws_row =
                db::query!("SELECT owner_id, encrypted FROM sharing_workspaces WHERE id = {workspace_id} FOR UPDATE")
                    .select_one()
                    .await?
                    .ok_or_else(|| laravel::abort_with(404, "Workspace not found."))?;
            let ws_owner_id: i64 = ws_row.try_get("owner_id")?;
            let ws_encrypted: bool = ws_row.try_get("encrypted")?;
            let member_count = db::query!(
                "SELECT count(*)::bigint FROM sharing_workspace_members WHERE workspace_id = {workspace_id}"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            let pending_count = db::query!(
                "SELECT count(*)::bigint FROM sharing_workspace_invitations
                 WHERE workspace_id = {workspace_id} AND state = 'pending' AND expires_at > clock_timestamp()"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            let projected_seats =
                i32::try_from(member_count.saturating_add(pending_count).saturating_add(1)).unwrap_or(i32::MAX);
            identity::require_workspace_entitlement(ws_owner_id, projected_seats, ws_encrypted).await?;
        }
        let parsed_role = parse_workspace_role(target_role)?;
        let now = laravel::now();
        let inv = create!(SharingWorkspaceInvitation {
            workspace_id,
            invited_by_user_id: user.id,
            email: clean_email.clone(),
            role: parsed_role,
            token_hash,
            state: "pending".to_owned(),
            expires_at: now.plus(7.days()).timestamp(),
            created_at: now.timestamp(),
        })
        .await?;

        record_activity(
            workspace_id,
            user.id,
            "member.invited",
            &format!("Invited {clean_email} as {target_role}"),
        )
        .await?;

        Ok(CreatedWorkspaceInvitation {
            invitation: WorkspaceInvitationSummary {
                id: inv.id.to_string(),
                email: clean_email.clone(),
                role: target_role.to_owned(),
                state: inv.state,
                expires_at_unix: inv.expires_at.as_second().to_string(),
            },
            token,
        })
    })
    .await?;

    if let Ok(Some(recipient)) = User::query()
        .filter(db::raw!("lower(email) = {clean_email}"))
        .first()
        .await
    {
        let workspace_name = SharingWorkspace::find(workspace_id)
            .await
            .ok()
            .flatten()
            .map(|ws| ws.name)
            .unwrap_or_else(|| format!("Workspace #{workspace_id}"));
        if let Err(error) = laravel::notification::to(&recipient)
            .queue(crate::notifications::SharingAlertNotification {
                workspace_id,
                workspace_name,
                role: target_role.to_owned(),
                invited_by_name: user.name.clone(),
            })
            .await
        {
            tracing::warn!(
                workspace_id,
                recipient_id = recipient.id,
                error = %error,
                "Failed to queue workspace invitation notification"
            );
        }
    }

    Ok(created)
}

pub async fn accept_invitation(user: &User, token: &str) -> laravel::Result<WorkspaceSummary> {
    let actor = identity::owner(user)?;
    let token_hash = hash_opaque_token(token)?;

    db::transaction(async |_| {
        let account = User::find(user.id)
            .await?
            .ok_or_else(|| laravel::abort_with(401, "Account unavailable."))?;
        if account.email_verified_at.is_none() {
            return Err(laravel::abort_with(
                422,
                "Verify your email before accepting invitations.",
            ));
        }
        let actor_email = account.email.trim().to_ascii_lowercase();

        let inv = db::query!(
            "SELECT id, workspace_id, lower(trim(email)) AS email, role, state,
                (expires_at <= clock_timestamp()) AS expired
             FROM sharing_workspace_invitations
             WHERE token_hash = {token_hash}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Workspace invitation not found."))?;

        let state: String = inv.try_get("state")?;
        if state != "pending" || inv.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(410, "Workspace invitation is no longer active."));
        }
        let inv_email: String = inv.try_get("email")?;
        if inv_email != actor_email {
            return Err(laravel::abort_with(403, "Invitation belongs to another account email."));
        }

        let inv_id: i64 = inv.try_get("id")?;
        let workspace_id: i64 = inv.try_get("workspace_id")?;
        let role: String = inv.try_get("role")?;

        db::query!("UPDATE sharing_workspace_invitations SET state = 'accepted' WHERE id = {inv_id}")
            .update()
            .await?;

        db::query!(
            "INSERT INTO sharing_workspace_members(workspace_id, user_id, role, last_read_activity_id)
             VALUES({workspace_id}, {actor}, {role}, 0)
             ON CONFLICT (workspace_id, user_id) DO NOTHING"
        )
        .insert()
        .await?;

        record_activity(
            workspace_id,
            user.id,
            "member.joined",
            &format!("Joined workspace as {role}"),
        )
        .await?;

        let ws = SharingWorkspace::find(workspace_id)
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Workspace not found."))?;

        Ok(WorkspaceSummary {
            id: workspace_id.to_string(),
            name: ws.name,
            description: ws.description,
            encrypted: ws.encrypted,
            role,
            unread_count: 0,
        })
    })
    .await
}

pub async fn revoke_invitation(user: &User, workspace_id: i64, invitation_id: i64) -> laravel::Result<()> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 || invitation_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }

    db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        if !permits(&actor_role, "manager") {
            return Err(laravel::abort_with(403, "Insufficient role to revoke invitation."));
        }
        let mut inv = SharingWorkspaceInvitation::query()
            .filter(
                SharingWorkspaceInvitation::workspace_id.eq(workspace_id)
                    & SharingWorkspaceInvitation::id.eq(invitation_id)
                    & SharingWorkspaceInvitation::state.eq("pending"),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Pending invitation not found."))?;
        update!(inv {
            state: "revoked".to_owned(),
        })
        .await?;
        record_activity(
            workspace_id,
            user.id,
            "invitation.revoked",
            "Revoked workspace invitation",
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn update_member_role(
    user: &User,
    workspace_id: i64,
    member_id: i64,
    next_role: &str,
) -> laravel::Result<()> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 || member_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }

    db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        let target_role = db::query!(
            "SELECT role FROM sharing_workspace_members WHERE workspace_id = {workspace_id} AND user_id = {member_id} FOR UPDATE"
        )
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Workspace member not found."))?;

        if !can_manage_member(actor, &actor_role, member_id, &target_role) || !can_assign_role(&actor_role, next_role)
        {
            return Err(laravel::abort_with(403, "Cannot assign requested role."));
        }

        db::query!(
            "UPDATE sharing_workspace_members SET role = {next_role} WHERE workspace_id = {workspace_id} AND user_id = {member_id}"
        )
        .update()
        .await?;

        record_activity(
            workspace_id,
            user.id,
            "member.role_updated",
            &format!("Updated member {member_id} role to {next_role}"),
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn remove_member(user: &User, workspace_id: i64, member_id: i64) -> laravel::Result<()> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 || member_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }

    db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        let target_role = db::query!(
            "SELECT role FROM sharing_workspace_members WHERE workspace_id = {workspace_id} AND user_id = {member_id} FOR UPDATE"
        )
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Workspace member not found."))?;

        if !can_manage_member(actor, &actor_role, member_id, &target_role) {
            return Err(laravel::abort_with(403, "Cannot remove this workspace member."));
        }

        db::query!("DELETE FROM sharing_workspace_members WHERE workspace_id = {workspace_id} AND user_id = {member_id}")
            .delete()
            .await?;

        record_activity(
            workspace_id,
            user.id,
            "member.removed",
            &format!("Removed member {member_id}"),
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn attach_workspace_file(
    user: &User,
    workspace_id: i64,
    file_id: i64,
) -> laravel::Result<WorkspaceItemSummary> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 || file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }

    db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        if !permits(&actor_role, "uploader") {
            return Err(laravel::abort_with(403, "Uploader role required to attach files."));
        }

        let ws_encrypted = SharingWorkspace::find(workspace_id).await?.is_some_and(|w| w.encrypted);
        if ws_encrypted {
            let has_device = ProtectionDevice::query()
                .filter(
                    ProtectionDevice::user_id.eq(user.id) & ProtectionDevice::status.eq(ProtectionDeviceStatus::Active),
                )
                .exists()
                .await?;
            if !has_device {
                return Err(laravel::abort_with(
                    403,
                    "Encrypted workspace requires an active verified sharing device.",
                ));
            }
        }

        let file = File::query()
            .filter(File::user_id.eq(user.id) & File::id.eq(file_id) & File::deleted_at.is_null())
            .first()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Owned file not found."))?;
        let file_name = file.name;

        db::query!(
            "INSERT INTO sharing_workspace_items(workspace_id, file_id, added_by_user_id, display_name)
             VALUES({workspace_id}, {file_id}, {actor}, {file_name})
             ON CONFLICT (workspace_id, file_id) DO NOTHING"
        )
        .insert()
        .await?;

        record_activity(workspace_id, user.id, "file.attached", &format!("Added {file_name}")).await?;

        Ok(WorkspaceItemSummary {
            file_id: file_id.to_string(),
            added_by_user_id: actor.to_string(),
            display_name: file_name,
        })
    })
    .await
}

pub async fn edit_workspace_file(
    user: &User,
    workspace_id: i64,
    file_id: i64,
    display_name: &str,
) -> laravel::Result<WorkspaceItemSummary> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 || file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let clean_name = validate_copied_name(display_name)?;

    db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        if !permits(&actor_role, "editor") {
            return Err(laravel::abort_with(
                403,
                "Editor role required to rename workspace files.",
            ));
        }

        let row = db::query!(
            "UPDATE sharing_workspace_items
             SET display_name = {clean_name}, updated_at = clock_timestamp()
             WHERE workspace_id = {workspace_id} AND file_id = {file_id}
             RETURNING added_by_user_id"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Workspace file not found."))?;

        record_activity(
            workspace_id,
            user.id,
            "file.edited",
            &format!("Renamed workspace item to {clean_name}"),
        )
        .await?;

        Ok(WorkspaceItemSummary {
            file_id: file_id.to_string(),
            added_by_user_id: row.try_get::<i64>("added_by_user_id")?.to_string(),
            display_name: clean_name,
        })
    })
    .await
}

pub async fn post_comment(
    user: &User,
    workspace_id: i64,
    file_id: Option<i64>,
    body: &str,
) -> laravel::Result<WorkspaceCommentSummary> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 || file_id.is_some_and(|f| f <= 0) {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let clean_body = validate_comment_body(body)?;

    db::transaction(async |_| {
        let _role = require_member_role(workspace_id, actor).await?;

        let comment = create!(SharingWorkspaceComment {
            workspace_id,
            file_id,
            author_user_id: user.id,
            body: clean_body.clone(),
            created_at: laravel::now().timestamp(),
        })
        .await?;

        record_activity(workspace_id, user.id, "comment.created", "Posted a workspace comment").await?;

        Ok(WorkspaceCommentSummary {
            id: comment.id.to_string(),
            file_id: file_id.map(|v| v.to_string()),
            author_user_id: actor.to_string(),
            body: clean_body,
            created_at_unix: comment.created_at.as_second().to_string(),
        })
    })
    .await
}

pub async fn mark_workspace_read(user: &User, workspace_id: i64) -> laravel::Result<i64> {
    let actor = identity::owner(user)?;
    if workspace_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid workspace identifier."));
    }

    db::transaction(async |_| {
        let _role = require_member_role(workspace_id, actor).await?;
        let latest = SharingWorkspaceActivity::query()
            .filter(SharingWorkspaceActivity::workspace_id.eq(workspace_id))
            .order_by(SharingWorkspaceActivity::id.desc())
            .first()
            .await?
            .map_or(0, |a| a.id);

        db::query!(
            "UPDATE sharing_workspace_members
             SET last_read_activity_id = {latest}
             WHERE workspace_id = {workspace_id} AND user_id = {actor}"
        )
        .update()
        .await?;

        Ok(latest)
    })
    .await
}

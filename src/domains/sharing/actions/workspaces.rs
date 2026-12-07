//! Collaborative workspaces, role hierarchy, invitations, delegated files, comments, activity, and unread tracking.
use crate::domains::sharing::dto::links::{generate_opaque_token, hash_opaque_token, validate_copied_name};
use crate::domains::sharing::dto::workspaces::{
    CreatedWorkspaceInvitation, WorkspaceActivitySummary, WorkspaceCommentSummary, WorkspaceDetail,
    WorkspaceInvitationSummary, WorkspaceItemSummary, WorkspaceMemberSummary, WorkspaceSummary, can_assign_role,
    can_manage_member, permits, validate_comment_body, validate_email, validate_workspace_description,
    validate_workspace_name,
};
use crate::domains::{catalog, identity};
use crate::models::User;
use laravel::db;

async fn record_activity(workspace_id: i64, actor_id: i64, action: &str, summary: &str) -> laravel::Result<()> {
    let clean_summary: String = summary.chars().take(255).collect();
    db::query!(
        "INSERT INTO sharing_workspace_activities(workspace_id, actor_user_id, action, summary)
         VALUES({workspace_id}, {actor_id}, {action}, {clean_summary})"
    )
    .insert()
    .await?;
    Ok(())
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

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if encrypted {
            let active_dev =
                db::query!("SELECT 1 FROM protection_devices WHERE user_id = {owner} AND status = 'active' LIMIT 1")
                    .scalar::<i32>()
                    .await?
                    .is_some();
            if !active_dev {
                return Err(laravel::abort_with(
                    422,
                    "Encrypted workspace requires a verified active sharing device.",
                ));
            }
        }

        let ws_id = db::query!(
            "INSERT INTO sharing_workspaces(owner_id, name, description, encrypted)
             VALUES({owner}, {clean_name}, {clean_desc}, {encrypted})
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create workspace."))?
        .try_get::<i64>("id")?;

        db::query!(
            "INSERT INTO sharing_workspace_members(workspace_id, user_id, role, last_read_activity_id)
             VALUES({ws_id}, {owner}, 'owner', 0)"
        )
        .insert()
        .await?;

        record_activity(
            ws_id,
            owner,
            "workspace.created",
            &format!("Created workspace {clean_name}"),
        )
        .await?;
        let latest =
            db::query!("SELECT COALESCE(max(id), 0) FROM sharing_workspace_activities WHERE workspace_id = {ws_id}")
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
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
        db::query!(
            "SELECT id, email, role, state, floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix
             FROM sharing_workspace_invitations
             WHERE workspace_id = {workspace_id}
             ORDER BY id DESC"
        )
        .select()
        .await?
        .iter()
        .map(|r| {
            Ok(WorkspaceInvitationSummary {
                id: r.try_get::<i64>("id")?.to_string(),
                email: r.try_get("email")?,
                role: r.try_get("role")?,
                state: r.try_get("state")?,
                expires_at_unix: r.try_get("expires_at_unix")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?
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

    let comments = db::query!(
        "SELECT id, file_id, author_user_id, body,
            floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix
         FROM sharing_workspace_comments
         WHERE workspace_id = {workspace_id}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?
    .iter()
    .map(|r| {
        Ok(WorkspaceCommentSummary {
            id: r.try_get::<i64>("id")?.to_string(),
            file_id: r.try_get::<Option<i64>>("file_id")?.map(|v| v.to_string()),
            author_user_id: r.try_get::<i64>("author_user_id")?.to_string(),
            body: r.try_get("body")?,
            created_at_unix: r.try_get("created_at_unix")?,
        })
    })
    .collect::<laravel::Result<Vec<_>>>()?;

    let activity = db::query!(
        "SELECT id, actor_user_id, action, summary,
            floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix
         FROM sharing_workspace_activities
         WHERE workspace_id = {workspace_id}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?
    .iter()
    .map(|r| {
        Ok(WorkspaceActivitySummary {
            id: r.try_get::<i64>("id")?.to_string(),
            actor_user_id: r.try_get::<i64>("actor_user_id")?.to_string(),
            action: r.try_get("action")?,
            summary: r.try_get("summary")?,
            created_at_unix: r.try_get("created_at_unix")?,
        })
    })
    .collect::<laravel::Result<Vec<_>>>()?;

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

    db::transaction(async |_| {
        let actor_role = require_member_role(workspace_id, actor).await?;
        if !permits(&actor_role, "manager") || !can_assign_role(&actor_role, target_role) {
            return Err(laravel::abort_with(403, "Insufficient workspace role to invite member."));
        }

        let inv_row = db::query!(
            "INSERT INTO sharing_workspace_invitations(workspace_id, invited_by_user_id, email, role, token_hash, expires_at)
             VALUES({workspace_id}, {actor}, {clean_email}, {target_role}, {token_hash}, clock_timestamp() + interval '7 days')
             RETURNING id, floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create workspace invitation."))?;

        record_activity(
            workspace_id,
            actor,
            "member.invited",
            &format!("Invited {clean_email} as {target_role}"),
        )
        .await?;

        Ok(CreatedWorkspaceInvitation {
            invitation: WorkspaceInvitationSummary {
                id: inv_row.try_get::<i64>("id")?.to_string(),
                email: clean_email,
                role: target_role.to_owned(),
                state: "pending".to_owned(),
                expires_at_unix: inv_row.try_get("expires_at_unix")?,
            },
            token,
        })
    })
    .await
}

pub async fn accept_invitation(user: &User, token: &str) -> laravel::Result<WorkspaceSummary> {
    let actor = identity::owner(user)?;
    let token_hash = hash_opaque_token(token)?;

    db::transaction(async |_| {
        let user_row = db::query!("SELECT lower(trim(email)) AS email, (email_verified_at IS NOT NULL) AS verified FROM users WHERE id = {actor}")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(401, "Account unavailable."))?;
        if !user_row.try_get::<bool>("verified")? {
            return Err(laravel::abort_with(422, "Verify your email before accepting invitations."));
        }
        let actor_email: String = user_row.try_get("email")?;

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

        db::query!(
            "UPDATE sharing_workspace_invitations SET state = 'accepted' WHERE id = {inv_id}"
        )
        .update()
        .await?;

        db::query!(
            "INSERT INTO sharing_workspace_members(workspace_id, user_id, role, last_read_activity_id)
             VALUES({workspace_id}, {actor}, {role}, 0)
             ON CONFLICT (workspace_id, user_id) DO NOTHING"
        )
        .insert()
        .await?;

        record_activity(workspace_id, actor, "member.joined", &format!("Joined workspace as {role}")).await?;

        let ws = db::query!("SELECT name, description, encrypted FROM sharing_workspaces WHERE id = {workspace_id}")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Workspace not found."))?;

        Ok(WorkspaceSummary {
            id: workspace_id.to_string(),
            name: ws.try_get("name")?,
            description: ws.try_get("description")?,
            encrypted: ws.try_get("encrypted")?,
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
        let affected = db::query!(
            "UPDATE sharing_workspace_invitations
             SET state = 'revoked'
             WHERE workspace_id = {workspace_id} AND id = {invitation_id} AND state = 'pending'"
        )
        .update()
        .await?;
        if affected == 0 {
            return Err(laravel::abort_with(404, "Pending invitation not found."));
        }
        record_activity(
            workspace_id,
            actor,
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
            actor,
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
            actor,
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

        let ws_encrypted = db::query!("SELECT encrypted FROM sharing_workspaces WHERE id = {workspace_id}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if ws_encrypted {
            let has_device =
                db::query!("SELECT 1 FROM protection_devices WHERE user_id = {actor} AND status = 'active' LIMIT 1")
                    .scalar::<i32>()
                    .await?
                    .is_some();
            if !has_device {
                return Err(laravel::abort_with(
                    403,
                    "Encrypted workspace requires an active verified sharing device.",
                ));
            }
        }

        let file_name =
            db::query!("SELECT name FROM files WHERE user_id = {actor} AND id = {file_id} AND deleted_at IS NULL")
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort_with(404, "Owned file not found."))?;

        db::query!(
            "INSERT INTO sharing_workspace_items(workspace_id, file_id, added_by_user_id, display_name)
             VALUES({workspace_id}, {file_id}, {actor}, {file_name})
             ON CONFLICT (workspace_id, file_id) DO NOTHING"
        )
        .insert()
        .await?;

        record_activity(workspace_id, actor, "file.attached", &format!("Added {file_name}")).await?;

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
            actor,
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

        let row = db::query!(
            "INSERT INTO sharing_workspace_comments(workspace_id, file_id, author_user_id, body)
             VALUES({workspace_id}, {file_id}, {actor}, {clean_body})
             RETURNING id, floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to save comment."))?;

        record_activity(workspace_id, actor, "comment.created", "Posted a workspace comment").await?;

        Ok(WorkspaceCommentSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            file_id: file_id.map(|v| v.to_string()),
            author_user_id: actor.to_string(),
            body: clean_body,
            created_at_unix: row.try_get("created_at_unix")?,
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
        let latest = db::query!(
            "SELECT COALESCE(max(id), 0) FROM sharing_workspace_activities WHERE workspace_id = {workspace_id}"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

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

//! Private supergroup Managed Telegram Drives with creator proof, explicit
//! family/workspace grants, owner/manager authorization, generation fencing,
//! terminal revocation, and configurable Telegram deletion policy.
//! Never exposes administrator session IDs, service owners, or raw peer IDs.
use super::managed_uploads;
use crate::{
    domains::{
        catalog, identity,
        telegram::dto::managed_groups::{
            GroupChallengeStatus, GroupProof, ManagedGroupDriveSummary, ManagedGroupGrantSummary, ManagedGroupOverview,
            StartedGroupChallenge,
        },
    },
    models::User,
};
use laravel::db;
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};

const CHALLENGE_TTL_MINUTES: i64 = 15;

fn digest(raw_hex: &str) -> String {
    let bytes = Sha256::digest(raw_hex.as_bytes());
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn new_code() -> laravel::Result<String> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::abort_with(500, "Could not create a group verification code."))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn normalize_code_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("ROXI-GRP-")
        .or_else(|| trimmed.strip_prefix("roxi-grp-"))
        .unwrap_or(trimmed);
    if stripped.len() == 32 && stripped.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(stripped.to_ascii_lowercase())
    } else {
        None
    }
}

fn sanitize_title(raw: &str, chat_id: i64) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return format!("Group {chat_id}");
    }
    trimmed.chars().take(255).collect()
}

fn validate_deletion_policy(raw: &str) -> laravel::Result<&'static str> {
    match raw.trim() {
        "retain_telegram" => Ok("retain_telegram"),
        "delete_telegram" => Ok("delete_telegram"),
        _ => Err(laravel::abort_with(422, "Invalid Group Drive deletion policy.")),
    }
}

fn validate_scope(raw: &str) -> laravel::Result<&'static str> {
    match raw.trim() {
        "family" => Ok("family"),
        "workspace" => Ok("workspace"),
        _ => Err(laravel::abort_with(422, "Invalid Group Drive access scope.")),
    }
}

fn validate_role(raw: &str) -> laravel::Result<&'static str> {
    match raw.trim() {
        "viewer" => Ok("viewer"),
        "uploader" => Ok("uploader"),
        "manager" => Ok("manager"),
        _ => Err(laravel::abort_with(422, "Invalid Group Drive access role.")),
    }
}

async fn require_verified(actor: &User) -> laravel::Result<i64> {
    let user_id = super::connections::require_verified_owner(actor).await?;
    let active = db::query!("SELECT suspended_at IS NULL FROM users WHERE id={user_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !active {
        return Err(laravel::abort_with(403, "This account is suspended."));
    }
    Ok(user_id)
}

pub(crate) async fn count_user_group_drives(owner: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT count(*)::bigint
         FROM managed_telegram_drives
         WHERE user_id={owner} AND destination_kind='group' AND state IN ('active','permission_lost')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

async fn require_workspace_manager(actor_id: i64, workspace_id: i64) -> laravel::Result<()> {
    let row = db::query!(
        "SELECT w.owner_id,
                (SELECT m.role FROM sharing_workspace_members m WHERE m.workspace_id=w.id AND m.user_id={actor_id}) AS member_role
         FROM sharing_workspaces w
         WHERE w.id={workspace_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Workspace not found."))?;
    let owner_id: i64 = row.try_get("owner_id")?;
    let member_role: Option<String> = row.try_get("member_role")?;
    if owner_id == actor_id || matches!(member_role.as_deref(), Some("manager" | "owner")) {
        Ok(())
    } else {
        Err(laravel::abort_with(
            403,
            "Only workspace owners or managers can link or grant a Group Drive.",
        ))
    }
}

fn map_grant(row: &db::Row, actor_id: i64) -> laravel::Result<ManagedGroupGrantSummary> {
    let grantee_id: i64 = row.try_get("grantee_user_id")?;
    Ok(ManagedGroupGrantSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        drive_id: row.try_get::<i64>("drive_id")?.to_string(),
        grantee_email: row.try_get("grantee_email")?,
        grantee_name: row.try_get("grantee_name")?,
        scope: row.try_get("scope")?,
        workspace_id: row.try_get::<Option<i64>>("workspace_id")?.map(|id| id.to_string()),
        workspace_name: row.try_get("workspace_name")?,
        role: row.try_get("role")?,
        state: row.try_get("state")?,
        is_self: grantee_id == actor_id,
        created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
    })
}

async fn load_drive_grants(
    drive_id: i64,
    actor_id: i64,
    show_all: bool,
) -> laravel::Result<Vec<ManagedGroupGrantSummary>> {
    let rows = if show_all {
        db::query!(
            "SELECT g.id, g.drive_id, g.grantee_user_id, u.email AS grantee_email, u.name AS grantee_name,
                    g.scope, g.workspace_id, w.name AS workspace_name, g.role, g.state,
                    floor(extract(epoch FROM g.created_at))::bigint AS created_at_unix
             FROM managed_telegram_group_grants g
             JOIN users u ON u.id=g.grantee_user_id
             LEFT JOIN sharing_workspaces w ON w.id=g.workspace_id
             WHERE g.drive_id={drive_id} AND g.state='active'
             ORDER BY g.id DESC
             LIMIT 100"
        )
        .select()
        .await?
    } else {
        db::query!(
            "SELECT g.id, g.drive_id, g.grantee_user_id, u.email AS grantee_email, u.name AS grantee_name,
                    g.scope, g.workspace_id, w.name AS workspace_name, g.role, g.state,
                    floor(extract(epoch FROM g.created_at))::bigint AS created_at_unix
             FROM managed_telegram_group_grants g
             JOIN users u ON u.id=g.grantee_user_id
             LEFT JOIN sharing_workspaces w ON w.id=g.workspace_id
             WHERE g.drive_id={drive_id} AND g.state='active' AND g.grantee_user_id={actor_id}
             ORDER BY g.id DESC
             LIMIT 1"
        )
        .select()
        .await?
    };
    rows.iter().map(|r| map_grant(r, actor_id)).collect()
}

fn map_drive(
    row: &db::Row,
    access_role: &str,
    transfers_enabled: bool,
    grants: Vec<ManagedGroupGrantSummary>,
) -> laravel::Result<ManagedGroupDriveSummary> {
    let state: String = row.try_get("state")?;
    let active_for_transfer = transfers_enabled && state == "active";
    let can_write = active_for_transfer && matches!(access_role, "owner" | "manager" | "uploader");
    Ok(ManagedGroupDriveSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        label: row.try_get("label")?,
        destination_chat_id: row.try_get::<i64>("destination_chat_id")?.to_string(),
        destination_title: row.try_get("destination_title")?,
        state,
        deletion_policy: row.try_get("deletion_policy")?,
        workspace_id: row.try_get::<Option<i64>>("workspace_id")?.map(|id| id.to_string()),
        workspace_name: row.try_get("workspace_name")?,
        access_role: access_role.to_owned(),
        permission_loss_reason: row.try_get("permission_loss_reason")?,
        recovery_requested: row.try_get("recovery_requested")?,
        rights_verified_at_unix: row
            .try_get::<Option<i64>>("rights_verified_at_unix")?
            .map(|ts| ts.to_string()),
        quota_mib: row.try_get("quota_mib")?,
        max_file_mib: row.try_get("max_file_mib")?,
        used_bytes: row.try_get::<i64>("used_bytes")?.to_string(),
        transfers_enabled: active_for_transfer,
        can_write,
        grants,
    })
}

async fn load_drive_summary_for_owner(drive_id: i64, owner_id: i64) -> laravel::Result<ManagedGroupDriveSummary> {
    let row = db::query!(
        "SELECT d.id, d.label, d.destination_chat_id, d.destination_title, d.state,
                d.deletion_policy, d.workspace_id, w.name AS workspace_name,
                d.permission_loss_reason, (d.recovery_requested_at IS NOT NULL) AS recovery_requested,
                floor(extract(epoch FROM d.rights_verified_at))::bigint AS rights_verified_at_unix,
                GREATEST(1, LEAST(d.quota_bytes, a.quota_mib * 1048576) / 1048576)::bigint AS quota_mib,
                GREATEST(1, LEAST(d.max_file_bytes, a.max_file_mib * 1048576) / 1048576)::bigint AS max_file_mib,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN managed_telegram_uploads u ON u.transfer_id=q.transfer_id
                    WHERE u.drive_id=d.id
                ), 0)::bigint AS used_bytes
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
         LEFT JOIN sharing_workspaces w ON w.id=d.workspace_id
         WHERE d.id={drive_id} AND d.user_id={owner_id} AND d.destination_kind='group'"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let id_str = drive_id.to_string();
    let can_transfer = managed_uploads::available_drives(owner_id)
        .await?
        .iter()
        .any(|d| d.id == id_str);
    let grants = load_drive_grants(drive_id, owner_id, true).await?;
    map_drive(&row, "owner", can_transfer, grants)
}

pub async fn expire_pending_challenges() -> laravel::Result<()> {
    db::query!(
        "WITH due AS (
            SELECT id FROM managed_telegram_group_challenges
            WHERE state IN ('issued','observed') AND expires_at <= now()
            ORDER BY expires_at, id LIMIT 500 FOR UPDATE SKIP LOCKED
         )
         UPDATE managed_telegram_group_challenges c
         SET state='expired', updated_at=clock_timestamp()
         FROM due WHERE c.id=due.id"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn status(actor: &User) -> laravel::Result<ManagedGroupOverview> {
    let user_id = require_verified(actor).await?;
    let pairing_row = db::query!(
        "SELECT a.allow_group_drives, a.username, a.state AS account_state,
                (a.username_verified_at > clock_timestamp() - interval '15 minutes') AS username_verified,
                (s.state='authorized' AND s.kind='personal' AND NOT s.shared_enabled
                 AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
                 AND s.dc_migration_required_at IS NULL AND s.verified_home_dc IS NOT NULL
                 AND s.telegram_account_id=a.telegram_account_id
                 AND adm.user_id IS NOT NULL AND adm_user.email_verified_at IS NOT NULL
                 AND adm_user.suspended_at IS NULL) AS service_healthy
         FROM managed_telegram_drives qd
         JOIN managed_telegram_pairings p ON p.id=qd.pairing_id AND p.user_id=qd.user_id
         JOIN managed_telegram_accounts a ON a.id=qd.managed_account_id AND a.session_id=qd.service_session_id
         JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
         LEFT JOIN account_administrators adm ON adm.user_id=a.owner_user_id
         LEFT JOIN users adm_user ON adm_user.id=adm.user_id
         WHERE qd.user_id={user_id} AND qd.destination_kind='direct_user'
           AND qd.state='active' AND p.state='paired'
         LIMIT 1"
    )
    .select_one()
    .await?;

    let (paired, group_drives_allowed, service_username) = if let Some(row) = pairing_row {
        let allowed = row.try_get::<bool>("allow_group_drives")?
            && row.try_get::<String>("account_state")? == "pairing"
            && row.try_get::<Option<bool>>("username_verified")?.unwrap_or(false)
            && row.try_get::<Option<bool>>("service_healthy")?.unwrap_or(false);
        (true, allowed, Some(row.try_get::<String>("username")?))
    } else {
        (false, false, None)
    };

    let challenge_row = db::query!(
        "SELECT id, label, deletion_policy, workspace_id,
                CASE WHEN state IN ('issued','observed') AND expires_at <= clock_timestamp()
                     THEN 'expired' ELSE state END AS state,
                group_chat_id, group_title, owner_verified, service_rights_verified, group_private_verified
         FROM managed_telegram_group_challenges
         WHERE user_id={user_id}
         ORDER BY created_at DESC, id DESC LIMIT 1"
    )
    .select_one()
    .await?;
    let active_challenge = challenge_row
        .map(|row| -> laravel::Result<Option<GroupChallengeStatus>> {
            let state: String = row.try_get("state")?;
            if !matches!(state.as_str(), "issued" | "observed" | "expired") {
                return Ok(None);
            }
            Ok(Some(GroupChallengeStatus {
                id: row.try_get::<i64>("id")?.to_string(),
                label: row.try_get("label")?,
                deletion_policy: row.try_get("deletion_policy")?,
                workspace_id: row.try_get::<Option<i64>>("workspace_id")?.map(|id| id.to_string()),
                state,
                group_chat_id: row.try_get::<Option<i64>>("group_chat_id")?.map(|id| id.to_string()),
                group_title: row.try_get("group_title")?,
                owner_verified: row.try_get("owner_verified")?,
                service_rights_verified: row.try_get("service_rights_verified")?,
                group_private_verified: row.try_get("group_private_verified")?,
            }))
        })
        .transpose()?
        .flatten();

    let enabled_ids: std::collections::HashSet<String> = managed_uploads::available_drives(user_id)
        .await?
        .into_iter()
        .map(|d| d.id)
        .collect();

    let owned_rows = db::query!(
        "SELECT d.id, d.label, d.destination_chat_id, d.destination_title, d.state,
                d.deletion_policy, d.workspace_id, w.name AS workspace_name,
                d.permission_loss_reason, (d.recovery_requested_at IS NOT NULL) AS recovery_requested,
                floor(extract(epoch FROM d.rights_verified_at))::bigint AS rights_verified_at_unix,
                GREATEST(1, LEAST(d.quota_bytes, a.quota_mib * 1048576) / 1048576)::bigint AS quota_mib,
                GREATEST(1, LEAST(d.max_file_bytes, a.max_file_mib * 1048576) / 1048576)::bigint AS max_file_mib,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN managed_telegram_uploads u ON u.transfer_id=q.transfer_id
                    WHERE u.drive_id=d.id
                ), 0)::bigint AS used_bytes
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
         LEFT JOIN sharing_workspaces w ON w.id=d.workspace_id
         WHERE d.user_id={user_id} AND d.destination_kind='group'
         ORDER BY (d.state='revoked') ASC, d.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut owned_drives = Vec::with_capacity(owned_rows.len());
    for row in &owned_rows {
        let drive_id: i64 = row.try_get("id")?;
        let can_transfer = enabled_ids.contains(&drive_id.to_string());
        let grants = load_drive_grants(drive_id, user_id, true).await?;
        owned_drives.push(map_drive(row, "owner", can_transfer, grants)?);
    }

    let shared_rows = db::query!(
        "SELECT d.id, d.label, d.destination_chat_id, d.destination_title, d.state,
                d.deletion_policy, d.workspace_id, w.name AS workspace_name,
                d.permission_loss_reason, (d.recovery_requested_at IS NOT NULL) AS recovery_requested,
                floor(extract(epoch FROM d.rights_verified_at))::bigint AS rights_verified_at_unix,
                GREATEST(1, LEAST(d.quota_bytes, a.quota_mib * 1048576) / 1048576)::bigint AS quota_mib,
                GREATEST(1, LEAST(d.max_file_bytes, a.max_file_mib * 1048576) / 1048576)::bigint AS max_file_mib,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN managed_telegram_uploads u ON u.transfer_id=q.transfer_id
                    WHERE u.drive_id=d.id
                ), 0)::bigint AS used_bytes,
                g.role AS access_role
         FROM managed_telegram_group_grants g
         JOIN managed_telegram_drives d ON d.id=g.drive_id AND d.user_id=g.owner_user_id
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
         LEFT JOIN sharing_workspaces w ON w.id=d.workspace_id
         WHERE g.grantee_user_id={user_id} AND g.state='active'
           AND d.destination_kind='group' AND d.state IN ('active','permission_lost')
           AND (g.scope='family' OR EXISTS(
               SELECT 1 FROM sharing_workspace_members wm
               WHERE wm.workspace_id=g.workspace_id AND wm.user_id={user_id}
           ))
         ORDER BY d.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut shared_drives = Vec::with_capacity(shared_rows.len());
    for row in &shared_rows {
        let drive_id: i64 = row.try_get("id")?;
        let access_role: String = row.try_get("access_role")?;
        let can_transfer = enabled_ids.contains(&drive_id.to_string());
        let grants = load_drive_grants(drive_id, user_id, access_role == "manager").await?;
        shared_drives.push(map_drive(row, &access_role, can_transfer, grants)?);
    }

    Ok(ManagedGroupOverview {
        paired,
        group_drives_allowed,
        service_username,
        active_challenge,
        owned_drives,
        shared_drives,
    })
}

pub async fn start_challenge(
    actor: &User,
    label: &str,
    deletion_policy: Option<&str>,
    workspace_id: Option<i64>,
) -> laravel::Result<StartedGroupChallenge> {
    let user_id = require_verified(actor).await?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 120 {
        return Err(laravel::abort_with(422, "Invalid Private Group Drive name."));
    }
    let policy = validate_deletion_policy(deletion_policy.unwrap_or("retain_telegram"))?;
    if let Some(ws_id) = workspace_id {
        if ws_id <= 0 {
            return Err(laravel::abort_with(422, "Invalid workspace identifier."));
        }
        require_workspace_manager(user_id, ws_id).await?;
    }

    let code_hex = new_code()?;
    let code_digest = digest(&code_hex);
    let row = db::transaction(async |_| {
        catalog::lock_owner(user_id).await?;
        let quick = db::query!(
            "SELECT p.id AS pairing_id, a.id AS account_id, a.session_id, p.peer_id,
                    a.username, a.quota_mib, a.max_file_mib, a.state AS account_state,
                    a.allow_group_drives,
                    COALESCE(a.username_verified_at > clock_timestamp() - interval '15 minutes', FALSE) AS username_verified,
                    COALESCE(s.state='authorized' AND s.kind='personal' AND NOT s.shared_enabled
                     AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
                     AND s.dc_migration_required_at IS NULL AND s.verified_home_dc IS NOT NULL
                     AND s.telegram_account_id=a.telegram_account_id
                     AND admin_user.email_verified_at IS NOT NULL AND admin_user.suspended_at IS NULL, FALSE) AS healthy
             FROM managed_telegram_drives qd
             JOIN managed_telegram_pairings p ON p.id=qd.pairing_id AND p.user_id=qd.user_id
             JOIN managed_telegram_accounts a ON a.id=qd.managed_account_id AND a.session_id=qd.service_session_id
             JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
             JOIN account_administrators admins ON admins.user_id=a.owner_user_id
             JOIN users admin_user ON admin_user.id=admins.user_id
             WHERE qd.user_id={user_id} AND qd.destination_kind='direct_user'
               AND qd.state='active' AND p.state='paired'
             LIMIT 1 FOR UPDATE OF a, p"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Connect your Quick Drive before linking a Private Group Drive."))?;

        let account_state: String = quick.try_get("account_state")?;
        let allow_group_drives: bool = quick.try_get("allow_group_drives")?;
        let username_verified: bool = quick.try_get("username_verified")?;
        let healthy: bool = quick.try_get("healthy")?;
        if account_state != "pairing" || !allow_group_drives || !username_verified || !healthy {
            return Err(laravel::abort_with(
                503,
                "Private Group Drives are not currently accepting connections.",
            ));
        }

        let limits = identity::effective_limits(user_id).await?;
        let live_drives = count_user_group_drives(user_id).await?;
        if live_drives >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                422,
                "Maximum number of Private Group Drives reached.",
            ));
        }

        let _expired = db::query!(
            "UPDATE managed_telegram_group_challenges
             SET state='expired', updated_at=clock_timestamp()
             WHERE user_id={user_id} AND state IN ('issued','observed') AND expires_at <= clock_timestamp()"
        )
        .update()
        .await?;

        let existing = db::query!(
            "SELECT id FROM managed_telegram_group_challenges
             WHERE user_id={user_id} AND state IN ('issued','observed') FOR UPDATE"
        )
        .scalar::<i64>()
        .await?;
        if existing.is_some() {
            return Err(laravel::abort_with(
                409,
                "A Private Group Drive verification request is already pending.",
            ));
        }

        let pairing_id: i64 = quick.try_get("pairing_id")?;
        let account_id: i64 = quick.try_get("account_id")?;
        let service_session_id: i64 = quick.try_get("session_id")?;
        let peer_id: i64 = quick.try_get("peer_id")?;
        let username: String = quick.try_get("username")?;
        let quota_mib: i64 = quick.try_get("quota_mib")?;
        let max_file_mib: i64 = quick.try_get("max_file_mib")?;

        let inserted = db::query!(
            "INSERT INTO managed_telegram_group_challenges
             (pairing_id, managed_account_id, service_session_id, user_id, peer_id, label, deletion_policy, workspace_id, code_digest, expires_at)
             VALUES ({pairing_id}, {account_id}, {service_session_id}, {user_id}, {peer_id}, {label}, {policy}, {workspace_id}, {code_digest},
                     clock_timestamp() + {CHALLENGE_TTL_MINUTES}::bigint * interval '1 minute')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

        Ok((
            inserted.try_get::<i64>("id")?,
            label.to_owned(),
            username,
            quota_mib,
            max_file_mib,
        ))
    })
    .await?;

    Ok(StartedGroupChallenge {
        id: row.0.to_string(),
        label: row.1,
        deletion_policy: policy.to_owned(),
        workspace_id: workspace_id.map(|id| id.to_string()),
        service_username: row.2,
        code: format!("ROXI-GRP-{code_hex}"),
        quota_mib: row.3,
        max_file_mib: row.4,
    })
}

pub async fn observe(
    service_session_id: i64,
    telegram_account_id: i64,
    group_chat_id: i64,
    group_title: &str,
    creator_peer_id: i64,
    code: &str,
    proof: GroupProof,
) -> laravel::Result<bool> {
    if group_chat_id > -1_000_000_000_001 || creator_peer_id <= 0 || !proof.is_complete() {
        return Ok(false);
    }
    let Some(hex_code) = normalize_code_hex(code) else {
        return Ok(false);
    };
    let code_digest = digest(&hex_code);
    let title = sanitize_title(group_title, group_chat_id);
    let changed = db::query!(
        "UPDATE managed_telegram_group_challenges c
         SET state='observed',
             group_chat_id={group_chat_id},
             group_title={title},
             owner_verified=TRUE,
             service_rights_verified=TRUE,
             group_private_verified=TRUE,
             observed_at=clock_timestamp(),
             updated_at=clock_timestamp()
         FROM managed_telegram_accounts a, managed_telegram_pairings p, telegram_sessions s,
              users admin_user, account_administrators admins
         WHERE c.service_session_id={service_session_id}
           AND c.code_digest={code_digest}
           AND c.peer_id={creator_peer_id}
           AND c.state='issued'
           AND c.expires_at > clock_timestamp()
           AND p.id=c.pairing_id AND p.state='paired' AND p.peer_id=c.peer_id
           AND a.id=c.managed_account_id AND a.state='pairing' AND a.allow_group_drives=TRUE
           AND a.username_verified_at > clock_timestamp() - interval '15 minutes'
           AND s.id=a.session_id AND s.id=c.service_session_id AND s.user_id=a.owner_user_id
           AND s.kind='personal' AND NOT s.shared_enabled AND s.state='authorized'
           AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
           AND s.dc_migration_required_at IS NULL AND s.telegram_account_id=a.telegram_account_id
           AND s.telegram_account_id={telegram_account_id}
           AND admin_user.id=a.owner_user_id AND admin_user.email_verified_at IS NOT NULL
           AND admin_user.suspended_at IS NULL AND admins.user_id=admin_user.id
           AND NOT EXISTS (
               SELECT 1 FROM managed_telegram_drives d
               WHERE d.managed_account_id=a.id AND d.destination_kind='group'
                 AND d.destination_chat_id={group_chat_id} AND d.state IN ('active','permission_lost')
           )"
    )
    .update()
    .await?;
    Ok(changed == 1)
}

pub async fn confirm_challenge(
    actor: &User,
    challenge_id: i64,
    group_chat_id: i64,
) -> laravel::Result<ManagedGroupDriveSummary> {
    let user_id = require_verified(actor).await?;
    if challenge_id <= 0 || group_chat_id > -1_000_000_000_001 {
        return Err(laravel::abort_with(422, "Invalid Private Group Drive confirmation."));
    }
    let drive_id = db::transaction(async |_| {
        catalog::lock_owner(user_id).await?;
        db::query!(
            "SELECT a.id FROM managed_telegram_accounts a
             JOIN managed_telegram_group_challenges c ON c.managed_account_id=a.id
             WHERE c.id={challenge_id} AND c.user_id={user_id} FOR UPDATE OF a"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(409))?;

        let row = db::query!(
            "SELECT c.pairing_id, c.managed_account_id, c.service_session_id, c.peer_id,
                    c.label, c.deletion_policy, c.workspace_id, c.group_title, a.quota_mib, a.max_file_mib
             FROM managed_telegram_group_challenges c
             JOIN managed_telegram_accounts a ON a.id=c.managed_account_id
             JOIN managed_telegram_pairings p ON p.id=c.pairing_id AND p.user_id=c.user_id AND p.peer_id=c.peer_id
             JOIN managed_telegram_drives qd ON qd.pairing_id=p.id AND qd.user_id=p.user_id
                  AND qd.destination_kind='direct_user' AND qd.state='active'
             JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
             JOIN account_administrators admins ON admins.user_id=a.owner_user_id
             JOIN users admin_user ON admin_user.id=admins.user_id
             JOIN users requesting_user ON requesting_user.id=c.user_id
             WHERE c.id={challenge_id} AND c.user_id={user_id}
               AND c.state='observed' AND c.expires_at > clock_timestamp()
               AND c.group_chat_id={group_chat_id}
               AND c.owner_verified AND c.service_rights_verified AND c.group_private_verified
               AND p.state='paired' AND c.service_session_id=s.id
               AND a.state='pairing' AND a.allow_group_drives=TRUE
               AND a.username_verified_at > clock_timestamp() - interval '15 minutes'
               AND s.state='authorized' AND s.kind='personal' AND NOT s.shared_enabled
               AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
               AND s.dc_migration_required_at IS NULL AND s.telegram_account_id=a.telegram_account_id
               AND admin_user.email_verified_at IS NOT NULL AND admin_user.suspended_at IS NULL
               AND requesting_user.email_verified_at IS NOT NULL AND requesting_user.suspended_at IS NULL
             FOR UPDATE OF c, a"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Group verification is not ready to confirm."))?;

        let limits = identity::effective_limits(user_id).await?;
        let live_drives = count_user_group_drives(user_id).await?;
        if live_drives >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                422,
                "Maximum number of Private Group Drives reached.",
            ));
        }

        let _confirmed = db::query!(
            "UPDATE managed_telegram_group_challenges
             SET state='confirmed', confirmed_at=clock_timestamp(), updated_at=clock_timestamp()
             WHERE id={challenge_id} AND user_id={user_id} AND state='observed'
               AND group_chat_id={group_chat_id} AND expires_at > clock_timestamp()
             RETURNING id"
        )
        .update_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Group verification was already used."))?;

        let pairing_id: i64 = row.try_get("pairing_id")?;
        let managed_account_id: i64 = row.try_get("managed_account_id")?;
        let service_session_id: i64 = row.try_get("service_session_id")?;
        let peer_id: i64 = row.try_get("peer_id")?;
        let label: String = row.try_get("label")?;
        let deletion_policy: String = row.try_get("deletion_policy")?;
        let workspace_id: Option<i64> = row.try_get("workspace_id")?;
        let group_title: Option<String> = row.try_get("group_title")?;
        let quota_mib: i64 = row.try_get("quota_mib")?;
        let max_file_mib: i64 = row.try_get("max_file_mib")?;
        let quota_bytes = quota_mib.checked_mul(1_048_576).ok_or_else(|| laravel::abort(422))?;
        let max_file_bytes = max_file_mib.checked_mul(1_048_576).ok_or_else(|| laravel::abort(422))?;

        let inserted = db::query!(
            "INSERT INTO managed_telegram_drives
             (managed_account_id, service_session_id, user_id, peer_id, pairing_id, label,
              quota_bytes, max_file_bytes, destination_kind, destination_chat_id, effective_target_id,
              destination_title, deletion_policy, workspace_id, rights_verified_at)
             VALUES ({managed_account_id}, {service_session_id}, {user_id}, {peer_id}, {pairing_id}, {label},
                     {quota_bytes}, {max_file_bytes}, 'group', {group_chat_id}, {group_chat_id},
                     {group_title}, {deletion_policy}, {workspace_id}, clock_timestamp())
             ON CONFLICT DO NOTHING RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "This Telegram group is already connected."))?;

        let drive_id = inserted.try_get::<i64>("id")?;
        super::managed_ops::record_outbox_event(
            &format!("drive_activated:{drive_id}:1"),
            crate::domains::telegram::dto::managed_ops::ManagedHookKind::DriveActivated,
            user_id,
            Some(managed_account_id),
            Some(drive_id),
            drive_id,
            serde_json::json!({
                "generation": 1,
                "destination_kind": "group",
            }),
        )
        .await?;
        Ok(drive_id)
    })
    .await?;

    load_drive_summary_for_owner(drive_id, user_id).await
}

pub async fn cancel_challenge(actor: &User, challenge_id: i64) -> laravel::Result<()> {
    let user_id = require_verified(actor).await?;
    if challenge_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid group verification identifier."));
    }
    let updated = db::query!(
        "UPDATE managed_telegram_group_challenges
         SET state='canceled', updated_at=clock_timestamp()
         WHERE id={challenge_id} AND user_id={user_id} AND state IN ('issued','observed')
         RETURNING id"
    )
    .update_returning()
    .await?;
    if updated.is_none() {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub async fn update_drive_policy(
    actor: &User,
    drive_id: i64,
    deletion_policy: &str,
    workspace_id: Option<i64>,
) -> laravel::Result<ManagedGroupDriveSummary> {
    let user_id = require_verified(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Private Group Drive identifier."));
    }
    let policy = validate_deletion_policy(deletion_policy)?;
    if let Some(ws_id) = workspace_id {
        if ws_id <= 0 {
            return Err(laravel::abort_with(422, "Invalid workspace identifier."));
        }
        require_workspace_manager(user_id, ws_id).await?;
    }

    db::transaction(async |_| {
        let drive = db::query!(
            "SELECT user_id FROM managed_telegram_drives
             WHERE id={drive_id} AND destination_kind='group' AND state IN ('active','permission_lost')
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let owner_id: i64 = drive.try_get("user_id")?;
        if owner_id != user_id {
            let has_grant = db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM managed_telegram_group_grants
                    WHERE drive_id={drive_id} AND grantee_user_id={user_id} AND state='active'
                )"
            )
            .scalar::<bool>()
            .await?;
            return if has_grant == Some(true) {
                Err(laravel::abort_with(
                    403,
                    "Only the Group Drive owner can change the deletion policy.",
                ))
            } else {
                Err(laravel::abort(404))
            };
        }

        db::query!(
            "UPDATE managed_telegram_drives
             SET deletion_policy={policy},
                 workspace_id=COALESCE({workspace_id}::bigint, workspace_id),
                 updated_at=clock_timestamp()
             WHERE id={drive_id} AND user_id={user_id} AND destination_kind='group'"
        )
        .update()
        .await?;
        Ok(())
    })
    .await?;

    load_drive_summary_for_owner(drive_id, user_id).await
}

pub async fn grant_member(
    actor: &User,
    drive_id: i64,
    email: &str,
    scope: &str,
    workspace_id: Option<i64>,
    role: &str,
) -> laravel::Result<ManagedGroupGrantSummary> {
    let actor_id = require_verified(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Private Group Drive identifier."));
    }
    let scope = validate_scope(scope)?;
    let role = validate_role(role)?;
    let email_norm = email.trim().to_ascii_lowercase();
    if email_norm.is_empty() || email_norm.len() > 255 || !email_norm.contains('@') {
        return Err(laravel::abort_with(422, "Invalid collaborator email."));
    }
    match (scope, workspace_id) {
        ("family", Some(_)) => {
            return Err(laravel::abort_with(
                422,
                "Family grants cannot specify a workspace identifier.",
            ));
        }
        ("workspace", None) => {
            return Err(laravel::abort_with(
                422,
                "Workspace grants require a workspace identifier.",
            ));
        }
        ("workspace", Some(ws_id)) if ws_id <= 0 => {
            return Err(laravel::abort_with(422, "Invalid workspace identifier."));
        }
        _ => {}
    }

    let grant_id = db::transaction(async |_| {
        let drive = db::query!(
            "SELECT user_id, workspace_id, state FROM managed_telegram_drives
             WHERE id={drive_id} AND destination_kind='group' AND state IN ('active','permission_lost')
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let owner_id: i64 = drive.try_get("user_id")?;
        let drive_workspace_id: Option<i64> = drive.try_get("workspace_id")?;

        let actor_role = if owner_id == actor_id {
            "owner".to_owned()
        } else {
            let grant_role = db::query!(
                "SELECT g.role FROM managed_telegram_group_grants g
                 WHERE g.drive_id={drive_id} AND g.grantee_user_id={actor_id} AND g.state='active'
                   AND (g.scope='family' OR EXISTS(
                       SELECT 1 FROM sharing_workspace_members wm
                       WHERE wm.workspace_id=g.workspace_id AND wm.user_id={actor_id}
                   ))"
            )
            .scalar::<String>()
            .await?;
            match grant_role.as_deref() {
                Some("manager") => "manager".to_owned(),
                Some(_) => {
                    return Err(laravel::abort_with(
                        403,
                        "Only the drive owner or a manager can grant access.",
                    ));
                }
                None => return Err(laravel::abort(404)),
            }
        };

        if actor_role != "owner" && role == "manager" {
            return Err(laravel::abort_with(
                403,
                "Only the Group Drive owner can assign the manager role.",
            ));
        }

        if let Some(ws_id) = workspace_id {
            if let Some(bound_ws) = drive_workspace_id
                && bound_ws != ws_id
            {
                return Err(laravel::abort_with(
                    422,
                    "This Group Drive is linked to a different workspace.",
                ));
            }
            require_workspace_manager(actor_id, ws_id).await?;
        }

        let target_row = db::query!(
            "SELECT id, email_verified_at IS NOT NULL AS verified, suspended_at IS NULL AS active
             FROM users WHERE lower(email)={email_norm} LIMIT 1"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(422, "No eligible verified account matches that email."))?;
        let grantee_id: i64 = target_row.try_get("id")?;
        if !target_row.try_get::<bool>("verified")? || !target_row.try_get::<bool>("active")? {
            return Err(laravel::abort_with(
                422,
                "No eligible verified account matches that email.",
            ));
        }
        if grantee_id == owner_id || grantee_id == actor_id {
            return Err(laravel::abort_with(
                422,
                "You cannot grant Group Drive access to yourself or the drive owner.",
            ));
        }

        if let Some(ws_id) = workspace_id {
            let is_member = db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM sharing_workspace_members
                    WHERE workspace_id={ws_id} AND user_id={grantee_id}
                )"
            )
            .scalar::<bool>()
            .await?;
            if is_member != Some(true) {
                return Err(laravel::abort_with(
                    422,
                    "User must be a member of the workspace before receiving a workspace drive grant.",
                ));
            }
        }

        let inserted = db::query!(
            "INSERT INTO managed_telegram_group_grants
             (drive_id, owner_user_id, grantee_user_id, scope, workspace_id, role, granted_by_user_id)
             VALUES ({drive_id}, {owner_id}, {grantee_id}, {scope}, {workspace_id}, {role}, {actor_id})
             ON CONFLICT (drive_id, grantee_user_id) WHERE state = 'active' DO NOTHING
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "This user already has an active grant on this Group Drive."))?;

        inserted.try_get::<i64>("id")
    })
    .await?;

    let row = db::query!(
        "SELECT g.id, g.drive_id, g.grantee_user_id, u.email AS grantee_email, u.name AS grantee_name,
                g.scope, g.workspace_id, w.name AS workspace_name, g.role, g.state,
                floor(extract(epoch FROM g.created_at))::bigint AS created_at_unix
         FROM managed_telegram_group_grants g
         JOIN users u ON u.id=g.grantee_user_id
         LEFT JOIN sharing_workspaces w ON w.id=g.workspace_id
         WHERE g.id={grant_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    map_grant(&row, actor_id)
}

pub async fn revoke_grant(actor: &User, drive_id: i64, grant_id: i64) -> laravel::Result<()> {
    let actor_id = require_verified(actor).await?;
    if drive_id <= 0 || grant_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Group Drive grant identifier."));
    }
    db::transaction(async |_| {
        let row = db::query!(
            "SELECT g.owner_user_id, g.grantee_user_id, g.role, d.managed_account_id
             FROM managed_telegram_group_grants g
             JOIN managed_telegram_drives d ON d.id=g.drive_id AND d.destination_kind='group'
             WHERE g.id={grant_id} AND g.drive_id={drive_id} AND g.state='active'
             FOR UPDATE OF g"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let owner_id: i64 = row.try_get("owner_user_id")?;
        let grantee_id: i64 = row.try_get("grantee_user_id")?;
        let target_role: String = row.try_get("role")?;
        let managed_account_id: i64 = row.try_get("managed_account_id")?;

        if actor_id != owner_id && actor_id != grantee_id {
            let actor_role = db::query!(
                "SELECT g.role FROM managed_telegram_group_grants g
                 WHERE g.drive_id={drive_id} AND g.grantee_user_id={actor_id} AND g.state='active'
                   AND (g.scope='family' OR EXISTS(
                       SELECT 1 FROM sharing_workspace_members wm
                       WHERE wm.workspace_id=g.workspace_id AND wm.user_id={actor_id}
                   ))"
            )
            .scalar::<String>()
            .await?;
            match actor_role.as_deref() {
                Some("manager") if target_role != "manager" => {}
                Some(_) => {
                    return Err(laravel::abort_with(403, "You are not permitted to revoke this grant."));
                }
                None => return Err(laravel::abort(404)),
            }
        }

        db::query!(
            "UPDATE managed_telegram_group_grants
             SET state='revoked', revoked_by_user_id={actor_id}, revoked_at=clock_timestamp(), updated_at=clock_timestamp()
             WHERE id={grant_id} AND drive_id={drive_id} AND state='active'"
        )
        .update()
        .await?;
        super::managed_ops::record_outbox_event(
            &format!("access_revoked:grant:{grant_id}:{drive_id}"),
            crate::domains::telegram::dto::managed_ops::ManagedHookKind::AccessRevoked,
            grantee_id,
            Some(managed_account_id),
            Some(drive_id),
            grant_id,
            serde_json::json!({
                "destination_kind": "group",
                "grant_role": target_role,
            }),
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn request_recovery(actor: &User, drive_id: i64) -> laravel::Result<ManagedGroupDriveSummary> {
    let user_id = require_verified(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Private Group Drive identifier."));
    }
    let updated = db::query!(
        "UPDATE managed_telegram_drives
         SET recovery_requested_at=clock_timestamp(), updated_at=clock_timestamp()
         WHERE id={drive_id} AND user_id={user_id} AND destination_kind='group' AND state='permission_lost'
         RETURNING id"
    )
    .update_returning()
    .await?;
    if updated.is_none() {
        return Err(laravel::abort_with(
            409,
            "Group drive is not currently waiting for permission recovery.",
        ));
    }
    load_drive_summary_for_owner(drive_id, user_id).await
}

pub async fn record_permission_loss(drive_id: i64, service_session_id: i64, reason: &str) -> laravel::Result<bool> {
    let reason: String = reason.trim().chars().take(64).collect();
    if reason.is_empty() {
        return Err(laravel::abort(422));
    }
    let changed = db::query!(
        "UPDATE managed_telegram_drives
         SET state='permission_lost',
             generation=generation+1,
             permission_lost_at=clock_timestamp(),
             permission_loss_reason={reason},
             rights_verified_at=NULL,
             recovery_requested_at=NULL,
             updated_at=clock_timestamp()
         WHERE id={drive_id} AND service_session_id={service_session_id}
           AND destination_kind='group' AND state='active'"
    )
    .update()
    .await?;
    Ok(changed == 1)
}

pub async fn record_rights_verified(drive_id: i64, service_session_id: i64, title: &str) -> laravel::Result<()> {
    let title: String = title.trim().chars().take(255).collect();
    let title_opt = (!title.is_empty()).then_some(title);
    db::query!(
        "UPDATE managed_telegram_drives
         SET rights_verified_at=clock_timestamp(),
             destination_title=COALESCE({title_opt}, destination_title),
             updated_at=clock_timestamp()
         WHERE id={drive_id} AND service_session_id={service_session_id}
           AND destination_kind='group' AND state='active'"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn record_rights_restored(
    drive_id: i64,
    service_session_id: i64,
    title: &str,
    proof: GroupProof,
) -> laravel::Result<bool> {
    if !proof.is_complete() {
        return Ok(false);
    }
    let title: String = title.trim().chars().take(255).collect();
    let title_opt = (!title.is_empty()).then_some(title);
    let changed = db::transaction(async |_| {
        let restored = db::query!(
            "UPDATE managed_telegram_drives d
             SET state='active',
                 generation=d.generation+1,
                 permission_lost_at=NULL,
                 permission_loss_reason=NULL,
                 recovery_requested_at=NULL,
                 rights_verified_at=clock_timestamp(),
                 destination_title=COALESCE({title_opt}, d.destination_title),
                 updated_at=clock_timestamp()
             FROM managed_telegram_accounts a, managed_telegram_pairings p
             WHERE d.id={drive_id} AND d.service_session_id={service_session_id}
               AND d.destination_kind='group' AND d.state='permission_lost'
               AND a.id=d.managed_account_id AND a.state='pairing' AND a.allow_group_drives=TRUE
               AND p.id=d.pairing_id AND p.state='paired'
             RETURNING d.user_id, d.managed_account_id, d.generation"
        )
        .select_one()
        .await?;
        let Some(row) = restored else {
            return Ok(false);
        };
        let user_id: i64 = row.try_get("user_id")?;
        let managed_account_id: i64 = row.try_get("managed_account_id")?;
        let generation: i64 = row.try_get("generation")?;
        super::managed_ops::record_outbox_event(
            &format!("drive_activated:{drive_id}:{generation}"),
            crate::domains::telegram::dto::managed_ops::ManagedHookKind::DriveActivated,
            user_id,
            Some(managed_account_id),
            Some(drive_id),
            drive_id,
            serde_json::json!({
                "generation": generation,
                "destination_kind": "group",
            }),
        )
        .await?;
        Ok(true)
    })
    .await?;
    Ok(changed)
}

pub async fn revoke_drive(actor: &User, drive_id: i64) -> laravel::Result<()> {
    let user_id = require_verified(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Private Group Drive identifier."));
    }
    db::transaction(async |_| {
        let drive = db::query!(
            "SELECT user_id FROM managed_telegram_drives
             WHERE id={drive_id} AND destination_kind='group' AND state IN ('active','permission_lost')
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let owner_id: i64 = drive.try_get("user_id")?;
        if owner_id != user_id {
            let has_grant = db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM managed_telegram_group_grants
                    WHERE drive_id={drive_id} AND grantee_user_id={user_id} AND state='active'
                )"
            )
            .scalar::<bool>()
            .await?;
            return if has_grant == Some(true) {
                Err(laravel::abort_with(
                    403,
                    "Only the Group Drive owner can revoke this drive.",
                ))
            } else {
                Err(laravel::abort(404))
            };
        }

        let revoked = db::query!(
            "UPDATE managed_telegram_drives
             SET state='revoked', generation=generation+1, updated_at=clock_timestamp()
             WHERE id={drive_id} AND user_id={user_id} AND destination_kind='group'
             RETURNING managed_account_id, generation"
        )
        .update_returning()
        .await?;
        if let Some(row) = revoked {
            let managed_account_id: i64 = row.try_get("managed_account_id")?;
            let generation: i64 = row.try_get("generation")?;
            super::managed_ops::record_outbox_event(
                &format!("access_revoked:drive:{drive_id}:{generation}"),
                crate::domains::telegram::dto::managed_ops::ManagedHookKind::AccessRevoked,
                user_id,
                Some(managed_account_id),
                Some(drive_id),
                drive_id,
                serde_json::json!({
                    "generation": generation,
                    "destination_kind": "group",
                }),
            )
            .await?;
        }
        db::query!(
            "UPDATE managed_telegram_group_grants
             SET state='revoked', revoked_by_user_id={user_id}, revoked_at=clock_timestamp(), updated_at=clock_timestamp()
             WHERE drive_id={drive_id} AND state='active'"
        )
        .update()
        .await?;
        Ok(())
    })
    .await
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn due_group_checks(
    managed_account_id: i64,
) -> laravel::Result<crate::domains::telegram::dto::managed_groups::DueGroupWork> {
    use crate::domains::telegram::dto::managed_groups::{DueGroupCheck, DueGroupWork};
    let peer_rows = db::query!(
        "SELECT DISTINCT peer_id FROM managed_telegram_group_challenges
         WHERE managed_account_id={managed_account_id} AND state='issued' AND expires_at > clock_timestamp()
         ORDER BY peer_id"
    )
    .select()
    .await?;
    let mut pending_challenge_peers = Vec::with_capacity(peer_rows.len());
    for row in peer_rows {
        pending_challenge_peers.push(row.try_get("peer_id")?);
    }

    let drive_rows = db::query!(
        "SELECT d.id, d.destination_chat_id, d.peer_id, (d.state='permission_lost') AS permission_lost
         FROM managed_telegram_drives d
         JOIN managed_telegram_pairings p ON p.id=d.pairing_id AND p.state='paired'
         WHERE d.managed_account_id={managed_account_id} AND d.destination_kind='group'
           AND d.destination_chat_id IS NOT NULL
           AND ((d.state='permission_lost' AND d.recovery_requested_at IS NOT NULL)
                OR (d.state='active' AND (d.rights_verified_at IS NULL OR d.rights_verified_at < clock_timestamp() - interval '15 minutes')))
         ORDER BY d.id
         LIMIT 50"
    )
    .select()
    .await?;
    let mut drive_checks = Vec::with_capacity(drive_rows.len());
    for row in drive_rows {
        drive_checks.push(DueGroupCheck {
            drive_id: row.try_get("id")?,
            group_chat_id: row.try_get("destination_chat_id")?,
            beneficiary_peer_id: row.try_get("peer_id")?,
            permission_lost: row.try_get("permission_lost")?,
        });
    }

    Ok(DueGroupWork {
        pending_challenge_peers,
        drive_checks,
    })
}

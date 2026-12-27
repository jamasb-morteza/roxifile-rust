use super::{connections::count_user_channel_drives, managed_uploads};
use crate::{
    domains::{catalog, identity},
    models::User,
};
use laravel::db;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use sha2::{Digest, Sha256};

const CHALLENGE_TTL_MINUTES: i64 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelProof {
    pub owner_verified: bool,
    pub service_rights_verified: bool,
    pub channel_private_verified: bool,
}

impl ChannelProof {
    pub const fn complete() -> Self {
        Self {
            owner_verified: true,
            service_rights_verified: true,
            channel_private_verified: true,
        }
    }

    pub const fn is_complete(self) -> bool {
        self.owner_verified && self.service_rights_verified && self.channel_private_verified
    }
}

#[derive(Serialize)]
pub struct ChannelChallengeStatus {
    pub id: String,
    pub label: String,
    pub state: String,
    pub channel_chat_id: Option<String>,
    pub channel_title: Option<String>,
    pub owner_verified: bool,
    pub service_rights_verified: bool,
    pub channel_private_verified: bool,
}

#[derive(Serialize)]
pub struct StartedChannelChallenge {
    pub id: String,
    pub label: String,
    pub service_username: String,
    pub code: String,
    pub quota_mib: i64,
    pub max_file_mib: i64,
}

#[derive(Serialize)]
pub struct ManagedChannelDriveSummary {
    pub id: String,
    pub label: String,
    pub destination_chat_id: String,
    pub destination_title: Option<String>,
    pub state: String,
    pub permission_loss_reason: Option<String>,
    pub recovery_requested: bool,
    pub rights_verified_at_unix: Option<String>,
    pub quota_mib: i64,
    pub max_file_mib: i64,
    pub used_bytes: String,
    pub transfers_enabled: bool,
}

#[derive(Serialize)]
pub struct ManagedChannelOverview {
    pub paired: bool,
    pub channel_drives_allowed: bool,
    pub service_username: Option<String>,
    pub active_challenge: Option<ChannelChallengeStatus>,
    pub drives: Vec<ManagedChannelDriveSummary>,
}

#[derive(Clone, Debug)]
pub struct DueChannelCheck {
    pub drive_id: i64,
    pub channel_chat_id: i64,
    pub beneficiary_peer_id: i64,
    pub permission_lost: bool,
}

#[derive(Clone, Debug)]
pub struct DueChannelWork {
    pub pending_challenge_peers: Vec<i64>,
    pub drive_checks: Vec<DueChannelCheck>,
}

fn digest(raw_hex: &str) -> String {
    let bytes = Sha256::digest(raw_hex.as_bytes());
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn new_code() -> laravel::Result<String> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::abort_with(500, "Could not create a channel verification code."))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn normalize_code_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("ROXI-CH-")
        .or_else(|| trimmed.strip_prefix("roxi-ch-"))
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
        return format!("Channel {chat_id}");
    }
    trimmed.chars().take(255).collect()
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

fn map_drive(row: &db::Row, transfers_enabled: bool) -> laravel::Result<ManagedChannelDriveSummary> {
    let state: String = row.try_get("state")?;
    Ok(ManagedChannelDriveSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        label: row.try_get("label")?,
        destination_chat_id: row.try_get::<i64>("destination_chat_id")?.to_string(),
        destination_title: row.try_get("destination_title")?,
        transfers_enabled: transfers_enabled && state == "active",
        state,
        permission_loss_reason: row.try_get("permission_loss_reason")?,
        recovery_requested: row.try_get("recovery_requested")?,
        rights_verified_at_unix: row
            .try_get::<Option<i64>>("rights_verified_at_unix")?
            .map(|ts| ts.to_string()),
        quota_mib: row.try_get("quota_mib")?,
        max_file_mib: row.try_get("max_file_mib")?,
        used_bytes: row.try_get::<i64>("used_bytes")?.to_string(),
    })
}

pub async fn expire_pending_challenges() -> laravel::Result<()> {
    db::query!(
        "WITH due AS (
            SELECT id FROM managed_telegram_channel_challenges
            WHERE state IN ('issued','observed') AND expires_at <= now()
            ORDER BY expires_at, id LIMIT 500 FOR UPDATE SKIP LOCKED
         )
         UPDATE managed_telegram_channel_challenges c
         SET state='expired', updated_at=clock_timestamp()
         FROM due WHERE c.id=due.id"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn status(actor: &User) -> laravel::Result<ManagedChannelOverview> {
    let user_id = require_verified(actor).await?;
    let pairing_row = db::query!(
        "SELECT a.allow_channel_drives, a.username, a.state AS account_state,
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

    let (paired, channel_drives_allowed, service_username) = if let Some(row) = pairing_row {
        let allowed = row.try_get::<bool>("allow_channel_drives")?
            && row.try_get::<String>("account_state")? == "pairing"
            && row.try_get::<Option<bool>>("username_verified")?.unwrap_or(false)
            && row.try_get::<Option<bool>>("service_healthy")?.unwrap_or(false);
        (true, allowed, Some(row.try_get::<String>("username")?))
    } else {
        (false, false, None)
    };

    let challenge_row = db::query!(
        "SELECT id, label,
                CASE WHEN state IN ('issued','observed') AND expires_at <= clock_timestamp()
                     THEN 'expired' ELSE state END AS state,
                channel_chat_id, channel_title, owner_verified, service_rights_verified, channel_private_verified
         FROM managed_telegram_channel_challenges
         WHERE user_id={user_id}
         ORDER BY created_at DESC, id DESC LIMIT 1"
    )
    .select_one()
    .await?;
    let active_challenge = challenge_row
        .map(|row| -> laravel::Result<Option<ChannelChallengeStatus>> {
            let state: String = row.try_get("state")?;
            if !matches!(state.as_str(), "issued" | "observed" | "expired") {
                return Ok(None);
            }
            Ok(Some(ChannelChallengeStatus {
                id: row.try_get::<i64>("id")?.to_string(),
                label: row.try_get("label")?,
                state,
                channel_chat_id: row.try_get::<Option<i64>>("channel_chat_id")?.map(|id| id.to_string()),
                channel_title: row.try_get("channel_title")?,
                owner_verified: row.try_get("owner_verified")?,
                service_rights_verified: row.try_get("service_rights_verified")?,
                channel_private_verified: row.try_get("channel_private_verified")?,
            }))
        })
        .transpose()?
        .flatten();

    let enabled_ids: std::collections::HashSet<String> = managed_uploads::available_drives(user_id)
        .await?
        .into_iter()
        .map(|d| d.id)
        .collect();
    let drive_rows = db::query!(
        "SELECT d.id, d.label, d.destination_chat_id, d.destination_title, d.state,
                d.permission_loss_reason, (d.recovery_requested_at IS NOT NULL) AS recovery_requested,
                floor(extract(epoch FROM d.rights_verified_at))::bigint AS rights_verified_at_unix,
                GREATEST(1, LEAST(d.quota_bytes, a.quota_mib * 1048576) / 1048576)::bigint AS quota_mib,
                GREATEST(1, LEAST(d.max_file_bytes, a.max_file_mib * 1048576) / 1048576)::bigint AS max_file_mib,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN managed_telegram_uploads u ON u.transfer_id=q.transfer_id
                    WHERE u.drive_id=d.id AND q.user_id=d.user_id
                ), 0)::bigint AS used_bytes
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
         WHERE d.user_id={user_id} AND d.destination_kind='channel'
         ORDER BY (d.state='revoked') ASC, d.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut drives = Vec::with_capacity(drive_rows.len());
    for row in &drive_rows {
        let id_str = row.try_get::<i64>("id")?.to_string();
        let can_transfer = enabled_ids.contains(&id_str);
        drives.push(map_drive(row, can_transfer)?);
    }

    Ok(ManagedChannelOverview {
        paired,
        channel_drives_allowed,
        service_username,
        active_challenge,
        drives,
    })
}

pub async fn start_challenge(actor: &User, label: &str) -> laravel::Result<StartedChannelChallenge> {
    let user_id = require_verified(actor).await?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 120 {
        return Err(laravel::abort_with(422, "Invalid Private Channel Drive name."));
    }
    let code_hex = new_code()?;
    let code_digest = digest(&code_hex);
    let row = db::transaction(async |_| {
        catalog::lock_owner(user_id).await?;
        let quick = db::query!(
            "SELECT p.id AS pairing_id, a.id AS account_id, a.session_id, p.peer_id,
                    a.username, a.quota_mib, a.max_file_mib, a.state AS account_state,
                    a.allow_channel_drives,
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
        .ok_or_else(|| laravel::abort_with(409, "Connect your Quick Drive before linking a Private Channel Drive."))?;

        let account_state: String = quick.try_get("account_state")?;
        let allow_channel_drives: bool = quick.try_get("allow_channel_drives")?;
        let username_verified: bool = quick.try_get("username_verified")?;
        let healthy: bool = quick.try_get("healthy")?;
        if account_state != "pairing" || !allow_channel_drives || !username_verified || !healthy {
            return Err(laravel::abort_with(
                503,
                "Private Channel Drives are not currently accepting connections.",
            ));
        }

        let limits = identity::effective_limits(user_id).await?;
        let live_drives = count_user_channel_drives(user_id).await?;
        if live_drives >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                422,
                "Maximum number of Private Channel Drives reached.",
            ));
        }

        let _expired = db::query!(
            "UPDATE managed_telegram_channel_challenges
             SET state='expired', updated_at=clock_timestamp()
             WHERE user_id={user_id} AND state IN ('issued','observed') AND expires_at <= clock_timestamp()"
        )
        .update()
        .await?;

        let existing = db::query!(
            "SELECT id FROM managed_telegram_channel_challenges
             WHERE user_id={user_id} AND state IN ('issued','observed') FOR UPDATE"
        )
        .scalar::<i64>()
        .await?;
        if existing.is_some() {
            return Err(laravel::abort_with(
                409,
                "A Private Channel Drive verification request is already pending.",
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
            "INSERT INTO managed_telegram_channel_challenges
             (pairing_id, managed_account_id, service_session_id, user_id, peer_id, label, code_digest, expires_at)
             VALUES ({pairing_id}, {account_id}, {service_session_id}, {user_id}, {peer_id}, {label}, {code_digest},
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

    Ok(StartedChannelChallenge {
        id: row.0.to_string(),
        label: row.1,
        service_username: row.2,
        code: format!("ROXI-CH-{code_hex}"),
        quota_mib: row.3,
        max_file_mib: row.4,
    })
}

pub async fn observe(
    service_session_id: i64,
    telegram_account_id: i64,
    channel_chat_id: i64,
    channel_title: &str,
    creator_peer_id: i64,
    code: &str,
    proof: ChannelProof,
) -> laravel::Result<bool> {
    if channel_chat_id > -1_000_000_000_001 || creator_peer_id <= 0 || !proof.is_complete() {
        return Ok(false);
    }
    let Some(hex_code) = normalize_code_hex(code) else {
        return Ok(false);
    };
    let code_digest = digest(&hex_code);
    let title = sanitize_title(channel_title, channel_chat_id);
    let changed = db::query!(
        "UPDATE managed_telegram_channel_challenges c
         SET state='observed',
             channel_chat_id={channel_chat_id},
             channel_title={title},
             owner_verified=TRUE,
             service_rights_verified=TRUE,
             channel_private_verified=TRUE,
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
           AND a.id=c.managed_account_id AND a.state='pairing' AND a.allow_channel_drives=TRUE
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
               WHERE d.managed_account_id=a.id AND d.destination_kind='channel'
                 AND d.destination_chat_id={channel_chat_id} AND d.state IN ('active','permission_lost')
           )"
    )
    .update()
    .await?;
    Ok(changed == 1)
}

pub async fn confirm_challenge(
    actor: &User,
    challenge_id: i64,
    channel_chat_id: i64,
) -> laravel::Result<ManagedChannelDriveSummary> {
    let user_id = require_verified(actor).await?;
    if challenge_id <= 0 || channel_chat_id > -1_000_000_000_001 {
        return Err(laravel::abort_with(422, "Invalid Private Channel Drive confirmation."));
    }
    db::transaction(async |_| {
        catalog::lock_owner(user_id).await?;
        db::query!(
            "SELECT a.id FROM managed_telegram_accounts a
             JOIN managed_telegram_channel_challenges c ON c.managed_account_id=a.id
             WHERE c.id={challenge_id} AND c.user_id={user_id} FOR UPDATE OF a"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(409))?;

        let row = db::query!(
            "SELECT c.pairing_id, c.managed_account_id, c.service_session_id, c.peer_id,
                    c.label, c.channel_title, a.quota_mib, a.max_file_mib
             FROM managed_telegram_channel_challenges c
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
               AND c.channel_chat_id={channel_chat_id}
               AND c.owner_verified AND c.service_rights_verified AND c.channel_private_verified
               AND p.state='paired' AND c.service_session_id=s.id
               AND a.state='pairing' AND a.allow_channel_drives=TRUE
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
        .ok_or_else(|| laravel::abort_with(409, "Channel verification is not ready to confirm."))?;

        let limits = identity::effective_limits(user_id).await?;
        let live_drives = count_user_channel_drives(user_id).await?;
        if live_drives >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                422,
                "Maximum number of Private Channel Drives reached.",
            ));
        }

        let _confirmed = db::query!(
            "UPDATE managed_telegram_channel_challenges
             SET state='confirmed', confirmed_at=clock_timestamp(), updated_at=clock_timestamp()
             WHERE id={challenge_id} AND user_id={user_id} AND state='observed'
               AND channel_chat_id={channel_chat_id} AND expires_at > clock_timestamp()
             RETURNING id"
        )
        .update_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Channel verification was already used."))?;

        let pairing_id: i64 = row.try_get("pairing_id")?;
        let managed_account_id: i64 = row.try_get("managed_account_id")?;
        let service_session_id: i64 = row.try_get("service_session_id")?;
        let peer_id: i64 = row.try_get("peer_id")?;
        let label: String = row.try_get("label")?;
        let channel_title: Option<String> = row.try_get("channel_title")?;
        let quota_mib: i64 = row.try_get("quota_mib")?;
        let max_file_mib: i64 = row.try_get("max_file_mib")?;
        let quota_bytes = quota_mib.checked_mul(1_048_576).ok_or_else(|| laravel::abort(422))?;
        let max_file_bytes = max_file_mib.checked_mul(1_048_576).ok_or_else(|| laravel::abort(422))?;

        let inserted = db::query!(
            "INSERT INTO managed_telegram_drives
             (managed_account_id, service_session_id, user_id, peer_id, pairing_id, label,
              quota_bytes, max_file_bytes, destination_kind, destination_chat_id, effective_target_id,
              destination_title, rights_verified_at)
             VALUES ({managed_account_id}, {service_session_id}, {user_id}, {peer_id}, {pairing_id}, {label},
                     {quota_bytes}, {max_file_bytes}, 'channel', {channel_chat_id}, {channel_chat_id},
                     {channel_title}, clock_timestamp())
             ON CONFLICT DO NOTHING RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "This Telegram channel is already connected."))?;

        let drive_id: i64 = inserted.try_get("id")?;
        super::managed_ops::record_outbox_event(
            &format!("drive_activated:{drive_id}:1"),
            crate::domains::telegram::dto::managed_ops::ManagedHookKind::DriveActivated,
            user_id,
            Some(managed_account_id),
            Some(drive_id),
            drive_id,
            serde_json::json!({
                "generation": 1,
                "destination_kind": "channel",
            }),
        )
        .await?;
        let summary_row = db::query!(
            "SELECT d.id, d.label, d.destination_chat_id, d.destination_title, d.state,
                    d.permission_loss_reason, (d.recovery_requested_at IS NOT NULL) AS recovery_requested,
                    floor(extract(epoch FROM d.rights_verified_at))::bigint AS rights_verified_at_unix,
                    GREATEST(1, LEAST(d.quota_bytes, a.quota_mib * 1048576) / 1048576)::bigint AS quota_mib,
                    GREATEST(1, LEAST(d.max_file_bytes, a.max_file_mib * 1048576) / 1048576)::bigint AS max_file_mib,
                    0::bigint AS used_bytes
             FROM managed_telegram_drives d
             JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
             WHERE d.id={drive_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

        let can_transfer = managed_uploads::available_drives(user_id)
            .await?
            .iter()
            .any(|d| d.id == drive_id.to_string());
        map_drive(&summary_row, can_transfer)
    })
    .await
}

pub async fn cancel_challenge(actor: &User, challenge_id: i64) -> laravel::Result<()> {
    let user_id = require_verified(actor).await?;
    if challenge_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid channel verification identifier."));
    }
    let updated = db::query!(
        "UPDATE managed_telegram_channel_challenges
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

pub async fn request_recovery(actor: &User, drive_id: i64) -> laravel::Result<ManagedChannelDriveSummary> {
    let user_id = require_verified(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Private Channel Drive identifier."));
    }
    let updated = db::query!(
        "UPDATE managed_telegram_drives
         SET recovery_requested_at=clock_timestamp(), updated_at=clock_timestamp()
         WHERE id={drive_id} AND user_id={user_id} AND destination_kind='channel' AND state='permission_lost'
         RETURNING id"
    )
    .update_returning()
    .await?;
    if updated.is_none() {
        return Err(laravel::abort_with(
            409,
            "Channel drive is not currently waiting for permission recovery.",
        ));
    }
    let row = db::query!(
        "SELECT d.id, d.label, d.destination_chat_id, d.destination_title, d.state,
                d.permission_loss_reason, (d.recovery_requested_at IS NOT NULL) AS recovery_requested,
                floor(extract(epoch FROM d.rights_verified_at))::bigint AS rights_verified_at_unix,
                GREATEST(1, LEAST(d.quota_bytes, a.quota_mib * 1048576) / 1048576)::bigint AS quota_mib,
                GREATEST(1, LEAST(d.max_file_bytes, a.max_file_mib * 1048576) / 1048576)::bigint AS max_file_mib,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN managed_telegram_uploads u ON u.transfer_id=q.transfer_id
                    WHERE u.drive_id=d.id AND q.user_id=d.user_id
                ), 0)::bigint AS used_bytes
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
         WHERE d.id={drive_id} AND d.user_id={user_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    map_drive(&row, false)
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
           AND destination_kind='channel' AND state='active'"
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
           AND destination_kind='channel' AND state='active'"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn record_rights_restored(
    drive_id: i64,
    service_session_id: i64,
    title: &str,
    proof: ChannelProof,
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
               AND d.destination_kind='channel' AND d.state='permission_lost'
               AND a.id=d.managed_account_id AND a.state='pairing' AND a.allow_channel_drives=TRUE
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
                "destination_kind": "channel",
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
        return Err(laravel::abort_with(422, "Invalid Private Channel Drive identifier."));
    }
    db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE managed_telegram_drives
             SET state='revoked', generation=generation+1, updated_at=clock_timestamp()
             WHERE id={drive_id} AND user_id={user_id}
               AND destination_kind='channel' AND state IN ('active','permission_lost')
             RETURNING id, managed_account_id, generation"
        )
        .update_returning()
        .await?;
        let Some(row) = updated else {
            return Err(laravel::abort(404));
        };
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
                "destination_kind": "channel",
            }),
        )
        .await?;
        Ok(())
    })
    .await
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn due_channel_checks(managed_account_id: i64) -> laravel::Result<DueChannelWork> {
    let peer_rows = db::query!(
        "SELECT DISTINCT peer_id FROM managed_telegram_channel_challenges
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
         WHERE d.managed_account_id={managed_account_id} AND d.destination_kind='channel'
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
        drive_checks.push(DueChannelCheck {
            drive_id: row.try_get("id")?,
            channel_chat_id: row.try_get("destination_chat_id")?,
            beneficiary_peer_id: row.try_get("peer_id")?,
            permission_lost: row.try_get("permission_lost")?,
        });
    }

    Ok(DueChannelWork {
        pending_challenge_peers,
        drive_checks,
    })
}

use crate::models::User;
use laravel::db;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use sha2::{Digest, Sha256};

const PAIRING_TTL_MINUTES: i64 = 10;

#[derive(Serialize)]
pub struct PairingStatus {
    pub id: Option<String>,
    pub state: Option<String>,
    pub peer_id: Option<String>,
    pub username: Option<String>,
    pub drive_id: Option<String>,
    pub transfers_enabled: bool,
}

#[derive(Serialize)]
pub struct StartedPairing {
    pub id: String,
    pub username: String,
    pub code: String,
    pub quota_mib: i64,
    pub max_file_mib: i64,
}

fn digest(code: &str) -> String {
    let bytes = Sha256::digest(code.as_bytes());
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn new_code() -> laravel::Result<String> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::abort_with(500, "Could not create a Telegram pairing code."))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

async fn require_verified(actor: &User) -> laravel::Result<i64> {
    let user_id = crate::domains::telegram::actions::connections::require_verified_owner(actor).await?;
    let active = db::query!("SELECT suspended_at IS NULL FROM users WHERE id={user_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !active {
        return Err(laravel::abort_with(403, "This account is suspended."));
    }
    Ok(user_id)
}

/// Expiry predicates on the write paths remain authoritative if the scheduler stops.
pub async fn expire_pending() -> laravel::Result<()> {
    db::query!(
        "WITH due AS (
            SELECT id FROM managed_telegram_pairings
            WHERE state IN ('issued','observed') AND expires_at <= now()
            ORDER BY expires_at,id LIMIT 500 FOR UPDATE SKIP LOCKED
         )
         UPDATE managed_telegram_pairings p SET state='expired',updated_at=clock_timestamp()
         FROM due WHERE p.id=due.id"
    )
    .update()
    .await?;
    super::managed_channels::expire_pending_challenges().await?;
    super::managed_groups::expire_pending_challenges().await?;
    Ok(())
}

pub async fn start(actor: &User) -> laravel::Result<StartedPairing> {
    let user_id = require_verified(actor).await?;
    let code = new_code()?;
    let code_digest = digest(&code);
    let row = db::transaction(async |_| {
        crate::domains::catalog::lock_owner(user_id).await?;
        let account = db::query!(
            "SELECT a.id, a.session_id, a.username, a.max_users, a.quota_mib, a.max_file_mib
             FROM managed_telegram_accounts a
             JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
             JOIN account_administrators admins ON admins.user_id=a.owner_user_id
             JOIN users admin_user ON admin_user.id=admins.user_id
             WHERE a.state='pairing' AND a.username_verified_at > clock_timestamp()-interval '15 minutes'
               AND s.state='authorized' AND s.kind='personal' AND s.shared_enabled=FALSE
               AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
               AND s.dc_migration_required_at IS NULL AND s.telegram_account_id IS NOT NULL
               AND s.telegram_account_id=a.telegram_account_id AND admin_user.email_verified_at IS NOT NULL
               AND admin_user.suspended_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM managed_telegram_drives d WHERE d.user_id={user_id} AND d.destination_kind='direct_user' AND d.state='active')
               AND a.max_users > (SELECT COUNT(DISTINCT d.user_id) FROM managed_telegram_drives d WHERE d.managed_account_id=a.id AND d.state='active')
                 + (SELECT COUNT(*) FROM managed_telegram_pairings p WHERE p.managed_account_id=a.id AND p.state IN ('issued','observed') AND p.expires_at>clock_timestamp())
             ORDER BY a.id LIMIT 1 FOR UPDATE OF a"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(503, "Managed Telegram storage is not accepting connections."))?;
        let account_id: i64 = account.try_get("id")?;
        let service_session_id: i64 = account.try_get("session_id")?;
        let username: String = account.try_get("username")?;
        let max_users: i64 = account.try_get("max_users")?;
        let quota_mib: i64 = account.try_get("quota_mib")?;
        let max_file_mib: i64 = account.try_get("max_file_mib")?;

        let _expired = db::query!(
            "UPDATE managed_telegram_pairings SET state='expired', updated_at=clock_timestamp()
             WHERE user_id={user_id} AND state IN ('issued','observed') AND expires_at <= clock_timestamp()"
        )
        .update()
        .await?;
        let existing = db::query!(
            "SELECT id FROM managed_telegram_pairings
             WHERE user_id={user_id} AND state IN ('issued','observed') FOR UPDATE"
        )
        .scalar::<i64>()
        .await?;
        if existing.is_some() {
            return Err(laravel::abort_with(
                409,
                "A Telegram pairing request is already pending.",
            ));
        }
        let users = db::query!(
            "SELECT COUNT(DISTINCT d.user_id) FROM managed_telegram_drives d
             WHERE d.managed_account_id={account_id} AND d.state='active'"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
        let pending = db::query!(
            "SELECT COUNT(DISTINCT p.user_id) FROM managed_telegram_pairings p
             WHERE p.managed_account_id={account_id} AND p.state IN ('issued','observed')
               AND p.expires_at > clock_timestamp()"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
        if users + pending >= max_users {
            return Err(laravel::abort_with(
                503,
                "Managed Telegram storage has reached its connection limit.",
            ));
        }
        let row = db::query!(
            "INSERT INTO managed_telegram_pairings
             (managed_account_id, service_session_id, user_id, code_digest, expires_at)
             VALUES ({account_id}, {service_session_id}, {user_id}, {code_digest},
                     clock_timestamp() + {PAIRING_TTL_MINUTES}::bigint * interval '1 minute')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        Ok((row.try_get::<i64>("id")?, username, quota_mib, max_file_mib))
    })
    .await?;
    Ok(StartedPairing {
        id: row.0.to_string(),
        username: row.1,
        code,
        quota_mib: row.2,
        max_file_mib: row.3,
    })
}

pub async fn status(actor: &User) -> laravel::Result<PairingStatus> {
    let user_id = require_verified(actor).await?;
    let row = db::query!(
        "SELECT p.id, CASE WHEN p.state IN ('issued','observed') AND p.expires_at <= clock_timestamp()
                            THEN 'expired' ELSE p.state END AS state,
                p.peer_id, a.username, d.id AS drive_id
         FROM managed_telegram_pairings p
         JOIN managed_telegram_accounts a ON a.id=p.managed_account_id
         LEFT JOIN managed_telegram_drives d ON d.pairing_id=p.id AND d.destination_kind='direct_user' AND d.state='active'
         WHERE p.user_id={user_id} ORDER BY p.created_at DESC, p.id DESC LIMIT 1"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(PairingStatus {
            id: None,
            state: None,
            peer_id: None,
            username: None,
            drive_id: None,
            transfers_enabled: false,
        });
    };
    Ok(PairingStatus {
        id: Some(row.try_get::<i64>("id")?.to_string()),
        state: Some(row.try_get("state")?),
        peer_id: row.try_get::<Option<i64>>("peer_id")?.map(|id| id.to_string()),
        username: Some(row.try_get("username")?),
        transfers_enabled: row.try_get::<Option<i64>>("drive_id")?.is_some()
            && super::managed_uploads::available_drive(user_id).await?.is_some(),
        drive_id: row.try_get::<Option<i64>>("drive_id")?.map(|id| id.to_string()),
    })
}

pub async fn observe(
    service_session_id: i64,
    telegram_account_id: i64,
    peer_id: i64,
    code: &str,
) -> laravel::Result<bool> {
    if peer_id <= 0 || code.len() != 32 || !code.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(false);
    }
    let code_digest = digest(code);
    let changed = db::transaction(async |_| {
        let observed = db::query!(
            "UPDATE managed_telegram_pairings p
             SET state='observed', peer_id={peer_id}, observed_at=clock_timestamp(), updated_at=clock_timestamp()
             FROM managed_telegram_accounts a, telegram_sessions s, users admin_user, account_administrators admins
             WHERE p.service_session_id={service_session_id} AND p.code_digest={code_digest}
               AND p.state='issued' AND p.expires_at > clock_timestamp()
               AND a.id=p.managed_account_id AND a.state='pairing'
               AND a.username_verified_at > clock_timestamp()-interval '15 minutes'
               AND s.id=a.session_id AND s.id=p.service_session_id AND s.user_id=a.owner_user_id AND s.kind='personal' AND NOT s.shared_enabled
               AND s.state='authorized' AND s.invalid_session_at IS NULL
               AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
               AND s.telegram_account_id=a.telegram_account_id AND s.telegram_account_id={telegram_account_id}
               AND admin_user.id=a.owner_user_id AND admin_user.email_verified_at IS NOT NULL
               AND admin_user.suspended_at IS NULL AND admins.user_id=admin_user.id
             RETURNING p.id, p.user_id, p.managed_account_id"
        )
        .select_one()
        .await?;
        let Some(row) = observed else {
            return Ok(false);
        };
        let pairing_id: i64 = row.try_get("id")?;
        let user_id: i64 = row.try_get("user_id")?;
        let managed_account_id: i64 = row.try_get("managed_account_id")?;
        super::managed_ops::record_outbox_event(
            &format!("pairing_observed:{pairing_id}"),
            crate::domains::telegram::dto::managed_ops::ManagedHookKind::PairingObserved,
            user_id,
            Some(managed_account_id),
            None,
            pairing_id,
            serde_json::json!({}),
        )
        .await?;
        Ok(true)
    })
    .await?;
    Ok(changed)
}

pub async fn confirm(actor: &User, pairing_id: i64, peer_id: i64) -> laravel::Result<PairingStatus> {
    let user_id = require_verified(actor).await?;
    if pairing_id <= 0 || peer_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram pairing."));
    }
    db::transaction(async |_| {
        // Policy changes lock the service before invalidating pending challenges.
        db::query!("SELECT a.id FROM managed_telegram_accounts a
            JOIN managed_telegram_pairings p ON p.managed_account_id=a.id
            WHERE p.id={pairing_id} AND p.user_id={user_id} FOR UPDATE OF a")
            .select_one().await?.ok_or_else(|| laravel::abort(409))?;
        let row = db::query!(
            "SELECT p.managed_account_id, p.service_session_id, p.peer_id, p.state, a.username,
                    a.label, a.quota_mib, a.max_file_mib, a.max_users
             FROM managed_telegram_pairings p
             JOIN managed_telegram_accounts a ON a.id=p.managed_account_id
             JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
             JOIN account_administrators admins ON admins.user_id=a.owner_user_id
             JOIN users admin_user ON admin_user.id=admins.user_id
             JOIN users requesting_user ON requesting_user.id=p.user_id
             WHERE p.id={pairing_id} AND p.user_id={user_id} AND p.expires_at > clock_timestamp()
               AND p.service_session_id=s.id AND p.state='observed' AND p.peer_id={peer_id} AND a.state='pairing'
               AND a.username_verified_at > clock_timestamp()-interval '15 minutes'
               AND s.state='authorized' AND s.kind='personal' AND s.shared_enabled=FALSE
               AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
               AND s.dc_migration_required_at IS NULL AND s.telegram_account_id=a.telegram_account_id
               AND admin_user.email_verified_at IS NOT NULL AND admin_user.suspended_at IS NULL
               AND requesting_user.email_verified_at IS NOT NULL AND requesting_user.suspended_at IS NULL
             FOR UPDATE OF p, a"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Telegram pairing is not ready to confirm."))?;
        let managed_account_id: i64 = row.try_get("managed_account_id")?;
        let service_session_id: i64 = row.try_get("service_session_id")?;
        let label: String = row.try_get("label")?;
        let quota_mib: i64 = row.try_get("quota_mib")?;
        let max_file_mib: i64 = row.try_get("max_file_mib")?;
        let max_users: i64 = row.try_get("max_users")?;
        let users = db::query!(
            "SELECT COUNT(DISTINCT user_id) FROM managed_telegram_drives
             WHERE managed_account_id={managed_account_id} AND state='active'"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
        if users >= max_users {
            return Err(laravel::abort_with(409, "Managed Telegram storage has reached its connection limit."));
        }
        let _confirmation = db::query!(
            "UPDATE managed_telegram_pairings SET state='paired', confirmed_at=clock_timestamp(), updated_at=clock_timestamp()
             WHERE id={pairing_id} AND user_id={user_id} AND state='observed' AND peer_id={peer_id}
               AND expires_at > clock_timestamp()
             RETURNING id"
        )
        .update_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Telegram pairing was already used."))?;
        let quota_bytes = quota_mib.checked_mul(1_048_576).ok_or_else(|| laravel::abort(422))?;
        let max_file_bytes = max_file_mib.checked_mul(1_048_576).ok_or_else(|| laravel::abort(422))?;
        let drive = db::query!(
            "INSERT INTO managed_telegram_drives
             (managed_account_id, service_session_id, user_id, peer_id, pairing_id,
              label, quota_bytes, max_file_bytes, destination_kind, effective_target_id)
             VALUES ({managed_account_id}, {service_session_id}, {user_id}, {peer_id},
                     {pairing_id}, {label}, {quota_bytes}, {max_file_bytes}, 'direct_user', {peer_id})
             ON CONFLICT DO NOTHING RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "This Telegram account is already connected to another RoxiFile user."))?;
        let drive_id: i64 = drive.try_get("id")?;
        super::managed_ops::record_outbox_event(
            &format!("drive_activated:{drive_id}:1"),
            crate::domains::telegram::dto::managed_ops::ManagedHookKind::DriveActivated,
            user_id,
            Some(managed_account_id),
            Some(drive_id),
            drive_id,
            serde_json::json!({
                "generation": 1,
                "destination_kind": "direct_user",
            }),
        )
        .await?;
        Ok(PairingStatus {
            id: Some(pairing_id.to_string()), state: Some("paired".to_owned()),
            peer_id: Some(peer_id.to_string()), username: Some(row.try_get("username")?), drive_id: Some(drive_id.to_string()),transfers_enabled:super::managed_uploads::enabled(),
        })
    }).await
}

pub async fn cancel(actor: &User, pairing_id: i64) -> laravel::Result<()> {
    let user_id = require_verified(actor).await?;
    if pairing_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram pairing."));
    }
    db::transaction(async |_| {
        let pair = db::query!(
            "SELECT state FROM managed_telegram_pairings WHERE id={pairing_id} AND user_id={user_id} FOR UPDATE"
        ).select_one().await?.ok_or_else(|| laravel::abort(404))?;
        let state: String = pair.try_get("state")?;
        if state == "paired" {
            let drive = db::query!(
                "UPDATE managed_telegram_drives SET state='revoked', generation=generation+1, updated_at=clock_timestamp()
                 WHERE pairing_id={pairing_id} AND user_id={user_id} AND destination_kind='direct_user' AND state='active'
                 RETURNING id, managed_account_id, generation"
            ).update_returning().await?;
            let Some(drive) = drive else {
                return Err(laravel::abort(404));
            };
            let direct_drive_id: i64 = drive.try_get("id")?;
            let managed_account_id: i64 = drive.try_get("managed_account_id")?;
            let direct_gen: i64 = drive.try_get("generation")?;
            super::managed_ops::record_outbox_event(
                &format!("access_revoked:pairing:{pairing_id}:{direct_drive_id}"),
                crate::domains::telegram::dto::managed_ops::ManagedHookKind::AccessRevoked,
                user_id,
                Some(managed_account_id),
                Some(direct_drive_id),
                direct_drive_id,
                serde_json::json!({
                    "generation": direct_gen,
                    "destination_kind": "direct_user",
                }),
            )
            .await?;
            let cascaded = db::query!(
                "UPDATE managed_telegram_drives SET state='revoked', generation=generation+1, updated_at=clock_timestamp()
                 WHERE pairing_id={pairing_id} AND user_id={user_id} AND destination_kind IN ('channel','group') AND state IN ('active','permission_lost')
                 RETURNING id, generation, destination_kind"
            )
            .select()
            .await?;
            for row in &cascaded {
                let d_id: i64 = row.try_get("id")?;
                let d_gen: i64 = row.try_get("generation")?;
                let d_kind: String = row.try_get("destination_kind")?;
                super::managed_ops::record_outbox_event(
                    &format!("access_revoked:pairing:{pairing_id}:{d_id}"),
                    crate::domains::telegram::dto::managed_ops::ManagedHookKind::AccessRevoked,
                    user_id,
                    Some(managed_account_id),
                    Some(d_id),
                    d_id,
                    serde_json::json!({
                        "generation": d_gen,
                        "destination_kind": d_kind,
                    }),
                )
                .await?;
            }
            db::query!(
                "UPDATE managed_telegram_group_grants g
                 SET state='revoked', revoked_by_user_id={user_id}, revoked_at=clock_timestamp(), updated_at=clock_timestamp()
                 FROM managed_telegram_drives d
                 WHERE g.drive_id=d.id AND d.pairing_id={pairing_id} AND d.user_id={user_id}
                   AND d.destination_kind='group' AND g.state='active'"
            )
            .update()
            .await?;
            db::query!(
                "UPDATE managed_telegram_channel_challenges SET state='canceled', updated_at=clock_timestamp()
                 WHERE pairing_id={pairing_id} AND user_id={user_id} AND state IN ('issued','observed')"
            )
            .update()
            .await?;
            db::query!(
                "UPDATE managed_telegram_group_challenges SET state='canceled', updated_at=clock_timestamp()
                 WHERE pairing_id={pairing_id} AND user_id={user_id} AND state IN ('issued','observed')"
            )
            .update()
            .await?;
            db::query!(
                "UPDATE managed_telegram_pairings SET state='revoked', updated_at=clock_timestamp()
                 WHERE id={pairing_id} AND user_id={user_id} AND state='paired'"
            )
            .update()
            .await?;
        } else if matches!(state.as_str(), "issued" | "observed") {
            db::query!(
                "UPDATE managed_telegram_pairings SET state='canceled', updated_at=clock_timestamp()
                 WHERE id={pairing_id} AND user_id={user_id}"
            ).update().await?;
        }
        Ok(())
    }).await
}

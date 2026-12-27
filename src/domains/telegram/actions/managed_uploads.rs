//! A managed reservation never confers access to the administrator's personal session.
use super::{
    connections::require_verified_owner,
    provider::{ProviderError, UploadDestination},
};
use crate::{
    domains::{catalog, storage::quota, transfers::durable::UploadId},
    models::User,
};
use laravel::db;

pub fn enabled() -> bool {
    laravel::config().app.env.as_str() == "testing"
        || (cfg!(feature = "grammers-client") && std::env::var("ROXIFILE_MANAGED_TRANSFERS").is_ok_and(|v| v == "true"))
}

/// Only a beneficiary (or an explicitly granted Group Drive collaborator with
/// write rights) can reserve a fresh, unbound TUS transfer. No request-provided
/// peer, account ID or session ID enters the binding.
pub async fn reserve(actor: &User, transfer: UploadId, drive: i64) -> laravel::Result<()> {
    let owner = require_verified_owner(actor).await?;
    let id = transfer.get();
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let size = db::query!(
            "SELECT total_bytes FROM upload_transfers WHERE id={id} AND user_id={owner}
            AND tus_enabled AND tus_terminated_at IS NULL AND tus_expires_at>clock_timestamp()
            AND state='queued' AND generation=1 AND confirmed_bytes=0 AND spool_state='retained'
            AND spool_key IS NOT NULL AND lease_owner IS NULL AND provider_upload_id IS NULL
            AND protected_header IS NULL AND total_bytes>0 AND part_count BETWEEN 1 AND 4000
            AND part_size BETWEEN 1024 AND 524288 AND part_size%1024=0 AND 524288%part_size=0
            FOR UPDATE"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(409))?;
        let (target, grant_id) = lock_target(owner, drive, size, true).await?;
        let service: i64 = target.try_get("service_session_id")?;
        db::query!(
            "SELECT r.id FROM telegram_sessions s JOIN telegram_proxies r
            ON r.id=(SELECT e.proxy_id FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id ORDER BY e.position LIMIT 1) AND r.user_id=s.user_id AND r.enabled WHERE s.id={service} FOR SHARE OF r"
        )
        .select_one()
        .await?
        .ok_or(ProviderError::Unavailable)?;
        let generation: i64 = target.try_get("generation")?;
        let account: i64 = target.try_get("managed_account_id")?;
        let session: i64 = target.try_get("service_session_id")?;
        let telegram: i64 = target.try_get("telegram_account_id")?;
        let peer: i64 = target.try_get("peer_id")?;
        let dc: i32 = target.try_get("verified_home_dc")?;
        let drive_limit: i64 = target.try_get("drive_limit")?;
        let service_limit: Option<i64> = target.try_get("service_limit")?;
        let destination_kind: String = target.try_get("destination_kind")?;
        let destination_chat_id: Option<i64> = target.try_get("destination_chat_id")?;
        let effective_target_id: i64 = target.try_get("effective_target_id")?;
        if let Some(same) = db::query!(
            "SELECT drive_id={drive} AND generation={generation}
            AND telegram_account_id={telegram} AND dc_id={dc}
            AND destination_kind={destination_kind} AND effective_target_id={effective_target_id}
            AND grant_id IS NOT DISTINCT FROM {grant_id}::bigint
            FROM managed_telegram_uploads WHERE transfer_id={id}"
        )
        .scalar::<bool>()
        .await?
        {
            return if same { Ok(()) } else { Err(laravel::abort(409)) };
        }
        if db::query!("SELECT EXISTS(SELECT 1 FROM telegram_upload_bindings WHERE transfer_id={id})")
            .scalar::<bool>()
            .await?
            != Some(false)
        {
            return Err(laravel::abort(409));
        }
        let fits = db::query!(
            "SELECT COALESCE(SUM(q.total_bytes) FILTER(WHERE b.drive_id={drive}),0)+{size}<={drive_limit}
            AND ({service_limit}::bigint IS NULL OR COALESCE(SUM(q.total_bytes),0)+{size}<={service_limit})
            FROM storage_quota_charges q LEFT JOIN managed_telegram_uploads b ON b.transfer_id=q.transfer_id
            WHERE q.session_id={session}"
        )
        .scalar::<bool>()
        .await?;
        if fits != Some(true) {
            return Err(quota::QuotaExceeded.into());
        }
        quota::admit(owner, size).await?;
        db::query!(
            "INSERT INTO managed_telegram_uploads
            (transfer_id,user_id,drive_id,generation,managed_account_id,session_id,telegram_account_id,peer_id,dc_id,destination_kind,destination_chat_id,effective_target_id,grant_id)
            VALUES ({id},{owner},{drive},{generation},{account},{session},{telegram},{peer},{dc},{destination_kind},{destination_chat_id},{effective_target_id},{grant_id})"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await
}

// Revocation locks the pairing before the drive. The drive row already fences
// revocation, so never acquire a pairing lock after locking the drive here.
async fn lock_target(
    actor: i64,
    drive: i64,
    size: i64,
    require_write: bool,
) -> laravel::Result<(db::Row, Option<i64>)> {
    let row = db::query!(
        "SELECT a.owner_user_id, d.user_id AS drive_owner_id, d.generation, d.managed_account_id,
                d.service_session_id, d.peer_id, d.destination_kind, d.destination_chat_id,
                d.effective_target_id,
                LEAST(d.quota_bytes, a.quota_mib * 1048576) AS drive_limit,
                a.telegram_account_id, s.verified_home_dc, s.quota_bytes AS service_limit,
                CASE WHEN d.user_id={actor} THEN NULL::bigint ELSE g.id END AS grant_id
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
         JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id AND s.telegram_account_id=a.telegram_account_id
         JOIN account_administrators admin ON admin.user_id=a.owner_user_id
         JOIN users u ON u.id=admin.user_id
         JOIN users drive_owner ON drive_owner.id=d.user_id
         JOIN users actor_user ON actor_user.id={actor}
         JOIN managed_telegram_pairings p ON p.id=d.pairing_id AND p.user_id=d.user_id AND p.peer_id=d.peer_id
              AND p.managed_account_id=a.id AND p.service_session_id=s.id
         LEFT JOIN managed_telegram_group_grants g ON g.drive_id=d.id
              AND g.owner_user_id=d.user_id AND g.grantee_user_id={actor} AND g.state='active'
         WHERE d.id={drive} AND d.state='active' AND p.state='paired'
           AND (
               (d.user_id={actor} AND (
                   d.destination_kind='direct_user'
                   OR (d.destination_kind='channel' AND a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL)
                   OR (d.destination_kind='group' AND a.allow_group_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL)
               ))
               OR (
                   d.destination_kind='group' AND a.allow_group_drives
                   AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL
                   AND g.id IS NOT NULL
                   AND (NOT {require_write}::boolean OR g.role IN ('uploader','manager'))
                   AND (g.scope='family' OR EXISTS(
                       SELECT 1 FROM sharing_workspace_members wm
                       WHERE wm.workspace_id=g.workspace_id AND wm.user_id={actor}
                   ))
               )
           )
           AND a.state='pairing'
           AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
           AND drive_owner.email_verified_at IS NOT NULL AND drive_owner.suspended_at IS NULL
           AND actor_user.email_verified_at IS NOT NULL AND actor_user.suspended_at IS NULL
           AND s.kind='personal' AND NOT s.shared_enabled AND s.state='authorized' AND s.verified_home_dc IS NOT NULL
           AND s.invalid_session_at IS NULL AND s.dc_migration_required_at IS NULL AND s.authentication_required_at IS NULL
           AND {size} <= LEAST(d.max_file_bytes, a.max_file_mib * 1048576, s.max_upload_bytes)
         FOR UPDATE OF a, d FOR SHARE OF s, admin, u, drive_owner, actor_user"
    )
    .select_one()
    .await?
    .ok_or(ProviderError::Unavailable)?;

    let grant_id: Option<i64> = row.try_get("grant_id")?;
    if let Some(gid) = grant_id {
        let locked = db::query!(
            "SELECT id FROM managed_telegram_group_grants
             WHERE id={gid} AND drive_id={drive} AND grantee_user_id={actor} AND state='active'
             FOR SHARE"
        )
        .scalar::<i64>()
        .await?;
        if locked.is_none() {
            return Err(ProviderError::Unavailable.into());
        }
    }
    Ok((row, grant_id))
}

/// Ephemeral routing information only. Re-resolve for each worker attempt.
pub struct ManagedDestination {
    pub service_owner: i64,
    pub session: i64,
    pub account: i64,
    pub peer: i64,
    pub dc: i32,
    pub generation: i64,
    pub destination_kind: String,
    pub destination_chat_id: Option<i64>,
}

impl ManagedDestination {
    pub fn destination(&self) -> laravel::Result<UploadDestination> {
        match self.destination_kind.as_str() {
            "direct_user" => Ok(UploadDestination::DirectUser(self.peer)),
            "channel" => {
                let chat_id = self.destination_chat_id.ok_or(ProviderError::ScopeMismatch)?;
                UploadDestination::from_db("channel", Some(chat_id))
            }
            "group" => {
                let chat_id = self.destination_chat_id.ok_or(ProviderError::ScopeMismatch)?;
                UploadDestination::from_db("group", Some(chat_id))
            }
            _ => Err(ProviderError::ScopeMismatch.into()),
        }
    }
}

/// Reject stale reservations even when the original transfer is still queued.
pub async fn resolve(actor: &User, transfer: UploadId) -> laravel::Result<ManagedDestination> {
    let owner = require_verified_owner(actor).await?;
    resolve_for_owner(owner, transfer).await
}

pub(crate) async fn resolve_for_owner(owner: i64, transfer: UploadId) -> laravel::Result<ManagedDestination> {
    let id = transfer.get();
    db::transaction(async |_| {
        let binding = db::query!(
            "SELECT b.*, t.total_bytes,
                    (t.state='completed' AND EXISTS(SELECT 1 FROM storage_objects o WHERE o.id=t.id AND o.user_id=t.user_id)) AS verified_object
             FROM managed_telegram_uploads b
             JOIN upload_transfers t ON (t.id,t.user_id)=(b.transfer_id,b.user_id)
             WHERE b.transfer_id={id} AND b.user_id={owner}
               AND t.tus_terminated_at IS NULL AND t.state NOT IN ('cancelled','failed')
             FOR SHARE OF b, t"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let verified_object: bool = binding.try_get("verified_object")?;
        let (target, resolved_grant_id) =
            lock_target(owner, binding.try_get("drive_id")?, binding.try_get("total_bytes")?, !verified_object)
                .await?;
        let destination = ManagedDestination {
            service_owner: target.try_get("owner_user_id")?,
            session: target.try_get("service_session_id")?,
            account: target.try_get("telegram_account_id")?,
            peer: target.try_get("peer_id")?,
            dc: target.try_get("verified_home_dc")?,
            generation: target.try_get("generation")?,
            destination_kind: target.try_get("destination_kind")?,
            destination_chat_id: target.try_get("destination_chat_id")?,
        };
        let generation_matches = destination.generation == binding.try_get::<i64>("generation")?;
        if destination.session != binding.try_get::<i64>("session_id")?
            || destination.account != binding.try_get::<i64>("telegram_account_id")?
            || destination.peer != binding.try_get::<i64>("peer_id")?
            || destination.dc != binding.try_get::<i32>("dc_id")?
            || destination.destination_kind != binding.try_get::<String>("destination_kind")?
            || destination.destination_chat_id != binding.try_get::<Option<i64>>("destination_chat_id")?
            || resolved_grant_id != binding.try_get::<Option<i64>>("grant_id")?
            || (!verified_object && !generation_matches)
        {
            return Err(laravel::abort(409));
        }
        Ok(destination)
    })
    .await
}

#[cfg(feature = "grammers-client")]
#[derive(Clone, Copy, Debug)]
pub(crate) struct ManagedChannelTarget {
    pub drive_id: i64,
    pub service_session_id: i64,
    pub beneficiary_peer_id: i64,
    pub destination_chat_id: i64,
    pub is_group: bool,
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn channel_verification_target(
    owner: i64,
    transfer: UploadId,
) -> laravel::Result<Option<ManagedChannelTarget>> {
    let id = transfer.get();
    let row = db::query!(
        "SELECT drive_id, session_id, peer_id, destination_kind, destination_chat_id
         FROM managed_telegram_uploads
         WHERE transfer_id={id} AND user_id={owner} AND destination_kind IN ('channel','group')"
    )
    .select_one()
    .await?;
    row.map(|r| {
        let kind: String = r.try_get("destination_kind")?;
        Ok(ManagedChannelTarget {
            drive_id: r.try_get("drive_id")?,
            service_session_id: r.try_get("session_id")?,
            beneficiary_peer_id: r.try_get("peer_id")?,
            destination_chat_id: r
                .try_get::<Option<i64>>("destination_chat_id")?
                .ok_or(ProviderError::ScopeMismatch)?,
            is_group: kind == "group",
        })
    })
    .transpose()
}

#[derive(Clone, serde::Serialize)]
pub(crate) struct ManagedDriveOption {
    pub id: String,
    pub label: String,
    pub destination_kind: String,
    pub destination_title: Option<String>,
}

pub(crate) async fn available_drives(owner: i64) -> laravel::Result<Vec<ManagedDriveOption>> {
    if !enabled() {
        return Ok(Vec::new());
    }
    let rows = db::query!(
        "SELECT DISTINCT d.id, d.label, d.destination_kind, d.destination_title,
                (d.destination_kind='direct_user') AS is_direct
         FROM managed_telegram_drives d
         JOIN managed_telegram_pairings p ON p.id=d.pairing_id
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
         JOIN account_administrators adm ON adm.user_id=a.owner_user_id
         JOIN users u ON u.id=adm.user_id
         JOIN users drive_owner ON drive_owner.id=d.user_id
         JOIN users actor_user ON actor_user.id={owner}
         JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id AND s.telegram_account_id=a.telegram_account_id
         WHERE EXISTS(SELECT 1 FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id)
           AND d.state='active' AND p.state='paired' AND a.state='pairing'
           AND (
               (d.user_id={owner} AND (
                   d.destination_kind='direct_user'
                   OR (d.destination_kind='channel' AND a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL)
                   OR (d.destination_kind='group' AND a.allow_group_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL)
               ))
               OR (
                   d.destination_kind='group' AND a.allow_group_drives
                   AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL
                   AND EXISTS(
                       SELECT 1 FROM managed_telegram_group_grants g
                       WHERE g.drive_id=d.id AND g.owner_user_id=d.user_id
                         AND g.grantee_user_id={owner} AND g.state='active'
                         AND g.role IN ('uploader','manager')
                         AND (g.scope='family' OR EXISTS(
                             SELECT 1 FROM sharing_workspace_members wm
                             WHERE wm.workspace_id=g.workspace_id AND wm.user_id={owner}
                         ))
                   )
               )
           )
           AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
           AND drive_owner.email_verified_at IS NOT NULL AND drive_owner.suspended_at IS NULL
           AND actor_user.email_verified_at IS NOT NULL AND actor_user.suspended_at IS NULL
           AND s.kind='personal' AND NOT s.shared_enabled AND s.state='authorized' AND s.verified_home_dc IS NOT NULL
           AND s.invalid_session_at IS NULL AND s.dc_migration_required_at IS NULL AND s.authentication_required_at IS NULL
         ORDER BY is_direct DESC, d.id ASC"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(ManagedDriveOption {
                id: r.try_get::<i64>("id")?.to_string(),
                label: r.try_get("label")?,
                destination_kind: r.try_get("destination_kind")?,
                destination_title: r.try_get("destination_title")?,
            })
        })
        .collect()
}

pub(crate) async fn available_drive(owner: i64) -> laravel::Result<Option<ManagedDriveOption>> {
    Ok(available_drives(owner).await?.into_iter().next())
}

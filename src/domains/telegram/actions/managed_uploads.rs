//! A managed reservation never confers access to the administrator's personal session.
use super::connections::require_verified_owner;
use crate::{
    domains::{catalog, storage::quota, transfers::durable::UploadId},
    models::User,
};
use laravel::db;

/// Only a beneficiary can reserve a fresh, unbound TUS transfer.
/// No request-provided peer, account ID or session ID enters the binding.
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
        let target = lock_target(owner, drive, size).await?;
        let generation: i64 = target.try_get("generation")?;
        let account: i64 = target.try_get("managed_account_id")?;
        let session: i64 = target.try_get("service_session_id")?;
        let telegram: i64 = target.try_get("telegram_account_id")?;
        let peer: i64 = target.try_get("peer_id")?;
        let dc: i32 = target.try_get("verified_home_dc")?;
        let drive_limit: i64 = target.try_get("drive_limit")?;
        let service_limit: Option<i64> = target.try_get("service_limit")?;
        if let Some(same) = db::query!(
            "SELECT drive_id={drive} AND generation={generation}
            AND telegram_account_id={telegram} AND dc_id={dc} FROM managed_telegram_uploads WHERE transfer_id={id}"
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
            (transfer_id,user_id,drive_id,generation,managed_account_id,session_id,telegram_account_id,peer_id,dc_id)
            VALUES ({id},{owner},{drive},{generation},{account},{session},{telegram},{peer},{dc})"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await
}

// Revocation locks the pairing before the drive. The drive row already fences
// revocation, so never acquire a pairing lock after locking the drive here.
async fn lock_target(owner: i64, drive: i64, size: i64) -> laravel::Result<db::Row> {
    db::query!("SELECT a.owner_user_id,d.generation,d.managed_account_id,d.service_session_id,d.peer_id,
                LEAST(d.quota_bytes,a.quota_mib*1048576) AS drive_limit,
                a.telegram_account_id,s.verified_home_dc,s.quota_bytes AS service_limit
            FROM managed_telegram_drives d
            JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
            JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id AND s.telegram_account_id=a.telegram_account_id
            JOIN account_administrators admin ON admin.user_id=a.owner_user_id
            JOIN users u ON u.id=admin.user_id
            JOIN users beneficiary ON beneficiary.id=d.user_id
            JOIN managed_telegram_pairings p ON p.id=d.pairing_id AND p.user_id=d.user_id AND p.peer_id=d.peer_id
                AND p.managed_account_id=a.id AND p.service_session_id=s.id
            WHERE d.id={drive} AND d.user_id={owner} AND d.state='active' AND p.state='paired'
              AND a.state='pairing' AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
              AND beneficiary.suspended_at IS NULL AND beneficiary.email_verified_at IS NOT NULL
              AND s.kind='personal' AND NOT s.shared_enabled AND s.state='authorized' AND s.verified_home_dc IS NOT NULL
              AND s.invalid_session_at IS NULL AND s.dc_migration_required_at IS NULL AND s.authentication_required_at IS NULL
              AND {size}<=LEAST(d.max_file_bytes,a.max_file_mib*1048576,s.max_upload_bytes)
            FOR UPDATE OF a,d FOR SHARE OF s,admin,u,beneficiary").select_one().await?.ok_or_else(||laravel::abort(403))
}

/// Ephemeral routing information only. Re-resolve for each worker attempt.
pub struct ManagedDestination {
    pub service_owner: i64,
    pub session: i64,
    pub account: i64,
    pub peer: i64,
    pub dc: i32,
    pub generation: i64,
}

/// Reject stale reservations even when the original transfer is still queued.
pub async fn resolve(actor: &User, transfer: UploadId) -> laravel::Result<ManagedDestination> {
    let owner = require_verified_owner(actor).await?;
    let id = transfer.get();
    db::transaction(async |_| {
        let binding = db::query!(
            "SELECT b.*,t.total_bytes FROM managed_telegram_uploads b
             JOIN upload_transfers t ON (t.id,t.user_id)=(b.transfer_id,b.user_id)
             WHERE b.transfer_id={id} AND b.user_id={owner}
               AND t.tus_terminated_at IS NULL AND t.state NOT IN ('cancelled','failed')
             FOR SHARE OF b,t"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let target = lock_target(owner, binding.try_get("drive_id")?, binding.try_get("total_bytes")?).await?;
        let destination = ManagedDestination {
            service_owner: target.try_get("owner_user_id")?,
            session: target.try_get("service_session_id")?,
            account: target.try_get("telegram_account_id")?,
            peer: target.try_get("peer_id")?,
            dc: target.try_get("verified_home_dc")?,
            generation: target.try_get("generation")?,
        };
        if destination.session != binding.try_get::<i64>("session_id")?
            || destination.account != binding.try_get::<i64>("telegram_account_id")?
            || destination.peer != binding.try_get::<i64>("peer_id")?
            || destination.dc != binding.try_get::<i32>("dc_id")?
            || destination.generation != binding.try_get::<i64>("generation")?
        {
            return Err(laravel::abort(409));
        }
        Ok(destination)
    })
    .await
}

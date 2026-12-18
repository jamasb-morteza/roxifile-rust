//! PostgreSQL upload checkpoint operations. These are internal worker APIs,
//! not HTTP authorization or proof of a remote operation or durable spool write.
mod finalization;
pub mod pipeline;
pub mod recovery;
pub mod spool;
pub use finalization::*;

use super::{ByteCount, FileSize, Generation, PartClaim, PartIndex, PartPlan, Sha256Digest};
use laravel::db::{self, Row};
use std::num::{NonZeroU32, NonZeroU64};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DurableError {
    #[error("invalid upload configuration")]
    InvalidConfiguration,
    #[error("upload missing, lease expired, ownership changed or state disallows operation")]
    NotOwned,
    #[error("ingress checkpoint conflict")]
    IngressConflict,
    #[error("part is outside the committed forwarding window")]
    OutsideWindow,
    #[error("part claim is stale, acknowledged or has a different digest")]
    ClaimConflict,
    #[error("invalid persisted upload checkpoint")]
    CorruptCheckpoint,
}

/// A provider reply was observed, but its durable checkpoint could not be
/// confirmed. Never interpret this as a failed or absent remote operation.
#[derive(Debug, Error)]
#[error("Database checkpoint could not be confirmed; reconcile durable state before retrying")]
pub struct DatabaseCheckpoint;

pub(crate) fn database_failure(error: &laravel::Error) -> bool {
    error.downcast_ref::<DatabaseCheckpoint>().is_some()
        || error.downcast_ref::<db::DatabaseError>().is_some()
        || error.downcast_ref::<db::QueryError>().is_some()
        || error.downcast_ref::<db::AfterCommitError>().is_some()
}

/// Exactly one repeat of an idempotent, fenced database write. The caller
/// must supply only a DB operation, never a provider RPC or new claim.
pub(crate) async fn confirm_checkpoint<T, F: std::future::Future<Output = laravel::Result<T>>>(
    mut write: impl FnMut() -> F,
) -> laravel::Result<T> {
    match write().await {
        Err(error)
            if db::is_lost_connection(&error)
                || matches!(
                    error.downcast_ref::<db::DatabaseError>(),
                    Some(db::DatabaseError::PoolTimedOut)
                )
                || error.downcast_ref::<db::AfterCommitError>().is_some() =>
        {
            write().await.map_err(|_| DatabaseCheckpoint.into())
        }
        Err(error) if database_failure(&error) => Err(DatabaseCheckpoint.into()),
        result => result,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadId(i64);

impl UploadId {
    pub fn from_db(value: i64) -> Result<Self, DurableError> {
        if value <= 0 {
            return Err(DurableError::InvalidConfiguration);
        }
        Ok(Self(value))
    }
    pub const fn get(self) -> i64 {
        self.0
    }
}

#[derive(Debug, Clone)]
pub struct UploadLease {
    id: UploadId,
    user_id: i64,
    owner: String,
    generation: Generation,
    fence: i64,
}

impl UploadLease {
    pub const fn fence(&self) -> i64 {
        self.fence
    }
    pub const fn generation(&self) -> Generation {
        self.generation
    }
}

/// Independent browser-ingress ownership. It never replaces the Telegram worker lease.
#[derive(Debug, Clone)]
pub struct IngressLease {
    pub(super) id: UploadId,
    pub(super) user_id: i64,
    pub(super) owner: String,
    pub(super) fence: i64,
}

#[derive(Debug, Clone)]
pub struct TusInfo {
    pub id: UploadId,
    pub total: ByteCount,
    pub offset: ByteCount,
    pub expires_at: i64,
    pub metadata: String,
    pub expired: bool,
    pub terminated: bool,
    pub state: String,
    pub protected_registration: bool,
    pub(crate) protected_source_sha256: Option<String>,
    pub(crate) protected_prefix_sha256: Option<String>,
    pub(crate) protected_resume_legacy: bool,
    pub(crate) protected_policy_valid: bool,
}

/// A callback must carry the transfer and fence assigned at dispatch time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DurablePartClaim {
    transfer: UploadId,
    fence: i64,
    part: PartClaim,
}

impl DurablePartClaim {
    pub const fn attempt(self) -> NonZeroU64 {
        self.part.attempt
    }
    pub const fn generation(self) -> Generation {
        self.part.generation
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DurableProgress {
    pub total: ByteCount,
    pub ingress: ByteCount,
    pub confirmed: ByteCount,
    pub generation: Generation,
}

fn positive_generation(value: i64) -> laravel::Result<Generation> {
    Ok(Generation::new(
        u64::try_from(value).map_err(|_| DurableError::CorruptCheckpoint)?,
    )?)
}

fn progress(row: &Row) -> laravel::Result<DurableProgress> {
    Ok(DurableProgress {
        total: ByteCount::from_db(row.try_get("total_bytes")?)?,
        ingress: ByteCount::from_db(row.try_get("ingress_bytes")?)?,
        confirmed: ByteCount::from_db(row.try_get("confirmed_bytes")?)?,
        generation: positive_generation(row.try_get("generation")?)?,
    })
}

/// The caller must authorize the user and choose provider limits before creating an upload.
pub async fn create(
    user_id: i64,
    size: FileSize,
    part_size: NonZeroU32,
    provider_limit: NonZeroU32,
    width: NonZeroU32,
) -> laravel::Result<UploadId> {
    if user_id <= 0 || width.get() > 1024 {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let plan = PartPlan::new(size.bytes(), part_size, provider_limit)?;
    let total = size.to_db();
    let part_size = i64::from(part_size.get());
    let count = i64::from(plan.part_count());
    let width = i32::try_from(width.get()).map_err(|_| DurableError::InvalidConfiguration)?;
    let id = db::query!("INSERT INTO upload_transfers (user_id,total_bytes,part_size,part_count,window_width) VALUES ({user_id},{total},{part_size},{count},{width}) RETURNING id")
        .insert_returning_id().await?.ok_or(DurableError::CorruptCheckpoint)?;
    Ok(UploadId::from_db(id)?)
}

pub async fn read_progress(user_id: i64, id: UploadId) -> laravel::Result<DurableProgress> {
    let id = id.0;
    let row = db::query!("SELECT total_bytes,ingress_bytes,confirmed_bytes,generation FROM upload_transfers WHERE id={id} AND user_id={user_id}")
        .select_one().await?.ok_or(DurableError::NotOwned)?;
    progress(&row)
}

/// Acquisition increments a durable fence. Expiry is not proof the old remote worker stopped.
pub async fn acquire(user_id: i64, id: UploadId, owner: &str, ttl_seconds: i32) -> laravel::Result<UploadLease> {
    if owner.is_empty() || owner.len() > 128 || !(1..=300).contains(&ttl_seconds) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let id_value = id.0;
    let row = db::query!("UPDATE upload_transfers SET fence=fence+1, lease_owner={owner}, lease_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl_seconds} AS double precision)), state='transferring', retry_at=NULL, updated_at=clock_timestamp() WHERE id={id_value} AND user_id={user_id} AND protected_header IS NULL AND (state IN ('queued','transferring') OR (state='retry_waiting' AND retry_at <= clock_timestamp())) AND (NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at > clock_timestamp()))) AND (lease_owner IS NULL OR (lease_expires_at <= clock_timestamp() AND NOT EXISTS (SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id=upload_transfers.id))) RETURNING fence,generation")
        .update_returning().await?.ok_or(DurableError::NotOwned)?;
    Ok(UploadLease {
        id,
        user_id,
        owner: owner.to_owned(),
        generation: positive_generation(row.try_get("generation")?)?,
        fence: row.try_get("fence")?,
    })
}

/// Resolve an opaque TUS URL only within the authenticated owner's rows.
pub async fn tus_info(user_id: i64, public_id: &str) -> laravel::Result<TusInfo> {
    let row = db::query!("SELECT id,total_bytes,ingress_bytes,tus_metadata,floor(extract(epoch FROM tus_expires_at))::bigint AS expires_at,((ingress_bytes<total_bytes OR protected_header IS NOT NULL) AND tus_expires_at <= clock_timestamp()) AS expired,(tus_terminated_at IS NOT NULL) AS terminated,state,protected_header IS NOT NULL AS protected_registration,encode(expected_ciphertext_sha256,'hex') AS protected_source_sha256,encode(protected_committed_sha256,'hex') AS protected_prefix_sha256,protected_resume_legacy,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id AND s.telegram_account_id=b.account_id
            WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.kind='personal'
            AND s.protected_upload_mode=CASE WHEN upload_transfers.protected_metadata IS NOT NULL THEN 'contents_and_metadata' ELSE 'contents' END) AS protected_policy_valid
        FROM upload_transfers WHERE user_id={user_id} AND tus_id=CAST({public_id} AS uuid) AND tus_enabled")
        .select_one().await?.ok_or(DurableError::NotOwned)?;
    Ok(TusInfo {
        id: UploadId::from_db(row.try_get("id")?)?,
        total: ByteCount::from_db(row.try_get("total_bytes")?)?,
        offset: ByteCount::from_db(row.try_get("ingress_bytes")?)?,
        expires_at: row.try_get("expires_at")?,
        metadata: row.try_get("tus_metadata")?,
        expired: row.try_get("expired")?,
        terminated: row.try_get("terminated")?,
        state: row.try_get("state")?,
        protected_registration: row.try_get("protected_registration")?,
        protected_source_sha256: row.try_get("protected_source_sha256")?,
        protected_prefix_sha256: row.try_get("protected_prefix_sha256")?,
        protected_resume_legacy: row.try_get("protected_resume_legacy")?,
        protected_policy_valid: row.try_get("protected_policy_valid")?,
    })
}

/// Acquire a short-lived ingress fence without touching the independent worker fence.
pub async fn acquire_ingress(user_id: i64, id: UploadId, ttl_seconds: i32) -> laravel::Result<IngressLease> {
    acquire_ingress_kind(user_id, id, ttl_seconds, false).await
}

/// Explicit experimental ingress path. Never let the ordinary ingress
/// admission silently accept a protected reservation.
pub(crate) async fn acquire_protected_ingress(
    user_id: i64,
    id: UploadId,
    ttl_seconds: i32,
) -> laravel::Result<IngressLease> {
    acquire_ingress_kind(user_id, id, ttl_seconds, true).await
}

async fn acquire_ingress_kind(
    user_id: i64,
    id: UploadId,
    ttl_seconds: i32,
    protected: bool,
) -> laravel::Result<IngressLease> {
    if !(1..=300).contains(&ttl_seconds) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let key = id.0;
    let row = db::query!("UPDATE upload_transfers SET ingress_fence=ingress_fence+1,ingress_lease_owner=gen_random_uuid()::text,ingress_lease_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl_seconds} AS double precision)),updated_at=clock_timestamp() WHERE id={key} AND user_id={user_id} AND (protected_header IS NOT NULL)={protected} AND (NOT {protected} OR (ingress_bytes<total_bytes AND EXISTS(
        SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id AND s.telegram_account_id=b.account_id
        WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.kind='personal'
        AND s.protected_upload_mode=CASE WHEN upload_transfers.protected_metadata IS NOT NULL THEN 'contents_and_metadata' ELSE 'contents' END))) AND tus_enabled AND tus_terminated_at IS NULL AND tus_expires_at>clock_timestamp() AND state IN ('queued','transferring','retry_waiting') AND (ingress_lease_expires_at IS NULL OR ingress_lease_expires_at<=clock_timestamp()) RETURNING ingress_fence,ingress_lease_owner")
        .update_returning().await?.ok_or(DurableError::NotOwned)?;
    Ok(IngressLease {
        id,
        user_id,
        fence: row.try_get("ingress_fence")?,
        owner: row.try_get("ingress_lease_owner")?,
    })
}

/// Release only this ingress owner/fence. A stale request cannot clear a successor's lease.
pub async fn release_ingress(lease: &IngressLease) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    db::query!("UPDATE upload_transfers SET ingress_lease_owner=NULL,ingress_lease_expires_at=NULL,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND ingress_fence={fence} AND ingress_lease_owner={owner}")
        .update().await?;
    Ok(())
}

/// Fences both sides and makes a TUS resource unavailable immediately. Physical spool cleanup
/// remains deferred until the existing worker cancellation-drain protocol settles.
pub async fn terminate_tus(user_id: i64, id: UploadId) -> laravel::Result<()> {
    let key = id.0;
    let changed = db::query!("UPDATE upload_transfers SET tus_terminated_at=clock_timestamp(),ingress_fence=ingress_fence+1,ingress_lease_owner=NULL,ingress_lease_expires_at=NULL,
        fence=CASE WHEN state IN ('cancellation_requested','completed','cancelled','failed') THEN fence ELSE fence+1 END,
        lease_owner=CASE WHEN state IN ('cancellation_requested','completed','cancelled','failed') THEN lease_owner END,
        lease_expires_at=CASE WHEN state IN ('cancellation_requested','completed','cancelled','failed') THEN lease_expires_at END,
        state=CASE WHEN state IN ('cancellation_requested','completed','cancelled','failed') THEN state ELSE 'cancellation_requested' END,
        updated_at=clock_timestamp() WHERE id={key} AND user_id={user_id} AND tus_enabled AND tus_terminated_at IS NULL
        AND (state IN ('cancellation_requested','completed','cancelled','failed')
            OR (publication_key IS NULL AND state IN ('queued','transferring','paused','retry_waiting','ready_to_publish')))")
        .update().await?;
    if changed == 1 {
        return Ok(());
    }
    let already = db::query!("SELECT tus_terminated_at IS NOT NULL FROM upload_transfers WHERE id={key} AND user_id={user_id} AND tus_enabled")
        .scalar::<bool>().await?;
    if already == Some(true) {
        return Ok(());
    }
    Err(DurableError::NotOwned.into())
}

/// Bounded, idempotent expiration of incomplete browser ingress. This only
/// requests cancellation; settlement and physical spool cleanup still need
/// their own proof of drain. SKIP LOCKED allows concurrent scheduler runners
/// without interrupting an active transaction.
pub async fn expire_incomplete_tus() -> laravel::Result<u64> {
    db::query!(
        "WITH expired AS (
        SELECT id FROM upload_transfers
        WHERE tus_enabled AND tus_terminated_at IS NULL
          AND (ingress_bytes<total_bytes OR protected_header IS NOT NULL) AND tus_expires_at<=clock_timestamp()
          AND publication_key IS NULL AND spool_state='retained'
          AND state IN ('queued','transferring','paused','retry_waiting')
        ORDER BY tus_expires_at,id LIMIT 64 FOR UPDATE SKIP LOCKED
    )
    UPDATE upload_transfers t SET tus_terminated_at=clock_timestamp(),
        state='cancellation_requested',ingress_fence=ingress_fence+1,
        ingress_lease_owner=NULL,ingress_lease_expires_at=NULL,
        fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,
        updated_at=clock_timestamp()
    FROM expired WHERE t.id=expired.id"
    )
    .update()
    .await
}

async fn locked_ingress(lease: &IngressLease) -> laravel::Result<Row> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    db::query!("SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,part_size,part_count,window_width,provider_upload_id,ingress_integrity,protected_header,expected_ciphertext_sha256,protected_committed_sha256,protected_resume_legacy,spool_key::text AS spool_key FROM upload_transfers WHERE id={id} AND user_id={user} AND tus_enabled AND tus_terminated_at IS NULL AND tus_expires_at>clock_timestamp() AND ingress_fence={fence} AND ingress_lease_owner={owner} AND ingress_lease_expires_at>clock_timestamp() AND state IN ('queued','transferring','retry_waiting') AND spool_key IS NOT NULL FOR UPDATE")
        .select_one().await?.ok_or_else(|| DurableError::NotOwned.into())
}

async fn persist_ingress(
    lease: &IngressLease,
    ingress: ByteCount,
    digests: &[spool::SourcePartDigest],
    protected_digest: Option<[u8; 32]>,
    protected_prefix_digest: Option<[u8; 32]>,
) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    let ingress = ingress.to_db();
    let protected_size_verified = protected_digest.is_some();
    let digest = protected_digest.as_ref().map(|d| d.as_slice());
    let prefix_digest = protected_prefix_digest.as_ref().map(|d| d.as_slice());
    for part in digests {
        let index = i64::from(part.index);
        let start = i64::try_from(part.start).map_err(|_| DurableError::CorruptCheckpoint)?;
        let end = i64::try_from(part.end).map_err(|_| DurableError::CorruptCheckpoint)?;
        let digest = part.digest.as_slice();
        let inserted = db::query!("INSERT INTO upload_source_part_digests (transfer_id,part_index,start_byte,end_byte,digest) SELECT {id},{index},{start},{end},{digest} WHERE EXISTS (SELECT 1 FROM upload_transfers WHERE id={id} AND user_id={user} AND ingress_integrity='verified') ON CONFLICT (transfer_id,part_index) DO NOTHING")
            .update().await?;
        if inserted != 1 {
            return Err(DurableError::CorruptCheckpoint.into());
        }
    }
    let changed = db::query!("UPDATE upload_transfers SET ingress_bytes={ingress},protected_committed_sha256={prefix_digest},protected_size_verified_at=CASE WHEN {protected_size_verified} THEN clock_timestamp() ELSE protected_size_verified_at END,protected_verified_sha256=COALESCE({digest},protected_verified_sha256),protected_checksum_verified_at=CASE WHEN {protected_size_verified} THEN clock_timestamp() ELSE protected_checksum_verified_at END,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND ingress_fence={fence} AND ingress_lease_owner={owner} AND ingress_lease_expires_at>clock_timestamp() AND tus_enabled AND tus_terminated_at IS NULL AND tus_expires_at>clock_timestamp() AND state IN ('queued','transferring','retry_waiting') AND ingress_bytes<={ingress} AND confirmed_bytes<={ingress}")
        .update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

async fn locked(lease: &UploadLease) -> laravel::Result<Row> {
    lock_progress(lease, false).await
}

async fn lock_progress(lease: &UploadLease, admitted_ack: bool) -> laravel::Result<Row> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    db::query!("SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,part_size,part_count,window_width,
        provider_upload_id,tus_enabled,ingress_integrity,retry_count,spool_key::text AS spool_key
        FROM upload_transfers WHERE id={id} AND user_id={user} AND generation={generation}
        AND ((state='transferring' AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp()
            AND ({admitted_ack} OR NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at>clock_timestamp()))))
            OR ({admitted_ack} AND state='cancellation_requested' AND fence-1={fence}
                AND lease_owner IS NULL AND publication_key IS NULL AND spool_key IS NOT NULL AND spool_state='retained'))
        FOR UPDATE")
        .select_one().await?.ok_or_else(|| DurableError::NotOwned.into())
}

/// Check the lease again at the last write, rolling back earlier ledger writes on expiry.
async fn persist(lease: &UploadLease, ingress: ByteCount, confirmed: ByteCount) -> laravel::Result<()> {
    let id = lease.id.0;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let ingress = ingress.to_db();
    let confirmed = confirmed.to_db();
    let changed = db::query!("UPDATE upload_transfers SET ingress_bytes={ingress},confirmed_bytes={confirmed},updated_at=clock_timestamp() WHERE id={id} AND generation={generation} AND fence={fence} AND lease_expires_at > clock_timestamp() AND state='transferring' AND (NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at > clock_timestamp())))").update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

/// Only call after the exact source bytes have been durably written to the spool.
pub async fn commit_ingress(
    lease: &UploadLease,
    expected: ByteCount,
    next: ByteCount,
) -> laravel::Result<DurableProgress> {
    db::transaction(async |_| {
        let row = locked(lease).await?;
        if row.try_get::<Option<String>>("spool_key")?.is_some() {
            return Err(DurableError::InvalidConfiguration.into());
        }
        let mut p = progress(&row)?;
        if p.ingress != expected || next < expected || next > p.total {
            return Err(DurableError::IngressConflict.into());
        }
        persist(lease, next, p.confirmed).await?;
        p.ingress = next;
        Ok(p)
    })
    .await
}

fn geometry(row: &Row, p: DurableProgress) -> laravel::Result<(PartPlan, u32, u32)> {
    let part_size = u32::try_from(row.try_get::<i64>("part_size")?)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or(DurableError::CorruptCheckpoint)?;
    let plan = PartPlan::new(p.total, part_size, NonZeroU32::MAX)?;
    if i64::from(plan.part_count()) != row.try_get::<i64>("part_count")? {
        return Err(DurableError::CorruptCheckpoint.into());
    }
    let cursor = plan.cursor(p.confirmed)?;
    let width = u32::try_from(row.try_get::<i32>("window_width")?).map_err(|_| DurableError::CorruptCheckpoint)?;
    Ok((plan, cursor, width))
}

/// Allocate a new attempt in PostgreSQL. Never dispatch before this transaction commits.
pub async fn claim(lease: &UploadLease, part: PartIndex, digest: Sha256Digest) -> laravel::Result<DurablePartClaim> {
    db::transaction(async |_| {
        let row=locked(lease).await?;
        let p=progress(&row)?;
        let (plan,cursor,width)=geometry(&row,p)?;
        if row.try_get::<Option<String>>("provider_upload_id")?.is_none() {
            return Err(DurableError::ClaimConflict.into());
        }
        let range=plan.part(part)?;
        if part.get() < cursor || part.get()-cursor >= width || range.end()>p.ingress {
            return Err(DurableError::OutsideWindow.into());
        }
        let id=lease.id.0;
        let generation=lease.generation.get() as i64;
        let fence=lease.fence;
        let index=i64::from(part.get());
        let start=range.start().to_db();
        let end=range.end().to_db();
        let bytes=digest.as_bytes().to_vec();
        // A verified TUS claim must match the immutable ingress evidence,
        // even if a caller bypasses read_part or the checkpoint changed after reading.
        if row.try_get::<bool>("tus_enabled")? && row.try_get::<String>("ingress_integrity")?=="verified" {
            let source=db::query!("SELECT start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} AND part_index={index}").select_one().await?.ok_or(spool::SpoolError::Corrupt)?;
            if source.try_get::<i64>("start_byte")?!=start || source.try_get::<i64>("end_byte")?!=end || source.try_get::<Vec<u8>>("digest")?!=bytes {
                return Err(spool::SpoolError::Corrupt.into());
            }
        }
        let previous=db::query!("SELECT digest FROM upload_transfer_parts WHERE transfer_id={id} AND part_index={index} AND generation < {generation} ORDER BY generation DESC LIMIT 1").scalar::<Vec<u8>>().await?;
        if previous.is_some_and(|previous| previous != bytes) {
            return Err(DurableError::ClaimConflict.into());
        }

        let telegram=crate::domains::telegram::provider::read(lease.user_id,lease.id).await?.is_some();
        let result=db::query!("INSERT INTO upload_transfer_parts (transfer_id,generation,part_index,start_byte,end_byte,digest,attempt,claim_fence) VALUES ({id},{generation},{index},{start},{end},{bytes},1,{fence}) ON CONFLICT (transfer_id,generation,part_index) DO UPDATE SET attempt=upload_transfer_parts.attempt+1,claim_fence=EXCLUDED.claim_fence,retry_evidence=NULL WHERE upload_transfer_parts.acknowledged_at IS NULL AND (NOT {telegram} OR upload_transfer_parts.retry_evidence IS NOT NULL) AND upload_transfer_parts.digest=EXCLUDED.digest AND upload_transfer_parts.start_byte=EXCLUDED.start_byte AND upload_transfer_parts.end_byte=EXCLUDED.end_byte RETURNING attempt")
            .insert_returning().await?.ok_or(DurableError::ClaimConflict)?;
        let attempt=result.try_get::<i64>("attempt")?;
        let attempt=u64::try_from(attempt).ok().and_then(NonZeroU64::new).ok_or(DurableError::CorruptCheckpoint)?;
        persist(lease,p.ingress,p.confirmed).await?;
        Ok(DurablePartClaim { transfer: lease.id, fence: lease.fence, part: PartClaim{generation:lease.generation,part,attempt,digest} })
    }).await
}

/// Acknowledge only the exact fenced attempt; fold the contiguous prefix atomically.
/// An already recorded ACK for this exact attempt is idempotent.
pub async fn acknowledge(lease: &UploadLease, claim: DurablePartClaim) -> laravel::Result<DurableProgress> {
    acknowledge_part(lease, claim, false).await
}

async fn acknowledge_part(
    lease: &UploadLease,
    claim: DurablePartClaim,
    admitted_ack: bool,
) -> laravel::Result<DurableProgress> {
    if claim.transfer != lease.id || claim.fence != lease.fence {
        return Err(DurableError::ClaimConflict.into());
    }
    let claim = claim.part;
    db::transaction(async |_| {
        let row=lock_progress(lease, admitted_ack).await?;
        let mut p=progress(&row)?;
        let (plan,cursor,_width)=geometry(&row,p)?;
        if claim.generation != lease.generation { return Err(DurableError::ClaimConflict.into()); }
        let id=lease.id.0;
        let generation=lease.generation.get() as i64;
        let fence=lease.fence;
        let index=i64::from(claim.part.get());
        let attempt=i64::try_from(claim.attempt.get()).map_err(|_| DurableError::ClaimConflict)?;
        let digest=claim.digest.as_bytes().to_vec();
        let count=db::query!("UPDATE upload_transfer_parts SET acknowledged_at=COALESCE(acknowledged_at,clock_timestamp()),retry_evidence=NULL WHERE transfer_id={id} AND generation={generation} AND part_index={index} AND attempt={attempt} AND claim_fence={fence} AND digest={digest}").update().await?;
        if count!=1 { return Err(DurableError::ClaimConflict.into()); }
        let lower=i64::from(cursor);
        // Admission is bounded by the current window, but previously admitted
        // ACKs can lie outside it after a width reduction. Fold the entire
        // contiguous admitted prefix, bounded by the maximum legal window.
        let upper=lower+1024;
        let rows=db::query!("SELECT part_index,start_byte,end_byte FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND acknowledged_at IS NOT NULL AND part_index >= {lower} AND part_index < {upper} ORDER BY part_index").select().await?;
        for (next, row) in (cursor..).zip(rows) {
            if row.try_get::<i64>("part_index")? != i64::from(next) { break; }
            let range=plan.part(PartIndex::new(next))?;
            if row.try_get::<i64>("start_byte")? != range.start().to_db() || row.try_get::<i64>("end_byte")? != range.end().to_db() || range.end()>p.ingress { return Err(DurableError::CorruptCheckpoint.into()); }
            p.confirmed=range.end();
        }
        if admitted_ack {
            // The row lock keeps the ACK checkpoint stable even if the TUS deadline elapsed.
            let confirmed = p.confirmed.to_db();
            let changed = db::query!("UPDATE upload_transfers SET confirmed_bytes={confirmed},updated_at=clock_timestamp()
                WHERE id={id} AND (state='cancellation_requested' OR lease_expires_at>clock_timestamp())")
                .update().await?;
            if changed != 1 { return Err(DurableError::NotOwned.into()); }
        } else {
            persist(lease,p.ingress,p.confirmed).await?;
        }
        Ok(p)
    }).await
}

/// Only the current, unexpired lease may be renewed.
pub async fn renew(lease: &UploadLease, ttl_seconds: i32) -> laravel::Result<()> {
    if !(1..=300).contains(&ttl_seconds) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed = db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl_seconds} AS double precision)),updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at > clock_timestamp() AND state IN ('transferring','ready_to_publish','publishing','verifying','needs_review','cancellation_requested') AND (state <> 'transferring' OR NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at > clock_timestamp())))").update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

/// Publication is a separate operation. Reaching this state never marks a file complete.
pub async fn mark_parts_ready(lease: &UploadLease) -> laravel::Result<()> {
    db::transaction(async |_| {
        let row=locked(lease).await?;
        let p=progress(&row)?;
        if p.confirmed != p.total { return Err(DurableError::IngressConflict.into()); }
        super::UploadState::Transferring.transition(super::UploadEvent::PartsReady)?;
        let id=lease.id.0;
        let fence=lease.fence;
        let generation=lease.generation.get() as i64;
        let (plan,_,_)=geometry(&row,p)?;
        let count=i64::from(plan.part_count());
        let size=row.try_get::<i64>("part_size")?;
        let total=p.total.to_db();
        let ledger=db::query!("SELECT count(*)={count} AND COALESCE(bool_and(acknowledged_at IS NOT NULL AND part_index<{count} AND start_byte=part_index*{size} AND end_byte=LEAST(start_byte+{size},{total})),true) FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation}").scalar::<bool>().await?;
        if ledger!=Some(true) {return Err(DurableError::CorruptCheckpoint.into());}
        let changed=db::query!("UPDATE upload_transfers SET state='ready_to_publish',updated_at=clock_timestamp() WHERE id={id} AND fence={fence} AND generation={generation} AND state='transferring' AND confirmed_bytes=total_bytes AND lease_expires_at > clock_timestamp()").update().await?;
        if changed != 1 { return Err(DurableError::NotOwned.into()); }
        Ok(())
    }).await
}

/// User authorization belongs to the calling action. Fencing stops new DB writes
/// from the previous worker, but does not prove its in-flight remote call stopped.
pub async fn request_cancellation(user_id: i64, id: UploadId) -> laravel::Result<()> {
    let id = id.0;
    let changed=db::query!("UPDATE upload_transfers SET state='cancellation_requested',fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,ingress_fence=ingress_fence+1,ingress_lease_owner=NULL,ingress_lease_expires_at=NULL,tus_terminated_at=CASE WHEN tus_enabled THEN COALESCE(tus_terminated_at,clock_timestamp()) ELSE tus_terminated_at END,updated_at=clock_timestamp() WHERE id={id} AND user_id={user_id} AND publication_key IS NULL AND state IN ('queued','transferring','paused','retry_waiting','ready_to_publish')").update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryClass {
    Network,
    Proxy,
    RateLimited,
    TemporaryProvider,
    Authentication,
    InvalidSession,
    DcMigration,
    ExpiredMultipart,
    Disk,
}

impl RetryClass {
    fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Proxy => "proxy",
            Self::RateLimited => "rate_limited",
            Self::TemporaryProvider => "temporary_provider",
            Self::Authentication => "authentication",
            Self::InvalidSession => "invalid_session",
            Self::DcMigration => "dc_migration",
            Self::ExpiredMultipart => "expired_multipart",
            Self::Disk => "disk",
        }
    }
}

/// Maximum automatic upload retries across all transient classes and generations.
pub const UPLOAD_RETRY_LIMIT: i32 = 5;

const UPLOAD_BACKOFF_CAP_SECONDS: u32 = 300;

/// Zero-based number of previously consumed retries. Saturation prevents
/// overflow even with old persisted counters. An explicit minimum delay
/// must never be shortened by the automatic backoff cap.
pub(crate) fn exponential_delay(base: u32, previous: u32, cap: u32) -> u32 {
    base.saturating_mul(2_u32.saturating_pow(previous)).min(cap.max(base))
}

/// Stable, domain-separated pseudo-random additive jitter. The same
/// operation/retry yields the same value after a restart; the persisted
/// deadline is never resampled by a scheduler. Never shorten the minimum
/// backoff or exceed the cap (an explicit base above the cap is retained).
#[derive(Clone, Copy)]
pub(crate) enum RetryLane {
    Upload,
    Cache,
    Verification,
}

pub(crate) fn jittered_delay_ms(lane: RetryLane, id: i64, previous: u32, base: u32, cap: u32) -> u64 {
    use sha2::{Digest, Sha256};
    let nominal = u64::from(exponential_delay(base, previous, cap)) * 1000;
    let ceiling = u64::from(cap.max(base)) * 1000;
    let spread = (nominal / 4).min(ceiling - nominal);
    if spread == 0 {
        return nominal;
    }
    let domain = match lane {
        RetryLane::Upload => b"upload".as_slice(),
        RetryLane::Cache => b"cache".as_slice(),
        RetryLane::Verification => b"verification".as_slice(),
    };
    let mut hash = Sha256::new();
    hash.update(b"roxifile:retry-jitter:v1:");
    hash.update(domain);
    hash.update(id.to_le_bytes());
    hash.update(previous.to_le_bytes());
    let digest = hash.finalize();
    let sample = u64::from_le_bytes(digest[..8].try_into().expect("SHA256 prefix"));
    nominal + sample % (spread + 1)
}

#[cfg(test)]
mod backoff_tests {
    use super::*;
    #[test]
    fn exponential_backoff_doubles_and_saturates_without_overflow() {
        assert_eq!(
            (0..5).map(|n| exponential_delay(5, n, 300)).collect::<Vec<_>>(),
            vec![5, 10, 20, 40, 80]
        );
        assert_eq!(
            (0..6).map(|n| exponential_delay(60, n, 900)).collect::<Vec<_>>(),
            vec![60, 120, 240, 480, 900, 900]
        );
        assert_eq!(exponential_delay(5, 6, 300), 300);
        assert_eq!(exponential_delay(5, u32::MAX, 300), 300);
        assert_eq!(exponential_delay(86400, u32::MAX, 300), 86400);
        assert_eq!(exponential_delay(u32::MAX, u32::MAX, u32::MAX), u32::MAX);
    }

    #[test]
    fn jitter_is_stable_bounded_and_spreads_distinct_operations() {
        use std::collections::BTreeSet;
        for (lane, base, cap) in [
            (RetryLane::Upload, 5, 300),
            (RetryLane::Cache, 60, 900),
            (RetryLane::Verification, 5, 30),
        ] {
            for attempt in [0, 1, 2, 3, 4, 5, 6, u32::MAX] {
                let nominal = u64::from(exponential_delay(base, attempt, cap)) * 1000;
                let maximum = (nominal + nominal / 4).min(u64::from(cap.max(base)) * 1000);
                let samples = (1..=128)
                    .map(|id| {
                        let value = jittered_delay_ms(lane, id, attempt, base, cap);
                        assert_eq!(value, jittered_delay_ms(lane, id, attempt, base, cap));
                        assert!((nominal..=maximum).contains(&value));
                        value
                    })
                    .collect::<BTreeSet<_>>();
                if maximum > nominal {
                    assert!(samples.len() > 64);
                }
            }
        }
        assert_eq!(jittered_delay_ms(RetryLane::Upload, 1, 99, 86400, 300), 86_400_000);
        assert_eq!(
            jittered_delay_ms(RetryLane::Cache, 1, u32::MAX, u32::MAX, u32::MAX),
            u64::from(u32::MAX) * 1000
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetrySchedule {
    Scheduled,
    Exhausted,
}

/// Persist replay permission only for the exact drained attempt with an
/// explicit retryable provider result or proven pre-dispatch failure.
/// Never use this for a lost response, timeout, or expired lease.
async fn authorize_part_retry(lease: &UploadLease, claim: DurablePartClaim, evidence: &str) -> laravel::Result<()> {
    if claim.transfer != lease.id || claim.fence != lease.fence || claim.part.generation != lease.generation {
        return Err(DurableError::ClaimConflict.into());
    }
    locked(lease).await?;
    let id = lease.id.0;
    let generation = lease.generation.get() as i64;
    let fence = lease.fence;
    let index = i64::from(claim.part.part.get());
    let attempt = i64::try_from(claim.part.attempt.get()).map_err(|_| DurableError::ClaimConflict)?;
    let digest = claim.part.digest.as_bytes().to_vec();
    let changed=db::query!("UPDATE upload_transfer_parts SET retry_evidence={evidence} WHERE transfer_id={id} AND generation={generation} AND part_index={index} AND claim_fence={fence} AND attempt={attempt} AND digest={digest} AND acknowledged_at IS NULL AND retry_evidence IS NULL").update().await?;
    if changed != 1 {
        return Err(DurableError::ClaimConflict.into());
    }
    Ok(())
}

async fn has_unknown_claim(id: i64, generation: i64) -> laravel::Result<bool> {
    db::query!("SELECT EXISTS(SELECT 1 FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND acknowledged_at IS NULL AND retry_evidence IS NULL)").scalar::<bool>().await?.ok_or(DurableError::CorruptCheckpoint.into())
}

/// Validate the durable contiguous cursor without treating a missing row
/// as a remote negative acknowledgement. A gap below confirmed is corruption.
async fn valid_ledger_prefix(id: i64, generation: i64, cursor: u32) -> laravel::Result<bool> {
    let cursor = i64::from(cursor);
    db::query!("SELECT (SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND part_index<{cursor} AND acknowledged_at IS NOT NULL)={cursor}
        AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND part_index={cursor} AND acknowledged_at IS NOT NULL)").scalar::<bool>().await?.ok_or(DurableError::CorruptCheckpoint.into())
}

/// Call only after outstanding work is drained. Budget consumption and
/// lease release are one fenced database transition; no caller-side budget
/// check can accidentally admit a sixth retry.
pub async fn schedule_retry(
    lease: &UploadLease,
    class: RetryClass,
    delay_seconds: i32,
) -> laravel::Result<RetrySchedule> {
    if !matches!(
        class,
        RetryClass::Network | RetryClass::Proxy | RetryClass::RateLimited | RetryClass::TemporaryProvider
    ) || !(1..=86400).contains(&delay_seconds)
    {
        return Err(DurableError::InvalidConfiguration.into());
    }
    db::transaction(async |_| {
        let row=locked(lease).await?;
        if crate::domains::telegram::provider::read(lease.user_id,lease.id).await?.is_some() && has_unknown_claim(lease.id.0,lease.generation.get() as i64).await? {
            return Err(DurableError::ClaimConflict.into());
        }
        let previous=u32::try_from(row.try_get::<i32>("retry_count")?).map_err(|_|DurableError::CorruptCheckpoint)?;
        let effective_delay_ms=if class==RetryClass::RateLimited {
            i64::from(delay_seconds)*1000
        } else {
            jittered_delay_ms(RetryLane::Upload,lease.id.0,previous,delay_seconds as u32,UPLOAD_BACKOFF_CAP_SECONDS) as i64
        };
        if class == RetryClass::RateLimited
            && let Some(b) = crate::domains::telegram::provider::read(lease.user_id, lease.id).await?
        {
            crate::domains::telegram::flood::record(crate::domains::telegram::provider::service_owner(b).await?,b.session_id,delay_seconds as u32).await?;
        }
        let id=lease.id.0;
        let user=lease.user_id;
        let owner=lease.owner.as_str();
        let fence=lease.fence;
        let generation=lease.generation.get() as i64;
        let class=class.as_str();
        let limit=UPLOAD_RETRY_LIMIT;
        let row=db::query!("UPDATE upload_transfers SET
            state=CASE WHEN retry_count<{limit} THEN 'retry_waiting' ELSE 'paused' END,
            retry_count=CASE WHEN retry_count<{limit} THEN retry_count+1 ELSE retry_count END,
            retry_class={class},
            manual_retry_fence=CASE WHEN retry_count>={limit} THEN fence+1 ELSE NULL END,
            retry_at=CASE WHEN retry_count<{limit} THEN GREATEST(retry_at,clock_timestamp()+(CAST({effective_delay_ms} AS double precision)*interval '1 millisecond')) ELSE NULL END,
            fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp()
            WHERE id={id} AND user_id={user} AND lease_owner={owner} AND fence={fence} AND generation={generation}
                AND state='transferring' AND lease_expires_at>clock_timestamp() RETURNING state")
            .update_returning().await?.ok_or(DurableError::NotOwned)?;
        match row.try_get::<String>("state")?.as_str(){
            "retry_waiting"=>Ok(RetrySchedule::Scheduled),
            "paused"=>Ok(RetrySchedule::Exhausted),
            _=>Err(DurableError::CorruptCheckpoint.into()),
        }
    }).await
}

/// The Telegram handle is canonical and tied to the immutable provider binding.
async fn validate_provider_handle(lease: &UploadLease, handle: &str) -> laravel::Result<()> {
    let binding = crate::domains::telegram::provider::read(lease.user_id, lease.id).await?;
    if let Some(binding) = binding {
        let (scope, raw) = handle.rsplit_once(':').ok_or(DurableError::ClaimConflict)?;
        let value = raw.parse::<i64>().map_err(|_| DurableError::InvalidConfiguration)?;
        if scope != binding.scope() || value == 0 || raw != value.to_string() {
            return Err(DurableError::ClaimConflict.into());
        }
    } else if handle.starts_with("telegram:") {
        return Err(DurableError::ClaimConflict.into());
    }
    Ok(())
}

/// Bind the temporary provider upload identifier once per generation.
/// The identifier is an opaque non-secret handle, not a session credential.
pub async fn bind_provider_upload(lease: &UploadLease, provider_id: &str) -> laravel::Result<()> {
    if provider_id.is_empty() || provider_id.len() > 256 {
        return Err(DurableError::InvalidConfiguration.into());
    }
    db::transaction(async |_| {
        locked(lease).await?;
        validate_provider_handle(lease, provider_id).await?;
        let id=lease.id.0;
        let fence=lease.fence;
        let generation=lease.generation.get() as i64;
        db::query!("INSERT INTO upload_provider_generations (transfer_id,generation,provider_upload_id) VALUES ({id},{generation},{provider_id}) ON CONFLICT (transfer_id,generation) DO NOTHING").insert().await?;
        let recorded=db::query!("SELECT provider_upload_id FROM upload_provider_generations WHERE transfer_id={id} AND generation={generation}").scalar::<String>().await?;
        if recorded.as_deref()!=Some(provider_id) { return Err(DurableError::ClaimConflict.into()); }
        let changed=db::query!("UPDATE upload_transfers SET provider_upload_id={provider_id},updated_at=clock_timestamp() WHERE id={id} AND fence={fence} AND generation={generation} AND state='transferring' AND lease_expires_at > clock_timestamp() AND (provider_upload_id IS NULL OR provider_upload_id={provider_id})").update().await?;
        if changed != 1 { return Err(DurableError::ClaimConflict.into()); }
        Ok(())
    }).await
}

/// Store explicit missing-part evidence against the exact generation/fence,
/// never erase the old ACK ledger or a publication intent.
pub(crate) async fn record_missing_multipart(
    lease: &UploadLease,
    index: u32,
    publication: bool,
) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let generation = lease.generation.get() as i64;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    let index = i64::from(index);
    db::transaction(async |_| {
        let provider=db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id} AND user_id={user}
            AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp()
            AND spool_state='retained' AND {index}<part_count AND provider_upload_id IS NOT NULL
            AND (({publication} AND state='publishing' AND publication_key IS NOT NULL AND telegram_message_id IS NULL)
                OR (NOT {publication} AND state='transferring' AND publication_key IS NULL))
            AND EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id={id} AND b.user_id={user}) FOR UPDATE")
            .scalar::<String>().await?.ok_or(DurableError::NotOwned)?;
        let recorded=db::query!("UPDATE upload_provider_generations SET missing_part_index=COALESCE(missing_part_index,{index}),
            missing_part_observed_at=COALESCE(missing_part_observed_at,clock_timestamp())
            WHERE transfer_id={id} AND generation={generation} AND provider_upload_id={provider}").update().await?;
        if recorded!=1 {return Err(DurableError::ClaimConflict.into());}
        let changed=db::query!("UPDATE upload_transfers SET retry_class='expired_multipart',
            state=CASE WHEN {publication} THEN 'needs_review' ELSE state END,updated_at=clock_timestamp()
            WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner}
            AND lease_expires_at>clock_timestamp()").update().await?;
        if changed!=1 {return Err(DurableError::NotOwned.into());}
        Ok(())
    }).await
}

/// Generic (non-Telegram) provider reset. Telegram rotation requires the
/// drained batch's explicit missing-part replies, not a caller-supplied ID alone.
pub async fn restart_generation(lease: &UploadLease, new_provider_id: &str) -> laravel::Result<Generation> {
    restart_generation_inner(lease, new_provider_id, None).await
}

/// Only the forwarding pipeline calls this after draining all admitted RPCs.
async fn restart_expired_telegram_generation(
    lease: &UploadLease,
    new_provider_id: &str,
    missing_index: u32,
    missing_claims: &[DurablePartClaim],
) -> laravel::Result<Generation> {
    restart_generation_inner(lease, new_provider_id, Some((missing_index, missing_claims))).await
}

async fn restart_generation_inner(
    lease: &UploadLease,
    new_provider_id: &str,
    expired: Option<(u32, &[DurablePartClaim])>,
) -> laravel::Result<Generation> {
    if new_provider_id.is_empty() || new_provider_id.len() > 256 {
        return Err(DurableError::InvalidConfiguration.into());
    }
    db::transaction(async |_| {
        let row=locked(lease).await?;
        validate_provider_handle(lease, new_provider_id).await?;
        let current=row.try_get::<Option<String>>("provider_upload_id")?.ok_or(DurableError::CorruptCheckpoint)?;
        let id=lease.id.0;
        let generation=lease.generation.get() as i64;
        let recorded=db::query!("SELECT provider_upload_id FROM upload_provider_generations WHERE transfer_id={id} AND generation={generation}").scalar::<String>().await?;
        if recorded.as_deref()!=Some(current.as_str()) {return Err(DurableError::CorruptCheckpoint.into());}
        let fence=lease.fence;
        let binding=crate::domains::telegram::provider::read(lease.user_id,lease.id).await?;
        match (binding,expired) {
            (None,None)=>{},
            (Some(b),Some((missing_index,claims)))=>{
                let p=progress(&row)?;
                if generation!=1 || p.ingress!=p.total || claims.is_empty() || claims.len()>pipeline::MAX_BATCH {
                    return Err(DurableError::ClaimConflict.into());
                }
                crate::domains::telegram::provider::check_scope(lease.user_id,lease.id,&b.scope()).await?;
                crate::domains::telegram::rpc::ensure_ready(crate::domains::telegram::provider::service_owner(b).await?,b.session_id).await?;
                // All unresolved rows must be the exact claims which returned
                // explicit missing-part errors in this drained batch.
                let pending=db::query!("SELECT part_index,attempt,claim_fence,digest FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND acknowledged_at IS NULL ORDER BY part_index LIMIT 9").select().await?;
                if pending.len()!=claims.len() {return Err(DurableError::ClaimConflict.into());}
                let mut expected=claims.to_vec();
                expected.sort_by_key(|claim|claim.part.part.get());
                for (row,claim) in pending.iter().zip(expected) {
                    if claim.transfer!=lease.id || claim.fence!=fence || claim.part.generation!=lease.generation
                        || row.try_get::<i64>("part_index")?!=i64::from(claim.part.part.get())
                        || row.try_get::<i64>("claim_fence")?!=fence
                        || u64::try_from(row.try_get::<i64>("attempt")?).ok()!=Some(claim.part.attempt.get())
                        || row.try_get::<Vec<u8>>("digest")?.as_slice()!=claim.part.digest.as_bytes() {
                        return Err(DurableError::ClaimConflict.into());
                    }
                }
                // Evidence and generation switch commit atomically.
                record_missing_multipart(lease,missing_index,false).await?;
            },
            _=>return Err(DurableError::ClaimConflict.into()),
        }
        let next=lease.generation.next()?;
        let next_db=next.get() as i64;
        let used=db::query!("SELECT EXISTS(SELECT 1 FROM upload_provider_generations WHERE transfer_id={id} AND provider_upload_id={new_provider_id})").scalar::<bool>().await?;
        if used != Some(false) { return Err(DurableError::ClaimConflict.into()); }
        db::query!("INSERT INTO upload_provider_generations (transfer_id,generation,provider_upload_id) VALUES ({id},{next_db},{new_provider_id})").insert().await?;
        let changed=db::query!("UPDATE upload_transfers SET generation={next_db},fence=fence+1,confirmed_bytes=0,provider_upload_id={new_provider_id},lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp() WHERE id={id} AND fence={fence} AND generation={generation} AND state='transferring' AND publication_key IS NULL AND spool_state='retained' AND lease_expires_at > clock_timestamp() AND provider_upload_id IS NOT NULL AND provider_upload_id <> {new_provider_id}").update().await?;
        if changed != 1 { return Err(DurableError::ClaimConflict.into()); }
        Ok(next)
    }).await
}

//! Internal durable finalization boundaries. Evidence must come from a trusted
//! worker; none of these methods performs or proves a Telegram or filesystem call.
use super::*;

fn valid(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.contains('\0')
}

/// Acquire a lease after handoff/expiry. An expired publication may already have
/// happened remotely: recovery MUST reconcile instead of dispatching it again.
pub async fn acquire_finalization(
    user_id: i64,
    id: UploadId,
    owner: &str,
    ttl_seconds: i32,
) -> laravel::Result<UploadLease> {
    if !valid(owner, 128) || !(1..=300).contains(&ttl_seconds) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let key = id.0;
    let row=db::query!("UPDATE upload_transfers SET fence=fence+1,lease_owner={owner},lease_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl_seconds} AS double precision)),state=CASE WHEN state IN ('publishing','verifying') THEN 'needs_review' ELSE state END,updated_at=clock_timestamp() WHERE id={key} AND user_id={user_id} AND state IN ('ready_to_publish','publishing','verifying','needs_review','cancellation_requested') AND (lease_owner IS NULL OR (lease_expires_at <= clock_timestamp() AND (state<>'ready_to_publish' OR NOT EXISTS (SELECT 1 FROM telegram_upload_bindings b WHERE b.transfer_id=upload_transfers.id)))) RETURNING fence,generation").update_returning().await?.ok_or(DurableError::NotOwned)?;
    Ok(UploadLease {
        id,
        user_id,
        owner: owner.to_owned(),
        generation: positive_generation(row.try_get("generation")?)?,
        fence: row.try_get("fence")?,
    })
}

/// An intent is persisted before any publication call. The same intent is kept
/// after authoritative absence is established; never silently choose another target.
pub async fn begin_publication(
    lease: &UploadLease,
    key: &str,
    destination: &str,
    source: Sha256Digest,
) -> laravel::Result<()> {
    if !valid(key, 256) || !valid(destination, 512) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let digest = source.as_bytes().to_vec();
    let changed=db::query!("UPDATE upload_transfers SET state='publishing',publication_key={key},destination_key={destination},source_digest={digest},updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='ready_to_publish' AND (NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at>clock_timestamp()))) AND provider_upload_id IS NOT NULL AND confirmed_bytes=total_bytes AND spool_state='retained' AND (publication_key IS NULL OR (publication_key={key} AND destination_key={destination} AND source_digest={digest}))").update().await?;
    ensure_one(changed)
}

fn ensure_one(changed: u64) -> laravel::Result<()> {
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

/// Report an observed remote object, or reconciliation that found the same object.
/// A previously observed identifier may not be silently replaced.
pub async fn observe_publication(lease: &UploadLease, key: &str, destination: &str, file: &str) -> laravel::Result<()> {
    if !valid(file, 512) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET state='verifying',file_identifier={file},updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('publishing','needs_review') AND publication_key={key} AND destination_key={destination} AND (file_identifier IS NULL OR file_identifier={file})").update().await?;
    ensure_one(changed)
}

pub async fn publication_uncertain(lease: &UploadLease) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET state='needs_review',updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('publishing','verifying')").update().await?;
    ensure_one(changed)
}

/// Caller must establish definitive remote absence AND that old dispatches cannot
/// publish later. An observed file cannot be reset via this method.
pub async fn reconcile_absent(lease: &UploadLease, key: &str, destination: &str) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET state='ready_to_publish',updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='needs_review' AND publication_key={key} AND destination_key={destination} AND file_identifier IS NULL").update().await?;
    ensure_one(changed)
}

#[derive(Debug, Clone)]
pub struct DestinationEvidence<'a> {
    pub publication_key: &'a str,
    pub destination: &'a str,
    pub file_identifier: &'a str,
    pub size: FileSize,
    pub digest: Sha256Digest,
}

/// Accept only evidence matching the exact durable publication intent.
/// The transport adapter must independently verify the remote bytes first.
pub async fn commit_verification(lease: &UploadLease, evidence: DestinationEvidence<'_>) -> laravel::Result<()> {
    commit_verification_with_content(lease, evidence, crate::support::catalog::ContentType::Unknown).await
}

pub(crate) async fn commit_verification_with_content(
    lease: &UploadLease,
    evidence: DestinationEvidence<'_>,
    content: crate::support::catalog::ContentType,
) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let key = evidence.publication_key;
    let destination = evidence.destination;
    let file = evidence.file_identifier;
    let size = evidence.size.to_db();
    let digest = evidence.digest.as_bytes().to_vec();
    db::transaction(async |_| {
    let changed=db::query!("UPDATE upload_transfers SET state='completed',verified_bytes={size},verified_digest={digest},destination_verified_at=clock_timestamp(),lease_owner=NULL,lease_expires_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='verifying' AND publication_key={key} AND destination_key={destination} AND file_identifier={file} AND total_bytes={size} AND source_digest={digest} AND confirmed_bytes=total_bytes").update().await?;
    ensure_one(changed)?;
        crate::support::catalog::materialize_verified(user,id,content).await
    }).await
}

/// Only a trusted settlement worker may call after all in-flight operations are
/// drained and further writes to the spool are impossible. Expiry is insufficient.
pub async fn settle_cancellation(lease: &UploadLease) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET state='cancelled',cancellation_settled_at=clock_timestamp(),fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='cancellation_requested'").update().await?;
    ensure_one(changed)
}

/// Persist cleanup intent; no file is deleted here. Failed transfers retain their
/// source until a separate reviewed recovery policy exists.
pub async fn request_spool_cleanup(user_id: i64, id: UploadId) -> laravel::Result<()> {
    let id = id.0;
    let changed=db::query!("UPDATE upload_transfers SET spool_state='cleanup_pending',cleanup_requested_at=COALESCE(cleanup_requested_at,clock_timestamp()),updated_at=clock_timestamp() WHERE id={id} AND user_id={user_id} AND state IN ('completed','cancelled') AND spool_state IN ('retained','cleanup_pending') AND lease_owner IS NULL").update().await?;
    ensure_one(changed)
}

pub async fn acquire_cleanup(
    user_id: i64,
    id: UploadId,
    owner: &str,
    ttl_seconds: i32,
) -> laravel::Result<UploadLease> {
    if !valid(owner, 128) || !(1..=300).contains(&ttl_seconds) {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let key = id.0;
    let row=db::query!("UPDATE upload_transfers SET fence=fence+1,lease_owner={owner},lease_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl_seconds} AS double precision)),updated_at=clock_timestamp() WHERE id={key} AND user_id={user_id} AND state IN ('completed','cancelled') AND spool_state='cleanup_pending' AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()) RETURNING fence,generation").update_returning().await?.ok_or(DurableError::NotOwned)?;
    Ok(UploadLease {
        id,
        user_id,
        owner: owner.to_owned(),
        generation: positive_generation(row.try_get("generation")?)?,
        fence: row.try_get("fence")?,
    })
}

/// Call after deletion/absence and directory durability have been verified.
pub async fn record_spool_cleaned(lease: &UploadLease) -> laravel::Result<()> {
    record_cleaned(lease, false).await
}

pub(super) async fn record_cleaned(lease: &UploadLease, managed: bool) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET spool_state='cleaned',cleaned_at=clock_timestamp(),fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('completed','cancelled') AND spool_state='cleanup_pending' AND (spool_key IS NOT NULL)={managed}").update().await?;
    ensure_one(changed)
}

#[derive(Debug, Clone)]
pub struct FinalizationSnapshot {
    pub state: String,
    pub publication_key: Option<String>,
    pub destination_key: Option<String>,
    pub file_identifier: Option<String>,
    pub source_digest: Option<Sha256Digest>,
    pub spool_state: String,
}

/// Recovery can reconstruct the immutable intent without relying on process memory.
pub async fn read_finalization(user_id: i64, id: UploadId) -> laravel::Result<FinalizationSnapshot> {
    let id = id.0;
    let row = db::query!("SELECT state,publication_key,destination_key,file_identifier,source_digest,spool_state FROM upload_transfers WHERE id={id} AND user_id={user_id}").select_one().await?.ok_or(DurableError::NotOwned)?;
    let source_digest = row
        .try_get::<Option<Vec<u8>>>("source_digest")?
        .map(|bytes| {
            <[u8; 32]>::try_from(bytes)
                .map(Sha256Digest::from_bytes)
                .map_err(|_| DurableError::CorruptCheckpoint)
        })
        .transpose()?;
    Ok(FinalizationSnapshot {
        state: row.try_get("state")?,
        publication_key: row.try_get("publication_key")?,
        destination_key: row.try_get("destination_key")?,
        file_identifier: row.try_get("file_identifier")?,
        source_digest,
        spool_state: row.try_get("spool_state")?,
    })
}

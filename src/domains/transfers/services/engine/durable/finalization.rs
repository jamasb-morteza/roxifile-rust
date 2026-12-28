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
    let row=db::query!("UPDATE upload_transfers SET fence=fence+1,lease_owner={owner},lease_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl_seconds} AS double precision)),state=CASE WHEN state IN ('publishing','verifying') THEN 'needs_review' ELSE state END,updated_at=clock_timestamp()
        WHERE id={key} AND user_id={user_id} AND state IN ('ready_to_publish','publishing','verifying','needs_review','cancellation_requested')
        AND (lease_owner IS NULL OR (lease_expires_at <= clock_timestamp() AND (state<>'ready_to_publish' OR NOT EXISTS (SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id=upload_transfers.id))))
        AND (state<>'cancellation_requested' OR spool_key IS NULL OR NOT EXISTS (
            SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={key} AND p.acknowledged_at IS NULL))
        RETURNING fence,generation").update_returning().await?.ok_or(DurableError::NotOwned)?;
    Ok(UploadLease {
        id,
        user_id,
        owner: owner.to_owned(),
        generation: positive_generation(row.try_get("generation")?)?,
        fence: row.try_get("fence")?,
    })
}

/// A new send is only eligible before any publication intent exists.
pub(crate) async fn acquire_new_publication(user_id: i64, id: UploadId) -> laravel::Result<UploadLease> {
    let key = id.0;
    let owner = "telegram-publication";
    let row = db::query!("UPDATE upload_transfers SET fence=fence+1,lease_owner={owner},lease_expires_at=clock_timestamp()+interval '300 seconds',updated_at=clock_timestamp()
        WHERE id={key} AND user_id={user_id} AND state='ready_to_publish' AND publication_key IS NULL
        AND lease_owner IS NULL AND spool_state='retained' AND tus_terminated_at IS NULL
        AND total_bytes>0 AND ingress_bytes=total_bytes AND confirmed_bytes=total_bytes
        RETURNING fence,generation").update_returning().await?.ok_or(DurableError::NotOwned)?;
    Ok(UploadLease {
        id,
        user_id,
        owner: owner.to_owned(),
        generation: positive_generation(row.try_get("generation")?)?,
        fence: row.try_get("fence")?,
    })
}

/// No external publication can have happened without a durable intent.
pub(crate) async fn release_prepublication(lease: &UploadLease, error: &laravel::Error) -> laravel::Result<()> {
    let disk_failure = spool::disk_failure(error);
    let corrupt = matches!(
        error.downcast_ref::<spool::SpoolError>(),
        Some(spool::SpoolError::Corrupt)
    ) || matches!(
        error.downcast_ref::<DurableError>(),
        Some(DurableError::CorruptCheckpoint | DurableError::ClaimConflict)
    );
    let pause = disk_failure || corrupt;
    let id = lease.id.0;
    let user = lease.user_id;
    let generation = lease.generation.get() as i64;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    let changed = db::query!(
        "UPDATE upload_transfers SET fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,state=CASE WHEN {pause} THEN 'paused' ELSE state END,retry_class=CASE WHEN {disk_failure} THEN 'disk' ELSE retry_class END,updated_at=clock_timestamp()
        WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence}
        AND lease_owner={owner} AND state='ready_to_publish' AND publication_key IS NULL"
    )
    .update()
    .await?;
    ensure_one(changed)
}

/// For bound transfers, serialize the publication decision with changes to
/// the authorized session; never keep this lock across Telegram I/O.
async fn check_destination(id: i64, user: i64, destination: &str) -> laravel::Result<()> {
    let bound = db::query!(
        "SELECT session_id,account_id,dc_id,destination,destination_chat_id,managed_generation,service_owner_id FROM telegram_transfer_routes WHERE transfer_id={id} AND user_id={user}"
    )
    .select_one()
    .await?;
    if let Some(binding) = bound {
        let session_id: i64 = binding.try_get("session_id")?;
        let account: i64 = binding.try_get("account_id")?;
        let dc: i32 = binding.try_get("dc_id")?;
        let dest_kind: String = binding.try_get("destination")?;
        let dest_chat_id: Option<i64> = binding.try_get("destination_chat_id")?;
        let managed_generation: Option<i64> = binding.try_get("managed_generation")?;
        if let Some(generation) = managed_generation {
            let resolved =
                crate::domains::telegram::actions::managed_uploads::resolve_for_owner(user, UploadId::from_db(id)?)
                    .await?;
            let resolved_dest = resolved.destination().map_err(|_| DurableError::NotOwned)?;
            if resolved.session != session_id
                || resolved.account != account
                || resolved.dc != dc
                || resolved.generation != generation
                || resolved.service_owner != binding.try_get::<i64>("service_owner_id")?
                || dest_kind != resolved_dest.kind()
                || dest_chat_id != resolved_dest.chat_id()
                || destination != resolved_dest.destination_key(account)
            {
                return Err(DurableError::NotOwned.into());
            }
            return Ok(());
        }
        let target = crate::domains::telegram::provider::UploadDestination::from_db(&dest_kind, dest_chat_id)
            .map_err(|_| DurableError::NotOwned)?;
        if destination != target.destination_key(account) {
            return Err(DurableError::NotOwned.into());
        }
        let allow_bot = target.is_channel_or_group();
        let authorized=db::query!("SELECT id FROM telegram_sessions WHERE id={session_id} AND user_id={user}
            AND telegram_account_id={account} AND verified_home_dc={dc} AND state='authorized' AND invalid_session_at IS NULL AND kind IN ('personal','bot') AND (kind='personal' OR {allow_bot}) FOR SHARE").select_one().await?;
        if authorized.is_none() {
            return Err(DurableError::NotOwned.into());
        }
    }
    Ok(())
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
    let approved = db::transaction(async |_| {
        if !crate::domains::storage::actions::telegram_handoff::validate_publication(user,id,fence,&digest).await? {
            return Ok::<_,laravel::Error>(false);
        }
        // The upload lock precedes the binding and ACK locks.
        db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={user} FOR UPDATE").select_one().await?.ok_or(DurableError::NotOwned)?;
        check_destination(id,user,destination).await?;
        if let Some(binding)=crate::domains::telegram::provider::read(user,lease.id).await? {
            let raw=key.strip_prefix("telegram:publication:").ok_or(DurableError::InvalidConfiguration)?;
            let random=raw.parse::<i64>().map_err(|_| DurableError::InvalidConfiguration)?;
            if random==0 || raw!=random.to_string() {return Err(DurableError::InvalidConfiguration.into());}
            let handle=db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}").scalar::<String>().await?.ok_or(DurableError::CorruptCheckpoint)?;
            validate_provider_handle(lease,&handle).await?;
            crate::domains::telegram::rpc::ensure_ready(crate::domains::telegram::provider::service_owner(binding).await?,binding.session_id).await?;
        }
        // Recheck the exact ACK geometry and original ingress receipts under
        // the transfer lock; the source scan alone is not the admission gate.
        let ledger=db::query!("SELECT
            (SELECT count(*) FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.generation=t.generation)=t.part_count
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p LEFT JOIN upload_source_part_digests s
                ON s.transfer_id=p.transfer_id AND s.part_index=p.part_index
                WHERE p.transfer_id=t.id AND p.generation=t.generation AND (
                    p.acknowledged_at IS NULL OR p.part_index>=t.part_count
                    OR p.start_byte<>p.part_index*t.part_size OR p.end_byte<>LEAST(p.start_byte+t.part_size,t.total_bytes)
                    OR (t.tus_enabled AND t.ingress_integrity='verified' AND
                        (s.part_index IS NULL OR s.start_byte<>p.start_byte OR s.end_byte<>p.end_byte OR s.digest<>p.digest))))
            FROM upload_transfers t WHERE t.id={id} AND t.user_id={user}").scalar::<bool>().await?;
        if ledger!=Some(true) {return Err(DurableError::CorruptCheckpoint.into());}
        let changed=db::query!("UPDATE upload_transfers SET state='publishing',publication_key={key},destination_key={destination},source_digest={digest},updated_at=clock_timestamp()
            WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp()
            AND state='ready_to_publish' AND (NOT tus_enabled OR tus_terminated_at IS NULL)
            AND provider_upload_id IS NOT NULL AND ingress_bytes=total_bytes AND confirmed_bytes=total_bytes AND spool_state='retained'
            AND (publication_key IS NULL OR (publication_key={key} AND destination_key={destination} AND source_digest={digest}
                AND NOT EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id={id})))
            AND EXISTS(SELECT 1 FROM upload_provider_generations g WHERE g.transfer_id={id} AND g.generation={generation} AND g.provider_upload_id=upload_transfers.provider_upload_id)
            AND (SELECT count(*) FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.generation={generation} AND p.acknowledged_at IS NOT NULL)=part_count").update().await?;
        ensure_one(changed)?;
        Ok(true)
    }).await?;
    if !approved {
        return Err(DurableError::CorruptCheckpoint.into());
    }
    Ok(())
}

fn ensure_one(changed: u64) -> laravel::Result<()> {
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

/// Persist the Telegram message receipt immediately after sendMedia returns,
/// independently of fetching its document metadata or verifying its bytes.
pub(crate) async fn record_telegram_receipt(
    lease: &UploadLease,
    key: &str,
    destination: &str,
    message_id: i32,
) -> laravel::Result<()> {
    if message_id <= 0 {
        return Err(DurableError::InvalidConfiguration.into());
    }
    let id = lease.id.0;
    let user = lease.user_id;
    let generation = lease.generation.get() as i64;
    let fence = lease.fence;
    let owner = lease.owner.as_str();
    let changed = db::query!(
        "UPDATE upload_transfers SET telegram_message_id={message_id},updated_at=clock_timestamp()
        WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner}
        AND lease_expires_at>clock_timestamp() AND state IN ('publishing','needs_review')
        AND publication_key={key} AND destination_key={destination}
        AND (telegram_message_id IS NULL OR telegram_message_id={message_id})
        AND (file_identifier IS NULL OR split_part(file_identifier,':',4)=CAST({message_id} AS integer)::text)
        AND EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id={id} AND b.user_id={user}
            AND (
                (b.destination = 'saved_messages' AND {destination} = 'telegram:saved_messages:' || b.account_id::text)
                OR (b.destination IN ('channel', 'group', 'private_chat', 'bot_chat', 'direct_user') AND b.destination_chat_id IS NOT NULL
                    AND {destination} = 'telegram:' || b.destination || ':' || b.account_id::text || '/' || b.destination_chat_id::text)
            ))"
    )
    .update()
    .await?;
    ensure_one(changed)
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
    let changed=db::query!("UPDATE upload_transfers SET state='verifying',file_identifier={file},updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('publishing','needs_review') AND publication_key={key} AND destination_key={destination} AND (file_identifier IS NULL OR file_identifier={file}) AND (NOT EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id={id}) OR (telegram_message_id IS NOT NULL AND split_part({file},':',4)=telegram_message_id::text))").update().await?;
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
    let changed=db::query!("UPDATE upload_transfers SET state='ready_to_publish',updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='needs_review' AND publication_key={key} AND destination_key={destination} AND file_identifier IS NULL AND telegram_message_id IS NULL AND NOT EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id={id})").update().await?;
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
    commit_verification_with_content(lease, evidence, crate::domains::catalog::ContentType::Unknown).await
}

pub(crate) async fn commit_verification_with_content(
    lease: &UploadLease,
    evidence: DestinationEvidence<'_>,
    content: crate::domains::catalog::ContentType,
) -> laravel::Result<()> {
    commit_verification_with_content_and_exif(lease, evidence, content, None).await
}

pub(crate) async fn commit_verification_with_content_and_exif(
    lease: &UploadLease,
    evidence: DestinationEvidence<'_>,
    content: crate::domains::catalog::ContentType,
    exif: Option<&crate::domains::media::services::exif::ExtractedMediaMetadata>,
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
    db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={user} FOR UPDATE").select_one().await?.ok_or(DurableError::NotOwned)?;
    check_destination(id,user,destination).await?;
    let changed=db::query!("UPDATE upload_transfers SET state='completed',verified_bytes={size},verified_digest={digest},destination_verified_at=clock_timestamp(),lease_owner=NULL,lease_expires_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='verifying' AND publication_key={key} AND destination_key={destination} AND file_identifier={file} AND total_bytes={size} AND source_digest={digest} AND ingress_bytes=total_bytes AND confirmed_bytes=total_bytes AND protected_header IS NULL
    AND (NOT EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id={id})
        OR (telegram_message_id IS NOT NULL AND split_part(file_identifier,':',4)=telegram_message_id::text))").update().await?;
    ensure_one(changed)?;
        crate::domains::catalog::materialize_verified_with_exif(user,id,content,exif).await?;
        crate::domains::storage::actions::telegram_handoff::verified(user,id).await?;
        crate::domains::telegram::actions::managed_ops::record_transfer_verified_if_managed(user,id,size).await
    }).await?;
    let _ = crate::events::TransferLifecycleTransitioned {
        transfer_id: id,
        user_id: user,
        stage: crate::events::TransferLifecycleStage::Completed,
        bytes: Some(size),
    }
    .dispatch()
    .await;
    let _ = crate::events::TransferUpdated {
        transfer_id: id,
        user_id: user,
        stage: crate::events::TransferLifecycleStage::Completed.as_str().to_owned(),
        bytes: Some(size),
        revision: fence.saturating_add(1),
    }
    .dispatch()
    .await;
    Ok(())
}

/// Only a trusted settlement worker may call after all in-flight operations are
/// drained and further writes to the spool are impossible. Expiry is insufficient.
pub async fn settle_cancellation(lease: &UploadLease) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET state='cancelled',cancellation_settled_at=clock_timestamp(),fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='cancellation_requested' AND publication_key IS NULL AND (spool_key IS NULL OR NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.acknowledged_at IS NULL))").update().await?;
    ensure_one(changed)?;
    let _ = crate::events::TransferLifecycleTransitioned {
        transfer_id: id,
        user_id: user,
        stage: crate::events::TransferLifecycleStage::Cancelled,
        bytes: None,
    }
    .dispatch()
    .await;
    let _ = crate::events::TransferUpdated {
        transfer_id: id,
        user_id: user,
        stage: crate::events::TransferLifecycleStage::Cancelled.as_str().to_owned(),
        bytes: None,
        revision: fence.saturating_add(1),
    }
    .dispatch()
    .await;
    Ok(())
}

/// Persist cleanup intent; no file is deleted here. Failed transfers retain their
/// source until a separate reviewed recovery policy exists.
pub async fn request_spool_cleanup(user_id: i64, id: UploadId) -> laravel::Result<()> {
    let id = id.0;
    let changed=db::query!("UPDATE upload_transfers SET spool_state='cleanup_pending',cleanup_requested_at=COALESCE(cleanup_requested_at,clock_timestamp()),updated_at=clock_timestamp() WHERE id={id} AND user_id={user_id} AND state IN ('completed','cancelled') AND spool_state IN ('retained','cleanup_pending') AND lease_owner IS NULL AND (spool_key IS NULL OR state='completed' OR (publication_key IS NULL AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.acknowledged_at IS NULL)))").update().await?;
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
    pub telegram_message_id: Option<i32>,
    pub source_digest: Option<Sha256Digest>,
    pub spool_state: String,
}

/// Recovery can reconstruct the immutable intent without relying on process memory.
pub async fn read_finalization(user_id: i64, id: UploadId) -> laravel::Result<FinalizationSnapshot> {
    let id = id.0;
    let row = db::query!("SELECT state,publication_key,destination_key,file_identifier,telegram_message_id,source_digest,spool_state FROM upload_transfers WHERE id={id} AND user_id={user_id}").select_one().await?.ok_or(DurableError::NotOwned)?;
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
        telegram_message_id: row.try_get("telegram_message_id")?,
        source_digest,
        spool_state: row.try_get("spool_state")?,
    })
}

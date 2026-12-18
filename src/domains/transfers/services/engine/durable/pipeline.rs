//! Bounded dispatch of durable committed parts. No remote call runs in a DB transaction.
use super::{
    spool::{Spool, SpoolError},
    *,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{future::Future, time::Duration};

pub const MAX_BATCH: usize = 8;
pub mod adaptive;
pub mod monitoring;
const LEASE_SECONDS: i32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartUpload {
    pub file_id: i64,
    pub total_bytes: ByteCount,
    pub part_count: u32,
    pub part_size: u32,
    pub index: PartIndex,
}

/// Validate the actual wire geometry before admitting a claim, using the
/// same zero-based byte-range plan as PostgreSQL and the spool.
fn valid_part(part: PartUpload, length: usize) -> bool {
    if part.file_id == 0
        || part.part_size == 0
        || part.part_size > 524288
        || !524288_u32.is_multiple_of(part.part_size)
        || !part.part_size.is_multiple_of(1024)
    {
        return false;
    }
    let Some(size) = NonZeroU32::new(part.part_size) else {
        return false;
    };
    let Ok(plan) = PartPlan::new(part.total_bytes, size, NonZeroU32::new(4000).unwrap()) else {
        return false;
    };
    plan.part_count() == part.part_count
        && plan
            .part(part.index)
            .is_ok_and(|range| range.len() == length as u64 && length != 0)
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    #[error("temporary provider failure")]
    Temporary,
    #[error("Telegram authentication requires attention")]
    AuthenticationRequired,
    #[error("Telegram session is invalid")]
    InvalidSession,
    #[error("Telegram DC migration requires review")]
    DcMigration(Option<i32>),
    #[error("Telegram temporary multipart data is missing")]
    MissingMultipartPart(u32),
    #[error("connection failed before any request bytes were sent")]
    NetworkBeforeDispatch,
    #[error("network interrupted after dispatch may have begun")]
    NetworkUncertain,
    #[error("SOCKS5 route failed before part dispatch")]
    ProxyBeforeDispatch,
    #[error("proxied connection interrupted with uncertain remote outcome")]
    ProxyUncertain,
    #[error("provider requires a wait")]
    RateLimited(u32),
    #[error("provider rejected the part or requires operator review")]
    Rejected,
    #[error("provider response is uncertain")]
    Uncertain,
}

/// Internal adapter. Scope must identify the authorized account and fixed DC.
/// The caller is responsible for binding that account to the application user.
pub trait PartTransport: Sync {
    fn scope(&self) -> &str;
    fn proxied(&self) -> bool {
        false
    }
    fn send(&self, part: PartUpload, bytes: Vec<u8>) -> impl Future<Output = Result<(), SendError>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickOutcome {
    WaitingForIngress,
    WaitingForCapacity,
    Progress,
    ReadyToPublish,
    RetryScheduled,
    ReviewRequired,
    CancellationObserved,
}

#[derive(Debug, Clone, Copy)]
pub struct TickReport {
    pub progress: DurableProgress,
    pub outcome: TickOutcome,
    pub sample: BatchSample,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BatchSample {
    pub dispatched: u32,
    pub acknowledged: u32,
    pub max_latency: Duration,
    /// Bytes whose exact attempt ACK was durably confirmed, not cursor delta.
    pub acknowledged_bytes: u64,
    pub elapsed: Duration,
    pub retryable_failures: u32,
    pub proxy_failures: u32,
    pub flood_wait_seconds: u32,
    pub capacity_limited: bool,
}

struct Batch {
    progress: DurableProgress,
    plan: PartPlan,
    part_size: u32,
    provider: Option<String>,
    parts: Vec<PartIndex>,
}

async fn batch(lease: &UploadLease, limit: usize, scope: &str) -> laravel::Result<Batch> {
    db::transaction(async |_| {
        let row=locked(lease).await?;
        crate::domains::telegram::provider::check_scope(lease.user_id,lease.id,scope).await?;
        let p=progress(&row)?;
        let (plan,cursor,width)=geometry(&row,p)?;
        let id=lease.id.0;
        let generation=lease.generation.get() as i64;
        if scope.starts_with("telegram:") && has_unknown_claim(id,generation).await? {
            return Err(DurableError::ClaimConflict.into());
        }
        if !valid_ledger_prefix(id,generation,cursor).await? {return Err(DurableError::CorruptCheckpoint.into());}
        let lower=i64::from(cursor);
        let upper=lower+i64::from(width);
        let acked=db::query!("SELECT part_index FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND part_index >= {lower} AND part_index < {upper} AND acknowledged_at IS NOT NULL").select().await?;
        let acked=acked.into_iter().map(|row| row.try_get::<i64>("part_index")).collect::<Result<std::collections::HashSet<_>,_>>()?;
        let mut parts=Vec::new();
        for index in cursor..cursor.saturating_add(width).min(plan.part_count()) {
            let part=PartIndex::new(index);
            if plan.part(part)?.end()>p.ingress {break;}
            if !acked.contains(&i64::from(index)) {parts.push(part);}
            if parts.len()>=limit {break;}
        }
        let part_size=u32::try_from(row.try_get::<i64>("part_size")?).map_err(|_| DurableError::CorruptCheckpoint)?;
        let provider:Option<String>=row.try_get("provider_upload_id")?;
        let recorded=db::query!("SELECT provider_upload_id FROM upload_provider_generations WHERE transfer_id={id} AND generation={generation}").scalar::<String>().await?;
        if recorded!=provider {return Err(DurableError::CorruptCheckpoint.into());}
        if let Some(handle)=provider.as_deref(){super::validate_provider_handle(lease,handle).await?;}
        Ok(Batch {progress:p,plan,part_size,provider,parts})
    }).await
}

async fn release(lease: &UploadLease, pause: bool) -> laravel::Result<()> {
    release_with_reason(lease, pause, None).await
}

async fn release_with_reason(lease: &UploadLease, pause: bool, reason: Option<RetryClass>) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let reason = reason.map(RetryClass::as_str);
    let changed=db::query!("UPDATE upload_transfers SET fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,state=CASE WHEN {pause} THEN 'paused' ELSE state END,retry_class=COALESCE({reason},retry_class),manual_retry_fence=CASE WHEN {pause} AND {reason}='rate_limited' THEN fence+1 ELSE NULL END,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('transferring','ready_to_publish')").update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

async fn pause_corrupt_source(lease: &UploadLease) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed = db::query!("UPDATE upload_transfers SET state='paused',fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='transferring'")
        .update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(())
}

async fn provider_id(lease: &UploadLease, scope: &str, existing: Option<&str>) -> laravel::Result<i64> {
    if scope.is_empty()
        || scope.len() > 128
        || !scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'-' || b == b'_')
    {
        return Err(DurableError::InvalidConfiguration.into());
    }
    if let Some(value) = existing {
        let (recorded, raw) = value.rsplit_once(':').ok_or(DurableError::ClaimConflict)?;
        if recorded != scope {
            return Err(DurableError::ClaimConflict.into());
        }
        let id = raw.parse::<i64>().map_err(|_| DurableError::CorruptCheckpoint)?;
        if id == 0 {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        return Ok(id);
    }
    let id = db::query!("SELECT ('x'||substr(replace(gen_random_uuid()::text,'-',''),1,16))::bit(64)::bigint")
        .scalar::<i64>()
        .await?
        .ok_or(DurableError::CorruptCheckpoint)?;
    if id == 0 {
        return Err(DurableError::InvalidConfiguration.into());
    }
    bind_provider_upload(lease, &format!("{scope}:{id}")).await?;
    Ok(id)
}

/// One bounded worker iteration. Invoke only after application authorization and
/// outside any enclosing DB transaction. It never publishes an actual file.
/// The supervisor must call again on committed ingress/retry eligibility.
pub async fn tick(
    spool: &Spool,
    transport: &impl PartTransport,
    user_id: i64,
    id: UploadId,
    owner: &str,
    width: NonZeroU32,
) -> laravel::Result<TickReport> {
    tick_with_decision(spool, transport, user_id, id, owner, monitoring::Decision::fixed(width)).await
}

pub async fn tick_with_decision(
    spool: &Spool,
    transport: &impl PartTransport,
    user_id: i64,
    id: UploadId,
    owner: &str,
    decision: monitoring::Decision,
) -> laravel::Result<TickReport> {
    use tracing::Instrument as _;

    let started = std::time::Instant::now();
    crate::observability::correlation::bind_transfer_context(id.get(), owner);
    let span = crate::observability::correlation::transfer_span(id.get(), user_id, owner);
    let result = forward_batch(spool, transport, user_id, id, owner, decision)
        .instrument(span)
        .await;
    if let Err(error) = &result {
        if matches!(error.downcast_ref::<DurableError>(), Some(DurableError::NotOwned))
            && let Some((progress, true)) = batch_progress(user_id, id).await?
        {
            return Ok(TickReport {
                progress,
                outcome: TickOutcome::CancellationObserved,
                sample: BatchSample::default(),
            });
        }
        crate::observability::correlation::record_error(error);
    }
    result.map(|mut report| {
        report.sample.elapsed = started.elapsed();
        report
    })
}

async fn batch_progress(user_id: i64, id: UploadId) -> laravel::Result<Option<(DurableProgress, bool)>> {
    let id = id.get();
    let row = db::query!(
        "SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,
            state IN ('cancellation_requested','cancelled') AS cancellation
        FROM upload_transfers WHERE id={id} AND user_id={user_id}"
    )
    .select_one()
    .await?;
    row.map(|row| Ok((progress(&row)?, row.try_get("cancellation")?)))
        .transpose()
}

async fn forward_batch(
    spool: &Spool,
    transport: &impl PartTransport,
    user_id: i64,
    id: UploadId,
    owner: &str,
    decision: monitoring::Decision,
) -> laravel::Result<TickReport> {
    let width = decision.requested;
    let limit = (width.get() as usize).min(MAX_BATCH);
    crate::domains::telegram::provider::check_scope(user_id, id, transport.scope()).await?;
    let binding = crate::domains::telegram::provider::read(user_id, id).await?;
    // Resolve before dispatch so recording an RPC failure cannot interrupt the in-flight drain.
    let service_owner = match binding {
        Some(b) => crate::domains::telegram::provider::service_owner(b).await?,
        None => user_id,
    };
    if let Some(b) = binding {
        crate::domains::telegram::rpc::ensure_ready(service_owner, b.session_id).await?;
    }
    let config = laravel::config().section::<crate::config::TusProtocol>().clone();
    let checkpoint = monitoring::checkpoint(user_id, id).await;
    let mut observation = monitoring::Observation::new(decision, &config);
    // Narrowest scope first: a saturated connection never holds account
    // or global capacity. All attempts are nonblocking, so no lock cycle.
    let mut connection_slots = if let Some(b) = binding {
        let Some(slots) = spool
            .connection_upload_slots(b.session_id, config.connection_parallel_parts as usize, limit)
            .await?
        else {
            observation.grant("connection", limit, 0);
            monitoring::waiting(user_id, id, checkpoint, &observation).await;
            return Ok(TickReport {
                progress: read_progress(user_id, id).await?,
                outcome: TickOutcome::WaitingForCapacity,
                sample: BatchSample::default(),
            });
        };
        observation.grant("connection", limit, slots.len());
        Some(slots)
    } else {
        None
    };
    let limit = connection_slots.as_ref().map_or(limit, |slots| slots.len());
    // A saturated account must not reserve global permits.
    let mut account_slots = if let Some(b) = binding {
        let Some(slots) = spool
            .account_upload_slots(b.account_id, config.account_parallel_parts as usize, limit)
            .await?
        else {
            observation.grant("account", limit, 0);
            monitoring::waiting(user_id, id, checkpoint, &observation).await;
            return Ok(TickReport {
                progress: read_progress(user_id, id).await?,
                outcome: TickOutcome::WaitingForCapacity,
                sample: BatchSample::default(),
            });
        };
        observation.grant("account", limit, slots.len());
        Some(slots)
    } else {
        None
    };
    let limit = account_slots.as_ref().map_or(limit, |slots| slots.len());
    // DC is shared by distinct accounts; do not take global capacity until
    // the verified destination DC has admitted this batch.
    let mut dc_slots = if let Some(b) = binding {
        let Some(slots) = spool
            .dc_upload_slots(b.dc_id, config.dc_parallel_parts as usize, limit)
            .await?
        else {
            observation.grant("dc", limit, 0);
            monitoring::waiting(user_id, id, checkpoint, &observation).await;
            return Ok(TickReport {
                progress: read_progress(user_id, id).await?,
                outcome: TickOutcome::WaitingForCapacity,
                sample: BatchSample::default(),
            });
        };
        observation.grant("dc", limit, slots.len());
        Some(slots)
    } else {
        None
    };
    let wanted = dc_slots.as_ref().map_or(limit, |slots| slots.len());
    let Some(slots) = spool
        .upload_slots(config.global_parallel_parts as usize, wanted)
        .await?
    else {
        observation.grant("global", wanted, 0);
        monitoring::waiting(user_id, id, checkpoint, &observation).await;
        return Ok(TickReport {
            progress: read_progress(user_id, id).await?,
            outcome: TickOutcome::WaitingForCapacity,
            sample: BatchSample::default(),
        });
    };
    observation.grant("global", wanted, slots.len());
    let limit = slots.len();
    let capacity_limited = limit < (width.get() as usize).min(MAX_BATCH);
    if let Some(dc_slots) = dc_slots.as_mut() {
        dc_slots.truncate(limit);
    }
    if let Some(account_slots) = account_slots.as_mut() {
        account_slots.truncate(limit);
    }
    if let Some(connection_slots) = connection_slots.as_mut() {
        connection_slots.truncate(limit);
    }
    let lease = acquire(user_id, id, owner, LEASE_SECONDS).await?;
    // A fresh unbound transfer may have been bound while admission was in
    // progress. Never dispatch under a stale account snapshot.
    if crate::domains::telegram::provider::read(user_id, id).await? != binding {
        release(&lease, false).await?;
        return Err(crate::domains::telegram::provider::ProviderError::ScopeMismatch.into());
    }
    let snapshot = match batch(&lease, limit, transport.scope()).await {
        Ok(snapshot) => snapshot,
        Err(error) if matches!(error.downcast_ref::<DurableError>(), Some(DurableError::ClaimConflict)) => {
            pause_corrupt_source(&lease).await?;
            return Ok(TickReport {
                progress: read_progress(user_id, id).await?,
                outcome: TickOutcome::ReviewRequired,
                sample: BatchSample::default(),
            });
        }
        Err(error) => {
            let corrupt = matches!(
                error.downcast_ref::<DurableError>(),
                Some(DurableError::CorruptCheckpoint)
            );
            let _ = release(&lease, corrupt).await;
            return Err(error);
        }
    };
    if snapshot.progress.total == ByteCount::ZERO {
        release(&lease, true).await?;
        return Ok(TickReport {
            progress: snapshot.progress,
            outcome: TickOutcome::ReviewRequired,
            sample: BatchSample::default(),
        });
    }
    if snapshot.progress.confirmed == snapshot.progress.total {
        mark_parts_ready(&lease).await?;
        release(&lease, false).await?;
        return Ok(TickReport {
            progress: snapshot.progress,
            outcome: TickOutcome::ReadyToPublish,
            sample: BatchSample::default(),
        });
    }
    if snapshot.parts.is_empty() {
        observation.admitted(limit, 0);
        monitoring::leased(&lease, &observation).await;
        release(&lease, false).await?;
        return Ok(TickReport {
            progress: snapshot.progress,
            outcome: TickOutcome::WaitingForIngress,
            sample: BatchSample::default(),
        });
    }
    let file_id = match provider_id(&lease, transport.scope(), snapshot.provider.as_deref()).await {
        Ok(id) => id,
        Err(error) => {
            // No RPC was dispatched. A wrongly scoped caller must not hold the transfer hostage.
            let _ = release(&lease, false).await;
            return Err(error);
        }
    };
    let mut pending = Vec::with_capacity(limit);
    for index in snapshot.parts {
        let (data, digest) = match spool.read_part(&lease, index).await {
            Ok(part) => part,
            Err(error)
                if error
                    .downcast_ref::<SpoolError>()
                    .is_some_and(|e| matches!(e, SpoolError::Busy)) =>
            {
                break;
            }
            Err(error)
                if error
                    .downcast_ref::<SpoolError>()
                    .is_some_and(|e| matches!(e, SpoolError::Corrupt)) =>
            {
                pause_corrupt_source(&lease).await?;
                return Ok(TickReport {
                    progress: snapshot.progress,
                    outcome: TickOutcome::ReviewRequired,
                    sample: BatchSample::default(),
                });
            }
            Err(error) if spool::disk_failure(&error) => {
                release_with_reason(&lease, true, Some(RetryClass::Disk)).await?;
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        let part = PartUpload {
            file_id,
            total_bytes: snapshot.progress.total,
            part_count: snapshot.plan.part_count(),
            part_size: snapshot.part_size,
            index,
        };
        if binding.is_some() && !valid_part(part, data.len()) {
            release(&lease, true).await?;
            return Err(DurableError::CorruptCheckpoint.into());
        }
        pending.push((index, digest, part, data));
    }
    if pending.is_empty() {
        observation.admitted(limit, 0);
        monitoring::leased(&lease, &observation).await;
        release(&lease, false).await?;
        return Ok(TickReport {
            progress: snapshot.progress,
            outcome: TickOutcome::WaitingForIngress,
            sample: BatchSample::default(),
        });
    }
    if let Some(b) = binding {
        crate::domains::telegram::rpc::ensure_ready(service_owner, b.session_id).await?;
    }
    crate::domains::telegram::provider::check_scope(user_id, id, transport.scope()).await?;
    // Admission and cancellation serialize on the transfer row. A failed
    // admission cannot leave a prefix of committed claims for a never-sent batch.
    let admission = db::transaction(async |_| {
        let mut claimed = Vec::with_capacity(pending.len());
        for (index, digest, part, data) in pending {
            claimed.push((claim(&lease, index, digest).await?, part, data));
        }
        renew(&lease, LEASE_SECONDS).await?;
        Ok(claimed)
    })
    .await;
    let pending = match admission {
        Ok(pending) => pending,
        Err(error)
            if matches!(error.downcast_ref::<SpoolError>(), Some(SpoolError::Corrupt))
                || matches!(error.downcast_ref::<DurableError>(), Some(DurableError::ClaimConflict)) =>
        {
            pause_corrupt_source(&lease).await?;
            return Ok(TickReport {
                progress: snapshot.progress,
                outcome: TickOutcome::ReviewRequired,
                sample: BatchSample::default(),
            });
        }
        Err(error) => return Err(error),
    };
    observation.admitted(limit, pending.len());
    monitoring::leased(&lease, &observation).await;
    let mut sample = BatchSample {
        dispatched: pending.len() as u32,
        capacity_limited,
        ..Default::default()
    };
    let dispatch_started = std::time::Instant::now();
    let mut calls = FuturesUnordered::new();
    for (claim, part, data) in pending {
        calls.push(async move {
            let started = std::time::Instant::now();
            let length=data.len() as u64;
            tracing::info!(target:"roxifile_bench", transfer_id=id.get(), part=part.index.get(), "part RPC started");
            let result = tokio::time::timeout(Duration::from_secs(30), transport.send(part, data))
                .await
                .unwrap_or(Err(if transport.proxied() {SendError::ProxyUncertain} else {SendError::NetworkUncertain}));
            tracing::info!(target:"roxifile_bench", transfer_id=id.get(), part=part.index.get(), seconds=started.elapsed().as_secs_f64(), success=result.is_ok(), "part RPC");
            (claim, result, started.elapsed(),length)
        });
    }
    let mut failure = None;
    let mut db_failure = None;
    let mut provider_evidence_failed = false;
    let mut auth_failed = false;
    let mut invalid_session = false;
    let mut dc_migration = false;
    let mut missing_part = None;
    let mut missing_claims = Vec::new();
    let mut retry_claims = Vec::new();
    let mut other_failure = false;
    while let Some((claim, result, latency, length)) = calls.next().await {
        sample.max_latency = sample.max_latency.max(latency);
        let latency_ms = latency.as_millis().min(u128::from(u64::MAX)) as u64;
        crate::observability::metrics::record_upload_part(length, latency_ms, result.is_ok());
        match result {
            Ok(()) => {
                if let Err(error) = confirm_checkpoint(|| acknowledge_part(&lease, claim, true)).await {
                    db_failure = Some(error);
                } else {
                    sample.acknowledged += 1;
                    sample.acknowledged_bytes += length;
                }
            }
            Err(error) => {
                let retry_evidence = match error {
                    SendError::NetworkBeforeDispatch => Some("network_before_dispatch"),
                    SendError::ProxyBeforeDispatch => Some("proxy_before_dispatch"),
                    SendError::Temporary => Some("temporary_provider"),
                    SendError::RateLimited(_) => Some("rate_limited"),
                    _ => None,
                };
                if let SendError::RateLimited(seconds) = error {
                    sample.flood_wait_seconds = sample.flood_wait_seconds.max(seconds.max(1));
                }
                if matches!(error, SendError::ProxyBeforeDispatch | SendError::ProxyUncertain) {
                    sample.proxy_failures += 1;
                }
                if let Some(evidence) = retry_evidence {
                    sample.retryable_failures += 1;
                    retry_claims.push((claim, evidence));
                }
                let error = match error {
                    SendError::MissingMultipartPart(index)
                        if binding.is_some() && index < snapshot.plan.part_count() =>
                    {
                        missing_part.get_or_insert(index);
                        missing_claims.push(claim);
                        error
                    }
                    SendError::MissingMultipartPart(_) => {
                        other_failure = true;
                        SendError::Rejected
                    }
                    _ => {
                        other_failure = true;
                        error
                    }
                };
                if let SendError::DcMigration(target) = error {
                    dc_migration = true;
                    if let Some(b) = binding
                        && let Err(error) = crate::domains::telegram::rpc::record_dc_migration(
                            service_owner,
                            b.session_id,
                            crate::domains::telegram::rpc::DcMigrationRequired { target },
                        )
                        .await
                    {
                        provider_evidence_failed = true;
                        db_failure = Some(error);
                    }
                }
                if error == SendError::InvalidSession {
                    invalid_session = true;
                    if let Some(b) = binding
                        && let Err(error) =
                            crate::domains::telegram::rpc::record_invalid_session(service_owner, b.session_id).await
                    {
                        provider_evidence_failed = true;
                        db_failure = Some(error);
                    }
                }
                if error == SendError::AuthenticationRequired {
                    auth_failed = true;
                    if let Some(b) = binding
                        && let Err(error) =
                            crate::domains::telegram::rpc::record_authentication(service_owner, b.session_id).await
                    {
                        provider_evidence_failed = true;
                        db_failure = Some(error);
                    }
                }
                if let (Some(b), SendError::RateLimited(seconds)) = (binding, error)
                    && let Err(error) =
                        crate::domains::telegram::flood::record(service_owner, b.session_id, seconds).await
                {
                    provider_evidence_failed = true;
                    db_failure = Some(error);
                }
                // A definite rejection or uncertain remote result takes precedence over retry.
                failure = Some(match (failure, error) {
                    (
                        Some(
                            SendError::Uncertain
                            | SendError::NetworkUncertain
                            | SendError::ProxyUncertain
                            | SendError::Rejected,
                        ),
                        _,
                    ) => failure.unwrap(),
                    (
                        _,
                        SendError::Uncertain
                        | SendError::NetworkUncertain
                        | SendError::ProxyUncertain
                        | SendError::Rejected,
                    ) => error,
                    (Some(SendError::RateLimited(a)), SendError::RateLimited(b)) => SendError::RateLimited(a.max(b)),
                    (Some(SendError::RateLimited(a)), _) => SendError::RateLimited(a),
                    (_, SendError::RateLimited(b)) => SendError::RateLimited(b),
                    (Some(SendError::ProxyBeforeDispatch), _) => SendError::ProxyBeforeDispatch,
                    (_, SendError::ProxyBeforeDispatch) => SendError::ProxyBeforeDispatch,
                    (Some(SendError::NetworkBeforeDispatch), _) => SendError::NetworkBeforeDispatch,
                    (_, other) => other,
                });
            }
        }
    }
    if provider_evidence_failed {
        return Err(crate::domains::telegram::rpc::ProviderEvidenceUnstored.into());
    }
    if let Some(error) = db_failure {
        // A possibly committed ACK cannot be treated as a negative ACK.
        // Leave the lease/claim ledger intact for committed-state recovery.
        return Err(if database_failure(&error) {
            DatabaseCheckpoint.into()
        } else {
            error
        });
    }
    observation.measured(sample.acknowledged_bytes, dispatch_started.elapsed());
    monitoring::leased(&lease, &observation).await;
    let (progress, cancelled) = batch_progress(user_id, id).await?.ok_or(DurableError::NotOwned)?;
    if cancelled {
        return Ok(TickReport {
            progress,
            outcome: TickOutcome::CancellationObserved,
            sample,
        });
    }
    // Only a fully drained batch of explicit missing-part replies (and ACKs),
    // before ANY publication intent, may abandon the old temporary identifier.
    // One replacement at most; no broad retry-budget or scheduling change.
    if let Some(index) = missing_part
        && !other_failure
        && lease.generation.get() == 1
        && progress.ingress == progress.total
        && let Some(b) = binding
    {
        crate::domains::telegram::rpc::ensure_ready(service_owner, b.session_id).await?;
        crate::domains::telegram::provider::check_scope(user_id, id, transport.scope()).await?;
        let fresh = db::query!("SELECT ('x'||substr(replace(gen_random_uuid()::text,'-',''),1,16))::bit(64)::bigint")
            .scalar::<i64>()
            .await?
            .ok_or(DurableError::CorruptCheckpoint)?;
        if fresh != 0 && fresh != file_id {
            match restart_expired_telegram_generation(&lease, &format!("{}:{fresh}", b.scope()), index, &missing_claims)
                .await
            {
                Ok(_) => {
                    return Ok(TickReport {
                        progress: read_progress(user_id, id).await?,
                        outcome: TickOutcome::Progress,
                        sample,
                    });
                }
                Err(error) if matches!(error.downcast_ref::<DurableError>(), Some(DurableError::ClaimConflict)) => {
                    // Unknown historical claims: retain the old generation for review.
                }
                Err(error) => return Err(error),
            }
        }
    }
    if let Some(index) = missing_part {
        record_missing_multipart(&lease, index, false).await?;
    }
    let outcome = match failure {
        _ if invalid_session => {
            release_with_reason(&lease, true, Some(RetryClass::InvalidSession)).await?;
            TickOutcome::ReviewRequired
        }
        Some(SendError::InvalidSession) => unreachable!("invalid session recorded while draining"),
        _ if auth_failed => {
            release_with_reason(&lease, true, Some(RetryClass::Authentication)).await?;
            TickOutcome::ReviewRequired
        }
        Some(SendError::AuthenticationRequired) => unreachable!("authentication recorded while draining"),
        _ if dc_migration => {
            release_with_reason(&lease, true, Some(RetryClass::DcMigration)).await?;
            TickOutcome::ReviewRequired
        }
        Some(SendError::DcMigration(_)) => unreachable!("migration recorded while draining"),
        _ if missing_part.is_some() => {
            release_with_reason(&lease, true, Some(RetryClass::ExpiredMultipart)).await?;
            TickOutcome::ReviewRequired
        }
        Some(SendError::MissingMultipartPart(_)) => unreachable!("missing part recorded while draining"),
        Some(
            SendError::Temporary
            | SendError::NetworkBeforeDispatch
            | SendError::ProxyBeforeDispatch
            | SendError::RateLimited(_),
        ) => {
            let (class, delay) = match failure.unwrap() {
                SendError::RateLimited(seconds) => (RetryClass::RateLimited, seconds.max(1)),
                SendError::ProxyBeforeDispatch => (RetryClass::Proxy, 5),
                SendError::NetworkBeforeDispatch => (RetryClass::Network, 5),
                SendError::Temporary => (RetryClass::TemporaryProvider, 5),
                _ => unreachable!("retryable class"),
            };
            // Negative result evidence and retry admission are one transaction.
            // A crash before commit leaves unresolved claims quarantined.
            db::transaction(async |_| {
                for (claim, evidence) in retry_claims {
                    authorize_part_retry(&lease, claim, evidence).await?;
                }
                if delay > 86400 {
                    release_with_reason(&lease, true, Some(class)).await?;
                    Ok(TickOutcome::ReviewRequired)
                } else {
                    Ok(match schedule_retry(&lease, class, delay as i32).await? {
                        RetrySchedule::Scheduled => {
                            crate::observability::metrics::record_retry_scheduled();
                            TickOutcome::RetryScheduled
                        }
                        RetrySchedule::Exhausted => TickOutcome::ReviewRequired,
                    })
                }
            })
            .await?
        }

        Some(SendError::NetworkUncertain) => {
            // A socket error or timeout does not establish that the part was not accepted.
            release_with_reason(&lease, true, Some(RetryClass::Network)).await?;
            TickOutcome::ReviewRequired
        }
        Some(SendError::ProxyUncertain) => {
            release_with_reason(&lease, true, Some(RetryClass::Proxy)).await?;
            TickOutcome::ReviewRequired
        }
        Some(SendError::Rejected | SendError::Uncertain) => {
            // Dropping a future does not prove that the MTProto request stopped.
            // Retain source and require review; never automatically change generation.
            release(&lease, true).await?;
            TickOutcome::ReviewRequired
        }
        None if progress.confirmed == progress.total => {
            mark_parts_ready(&lease).await?;
            release(&lease, false).await?;
            TickOutcome::ReadyToPublish
        }
        None => {
            release(&lease, false).await?;
            TickOutcome::Progress
        }
    };
    Ok(TickReport {
        progress,
        outcome,
        sample,
    })
}

#[cfg(feature = "grammers-client")]
pub mod telegram {
    use super::*;
    use grammers_client::{Client, InvocationError, tl};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A fixed, explicitly authorized account and DC. No session credentials in the ledger.
    pub struct TelegramParts<'a> {
        client: &'a Client,
        ownership_failed: &'a AtomicBool,
        scope: String,
        dc: i32,
        proxied: bool,
    }

    impl<'a> TelegramParts<'a> {
        pub(crate) fn from_verified(
            client: &'a Client,
            ownership_failed: &'a AtomicBool,
            binding: crate::domains::telegram::provider::UploadBinding,
            proxied: bool,
        ) -> Self {
            Self {
                client,
                ownership_failed,
                scope: binding.scope(),
                dc: binding.dc_id,
                proxied,
            }
        }
    }

    impl PartTransport for TelegramParts<'_> {
        fn proxied(&self) -> bool {
            self.proxied
        }
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn send(&self, part: PartUpload, bytes: Vec<u8>) -> Result<(), SendError> {
            if self.ownership_failed.load(Ordering::Acquire) {
                return Err(SendError::Uncertain);
            }
            if !valid_part(part, bytes.len()) {
                return Err(SendError::Rejected);
            }
            let index = i32::try_from(part.index.get()).map_err(|_| SendError::Rejected)?;
            let count = i32::try_from(part.part_count).map_err(|_| SendError::Rejected)?;
            let result = if part.total_bytes.get() > 10 * 1024 * 1024 {
                self.client
                    .invoke_in_dc(
                        self.dc,
                        &tl::functions::upload::SaveBigFilePart {
                            file_id: part.file_id,
                            file_part: index,
                            file_total_parts: count,
                            bytes,
                        },
                    )
                    .await
            } else {
                self.client
                    .invoke_in_dc(
                        self.dc,
                        &tl::functions::upload::SaveFilePart {
                            file_id: part.file_id,
                            file_part: index,
                            bytes,
                        },
                    )
                    .await
            };
            match result {
                Ok(true) => Ok(()),
                Ok(false) => Err(SendError::Rejected),
                Err(InvocationError::Rpc(error)) if crate::domains::telegram::rpc::flood_seconds(&error).is_some() => {
                    Err(SendError::RateLimited(
                        crate::domains::telegram::rpc::flood_seconds(&error).unwrap(),
                    ))
                }
                Err(InvocationError::Rpc(error)) if crate::domains::telegram::rpc::is_temporary(&error) => {
                    Err(SendError::Temporary)
                }
                Err(InvocationError::Rpc(error)) if crate::domains::telegram::rpc::is_authentication(&error) => {
                    Err(SendError::AuthenticationRequired)
                }
                Err(InvocationError::Rpc(error)) if crate::domains::telegram::rpc::is_invalid_session(&error) => {
                    Err(SendError::InvalidSession)
                }
                Err(InvocationError::Rpc(error)) if crate::domains::telegram::rpc::dc_migration(&error).is_some() => {
                    Err(SendError::DcMigration(
                        crate::domains::telegram::rpc::dc_migration(&error).unwrap().target,
                    ))
                }
                Err(InvocationError::Rpc(error))
                    if crate::domains::telegram::rpc::missing_multipart_part(&error, part.part_count).is_some() =>
                {
                    Err(SendError::MissingMultipartPart(
                        crate::domains::telegram::rpc::missing_multipart_part(&error, part.part_count)
                            .unwrap()
                            .index,
                    ))
                }
                Err(InvocationError::Rpc(_)) => Err(SendError::Rejected),
                // Grammers exposes I/O errors from both connection setup and
                // the response path; the error alone is not proof of no send.
                Err(error) if self.proxied && crate::domains::networking::proxy::before_dispatch(&error) => {
                    Err(SendError::ProxyBeforeDispatch)
                }
                Err(InvocationError::Io(_) | InvocationError::Dropped(_)) if self.proxied => {
                    Err(SendError::ProxyUncertain)
                }
                Err(InvocationError::Io(_)) => Err(SendError::NetworkUncertain),
                Err(_) => Err(SendError::Uncertain),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn telegram_geometry_accepts_final_short_part_and_rejects_bad_requests() {
            let part = PartUpload {
                file_id: 1,
                total_bytes: ByteCount::new(524289).unwrap(),
                part_count: 2,
                part_size: 524288,
                index: PartIndex::new(1),
            };
            assert!(valid_part(part, 1));
            assert!(!valid_part(part, 2));
            assert!(!valid_part(
                PartUpload {
                    index: PartIndex::new(2),
                    ..part
                },
                1
            ));
            assert!(!valid_part(PartUpload { part_count: 1, ..part }, 1));
            assert!(!valid_part(PartUpload { part_size: 0, ..part }, 1));
            assert!(!valid_part(
                PartUpload {
                    part_size: 3000,
                    ..part
                },
                1
            ));
            assert!(valid_part(
                PartUpload {
                    index: PartIndex::new(0),
                    ..part
                },
                524288
            ));
        }
    }
}

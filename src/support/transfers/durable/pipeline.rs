//! Bounded dispatch of durable committed parts. No remote call runs in a DB transaction.
use super::{
    spool::{Spool, SpoolError},
    *,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{future::Future, time::Duration};

pub const MAX_BATCH: usize = 8;
pub mod adaptive;
const LEASE_SECONDS: i32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartUpload {
    pub file_id: i64,
    pub total_bytes: ByteCount,
    pub part_count: u32,
    pub part_size: u32,
    pub index: PartIndex,
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    #[error("temporary provider failure")]
    Temporary,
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
    fn send(&self, part: PartUpload, bytes: Vec<u8>) -> impl Future<Output = Result<(), SendError>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickOutcome {
    WaitingForIngress,
    Progress,
    ReadyToPublish,
    RetryScheduled,
    ReviewRequired,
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
        crate::support::telegram::provider::check_scope(lease.user_id,lease.id,scope).await?;
        let p=progress(&row)?;
        let (plan,cursor,width)=geometry(&row,p)?;
        let id=lease.id.0;
        let generation=lease.generation.get() as i64;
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
        Ok(Batch {progress:p,plan,part_size,provider:row.try_get("provider_upload_id")?,parts})
    }).await
}

async fn release(lease: &UploadLease, pause: bool) -> laravel::Result<()> {
    let id = lease.id.0;
    let user = lease.user_id;
    let fence = lease.fence;
    let generation = lease.generation.get() as i64;
    let owner = lease.owner.as_str();
    let changed=db::query!("UPDATE upload_transfers SET fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,state=CASE WHEN {pause} THEN 'paused' ELSE state END,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('transferring','ready_to_publish')").update().await?;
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
    let limit = (width.get() as usize).min(MAX_BATCH);
    crate::support::telegram::provider::check_scope(user_id, id, transport.scope()).await?;
    let lease = acquire(user_id, id, owner, LEASE_SECONDS).await?;
    let snapshot = match batch(&lease, limit, transport.scope()).await {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let _ = release(&lease, false).await;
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
            Err(error) => return Err(error),
        };
        let claim = claim(&lease, index, digest).await?;
        let part = PartUpload {
            file_id,
            total_bytes: snapshot.progress.total,
            part_count: snapshot.plan.part_count(),
            part_size: snapshot.part_size,
            index,
        };
        pending.push((claim, part, data));
    }
    if pending.is_empty() {
        release(&lease, false).await?;
        return Ok(TickReport {
            progress: snapshot.progress,
            outcome: TickOutcome::WaitingForIngress,
            sample: BatchSample::default(),
        });
    }
    renew(&lease, LEASE_SECONDS).await?;
    let mut sample = BatchSample {
        dispatched: pending.len() as u32,
        ..Default::default()
    };
    let mut calls = FuturesUnordered::new();
    for (claim, part, data) in pending {
        calls.push(async move {
            let started = std::time::Instant::now();
            tracing::info!(target:"roxifile_bench", transfer_id=id.get(), part=part.index.get(), "part RPC started");
            let result = tokio::time::timeout(Duration::from_secs(30), transport.send(part, data))
                .await
                .unwrap_or(Err(SendError::Uncertain));
            tracing::info!(target:"roxifile_bench", transfer_id=id.get(), part=part.index.get(), seconds=started.elapsed().as_secs_f64(), success=result.is_ok(), "part RPC");
            (claim, result, started.elapsed())
        });
    }
    let mut failure = None;
    let mut db_failure = None;
    while let Some((claim, result, latency)) = calls.next().await {
        sample.max_latency = sample.max_latency.max(latency);
        match result {
            Ok(()) => {
                if let Err(error) = acknowledge(&lease, claim).await {
                    db_failure = Some(error);
                } else {
                    sample.acknowledged += 1;
                }
            }
            Err(error) => {
                // A definite rejection or uncertain remote result takes precedence over retry.
                failure = Some(match (failure, error) {
                    (Some(SendError::Uncertain | SendError::Rejected), _) => failure.unwrap(),
                    (_, SendError::Uncertain | SendError::Rejected) => error,
                    (Some(SendError::RateLimited(a)), SendError::RateLimited(b)) => SendError::RateLimited(a.max(b)),
                    (Some(SendError::RateLimited(a)), _) => SendError::RateLimited(a),
                    (_, other) => other,
                });
            }
        }
    }
    if let Some(error) = db_failure {
        return Err(error);
    }
    let progress = read_progress(user_id, id).await?;
    let outcome = match failure {
        Some(SendError::Temporary | SendError::RateLimited(_)) => {
            let key = id.0;
            let retries = db::query!("SELECT retry_count FROM upload_transfers WHERE id={key} AND user_id={user_id}")
                .scalar::<i32>()
                .await?
                .ok_or(DurableError::NotOwned)?;
            let delay = match failure.unwrap() {
                SendError::RateLimited(seconds) => seconds.max(1),
                _ => 5,
            };
            if retries >= 5 || delay > 86400 {
                release(&lease, true).await?;
                TickOutcome::ReviewRequired
            } else {
                let class = if matches!(failure, Some(SendError::RateLimited(_))) {
                    RetryClass::RateLimited
                } else {
                    RetryClass::TemporaryProvider
                };
                schedule_retry(&lease, class, delay as i32).await?;
                TickOutcome::RetryScheduled
            }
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

    /// A fixed, explicitly authorized account and DC. No session credentials in the ledger.
    pub struct TelegramParts<'a> {
        client: &'a Client,
        scope: String,
        dc: i32,
    }

    impl<'a> TelegramParts<'a> {
        pub(crate) fn from_verified(
            client: &'a Client,
            binding: crate::support::telegram::provider::UploadBinding,
        ) -> Self {
            Self {
                client,
                scope: binding.scope(),
                dc: binding.dc_id,
            }
        }
    }

    fn valid_part(part: PartUpload, length: usize) -> bool {
        let start = u64::from(part.index.get()) * u64::from(part.part_size);
        part.file_id != 0
            && part.part_size != 0
            && part.part_size <= 524288
            && 524288_u32.is_multiple_of(part.part_size)
            && part.part_size.is_multiple_of(1024)
            && start < part.total_bytes.get()
            && u64::from(part.part_count) == part.total_bytes.get().div_ceil(u64::from(part.part_size))
            && part.index.get() < part.part_count
            && part.part_count <= 4000
            && length != 0
            && length as u64 == (part.total_bytes.get() - start).min(u64::from(part.part_size))
    }

    impl PartTransport for TelegramParts<'_> {
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn send(&self, part: PartUpload, bytes: Vec<u8>) -> Result<(), SendError> {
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
                Err(InvocationError::Rpc(error))
                    if matches!(error.name.as_str(), "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT") =>
                {
                    Err(SendError::RateLimited(error.value.unwrap_or(86401)))
                }
                Err(InvocationError::Rpc(error)) if error.code >= 500 => Err(SendError::Temporary),
                Err(InvocationError::Rpc(_)) => Err(SendError::Rejected),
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

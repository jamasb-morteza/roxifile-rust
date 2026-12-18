//! Single-host durable, read-only remote cache fill. Stable spool flock plus
//! PostgreSQL cursor/fence prevent two writers; fsync precedes cursor commit.
use super::*;
use crate::domains::telegram::{
    provider::{self, ProviderError, UploadBinding},
    publication::{PublicationTransport, ReferenceRefresh, RemoteReadError, check_document, reference_failure},
};
use serde::Serialize;

const CHUNK: u64 = 512 * 1024;
const CACHE_FAILURE_LIMIT: i32 = 5;
const CACHE_BACKOFF_BASE_SECONDS: u32 = 60;
const CACHE_BACKOFF_CAP_SECONDS: u32 = 900;
#[derive(Debug, Serialize)]
pub struct CacheProgress {
    pub state: String,
    pub confirmed_bytes: String,
    pub total_bytes: String,
}
#[derive(Debug, PartialEq, Eq)]
pub enum CacheTick {
    Progress,
    Ready,
    RetryWaiting,
    Failed,
    Idle,
}

impl Spool {
    pub async fn cache_status(&self, user: i64, object: i64) -> laravel::Result<CacheProgress> {
        let row=db::query!("SELECT o.size_bytes,t.spool_state,c.state,c.confirmed_bytes,c.removal_requested FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id LEFT JOIN download_cache c ON c.object_id=o.id AND c.user_id=o.user_id WHERE o.id={object} AND o.user_id={user} AND t.state='completed' AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)").select_one().await?.ok_or(DurableError::NotOwned)?;
        let size: i64 = row.try_get("size_bytes")?;
        let local = row.try_get::<String>("spool_state")? == "retained";
        let state = row
            .try_get::<Option<String>>("state")?
            .unwrap_or_else(|| "missing".into());
        Ok(CacheProgress {
            state: if local {
                "local".into()
            } else if row.try_get::<Option<bool>>("removal_requested")?.unwrap_or(false) {
                "removing".into()
            } else {
                state
            },
            confirmed_bytes: if local {
                size
            } else {
                row.try_get::<Option<i64>>("confirmed_bytes")?.unwrap_or(0)
            }
            .to_string(),
            total_bytes: size.to_string(),
        })
    }
    pub async fn request_cache(&self, user: i64, object: i64) -> laravel::Result<CacheProgress> {
        let identity = self.root_identity.as_str();
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        db::transaction(async |_|{
            let budget=db::query!("SELECT root_identity,global_limit,user_limit FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            if budget.try_get::<i64>("global_limit")?!=global || budget.try_get::<i64>("user_limit")?!=user_limit{return Err(SpoolError::Quota.into());}
            let persisted: String = budget.try_get("root_identity")?;
            if persisted != identity {
                if self.can_upgrade_legacy_identity(&persisted) {
                    db::query!("UPDATE upload_spool_budget SET root_identity={identity} WHERE singleton AND root_identity={persisted}").update().await?;
                    tracing::info!("Upgraded persisted spool root identity from legacy device id to persistent fsid");
                } else {
                    return Err(SpoolError::Quota.into());
                }
            }
            let status=self.cache_status(user,object).await?;
            if status.state!="missing"{return Ok(status);}
            let size=status.total_bytes.parse::<i64>()?;
            if size<=0{return Err(DurableError::CorruptCheckpoint.into());}
            let eligible=db::query!("SELECT EXISTS(SELECT 1 FROM upload_transfers t JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id WHERE t.id={object} AND t.user_id={user} AND b.available AND t.state='completed' AND t.spool_state='cleaned' AND t.spool_key IS NOT NULL AND s.state='authorized' AND s.invalid_session_at IS NULL AND s.verified_home_dc=b.dc_id)").scalar::<bool>().await?;
            if eligible!=Some(true){return Err(ProviderError::Unavailable.into());}
            ensure_capacity(self.root.clone(),self.min_free,size as u64).await?;
            let fits=db::query!("WITH reservations AS (SELECT user_id,total_bytes FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state<>'cleaned' UNION ALL SELECT user_id,total_bytes FROM download_cache UNION ALL SELECT user_id,reserved_bytes FROM source_repairs WHERE released_at IS NULL AND abandoned_at IS NULL) SELECT COALESCE(sum(total_bytes),0)+{size}<={global} AND COALESCE(sum(total_bytes) FILTER(WHERE user_id={user}),0)+{size}<={user_limit} FROM reservations").scalar::<bool>().await?;
            if fits!=Some(true){return Err(SpoolError::Quota.into());}
            db::query!("INSERT INTO download_cache(object_id,user_id,total_bytes) VALUES({object},{user},{size}) ON CONFLICT(object_id) DO NOTHING").insert().await?;
            self.cache_status(user,object).await
        }).await
    }

    pub async fn fill_cache(
        &self,
        transport: &impl PublicationTransport,
        b: UploadBinding,
    ) -> laravel::Result<CacheTick> {
        self.fill_cache_parallel(transport, b, 1).await
    }

    /// Bounded read-only batch. All local futures settle before any commit;
    /// only the contiguous successful prefix advances the cursor.
    pub async fn fill_cache_parallel(
        &self,
        transport: &impl PublicationTransport,
        b: UploadBinding,
        width: u32,
    ) -> laravel::Result<CacheTick> {
        if !(1..=4).contains(&width) {
            return Err(DurableError::InvalidConfiguration.into());
        }
        let object = b.transfer.get();
        let user = b.user_id;
        if provider::read(user, b.transfer).await? != Some(b) {
            return Err(ProviderError::ScopeMismatch.into());
        }
        let session_owner = provider::service_owner(b).await?;
        provider::check_scope(user, b.transfer, transport.scope()).await?;
        match crate::domains::telegram::rpc::ensure_ready(session_owner, b.session_id).await {
            Ok(()) => {}
            Err(error) if error.downcast_ref::<RemoteReadError>().is_some() => return Ok(CacheTick::Idle),
            Err(error) => return Err(error),
        }
        let identity = self.root_identity.as_str();
        let key=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={object} AND user_id={user} AND state='completed' AND spool_state='cleaned' AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").scalar::<String>().await?.ok_or(SpoolError::MissingBytes)?;
        let guard = match self.guard(&key).await {
            Ok(g) => g,
            Err(e)
                if e.downcast_ref::<SpoolError>()
                    .is_some_and(|e| matches!(e, SpoolError::Busy)) =>
            {
                return Ok(CacheTick::Idle);
            }
            Err(e) => return Err(e),
        };
        // The last rate-limited attempt keeps its full provider deadline.
        // Once it expires, the exhausted cache becomes failed without another RPC.
        let limit = CACHE_FAILURE_LIMIT;
        let exhausted=db::query!("UPDATE download_cache SET state='failed',retry_at=NULL,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND NOT removal_requested AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=download_cache.object_id AND r.user_id=download_cache.user_id) AND failures>={limit} AND (state='queued' OR (state='retry_waiting' AND retry_at<=clock_timestamp()))").update().await?;
        if exhausted == 1 {
            return Ok(CacheTick::Failed);
        }
        let row=db::query!("UPDATE download_cache SET fence=fence+1,state='queued',retry_at=NULL,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND NOT removal_requested AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=download_cache.object_id AND r.user_id=download_cache.user_id) AND (state='queued' OR (state='retry_waiting' AND retry_at<=clock_timestamp())) RETURNING fence,confirmed_bytes,total_bytes,failures").update_returning().await?;
        let Some(row) = row else { return Ok(CacheTick::Idle) };
        let fence: i64 = row.try_get("fence")?;
        let offset: i64 = row.try_get("confirmed_bytes")?;
        let total: i64 = row.try_get("total_bytes")?;
        let failures: i32 = row.try_get("failures")?;
        let result:laravel::Result<CacheTick> = async{
            let meta=db::query!("SELECT t.total_bytes,t.ingress_bytes,t.confirmed_bytes,t.generation,t.part_size,t.part_count,t.window_width,t.file_identifier,t.publication_key,o.sha256 FROM upload_transfers t JOIN storage_objects o ON o.id=t.id AND o.user_id=t.user_id WHERE t.id={object} AND t.user_id={user} AND t.state='completed' AND t.spool_state='cleaned' AND t.total_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.verified_bytes=o.size_bytes AND t.destination_verified_at=o.verified_at").select_one().await?.ok_or(DurableError::CorruptCheckpoint)?;
            let p=progress(&meta)?;let (plan,_,_)=geometry(&meta,p)?;
            let part_size=meta.try_get::<i64>("part_size")? as u64;
            if p.total.to_db()!=total || part_size==0 || !CHUNK.is_multiple_of(part_size) || plan.part_count()>4000 || (offset!=total && !(offset as u64).is_multiple_of(CHUNK)){return Err(DurableError::CorruptCheckpoint.into());}
            let parts=verified_parts(object,p.generation.get() as i64,&plan).await?;
            let digest:Vec<u8>=meta.try_get("sha256")?;
            let locator:String=meta.try_get("file_identifier")?;
            let message=locator.split(':').nth(3).and_then(|v|v.parse::<i32>().ok()).filter(|v|*v>0).ok_or(DurableError::CorruptCheckpoint)?;
            let publication:String=meta.try_get("publication_key")?;
            let random=publication.strip_prefix("telegram:publication:").and_then(|v|v.parse::<i64>().ok()).filter(|v|*v!=0).ok_or(DurableError::CorruptCheckpoint)?;
            let root=self.root.clone();let key_copy=key.clone();let io_guard=guard.clone();
            let file=tokio::task::spawn_blocking(move||->laravel::Result<File>{
                let _guard=io_guard;
                let file=open_private(&root,&key_name(&key_copy,"cache")?,offset==0)?;
                reconcile(&file,offset as u64)?;
                Ok(file)
            }).await?.map_err(classify_disk_io)?;
            let file=Arc::new(file);
            let mut next=offset;
            if offset<total {
                ensure_capacity(self.root.clone(),self.min_free,0).await?;
                // Refetch the exact document metadata every tick (fresh file reference).
                if self.cache_removal_requested(user,object).await? {return Ok(CacheTick::Idle);}
                let mut remote=crate::domains::telegram::rpc::call(b,async {tokio::time::timeout(std::time::Duration::from_secs(30),transport.inspect(message)).await.map_err(|_|ProviderError::Unavailable)?}).await?;
                if remote.locator.key()!=locator {return Err(ProviderError::ScopeMismatch.into());}
                check_document(&remote,b,message,FileSize::new(u64::try_from(total)?)?,random,None)?;
                let mut refresh=ReferenceRefresh::new(b,&remote,random);
                if self.cache_removal_requested(user,object).await? {return Ok(CacheTick::Idle);}
                crate::domains::telegram::rpc::ensure_ready(provider::service_owner(b).await?,b.session_id).await?;
                let offsets: Vec<_>=(0..width).map(|i|offset+i64::from(i)*CHUNK as i64).take_while(|start|*start<total).collect();
                let mut observation=super::download_monitoring::DownloadObservation::dispatched(width,offsets.len() as u32);
                super::download_monitoring::record(user,object,fence,&observation).await;
                let batch_started=std::time::Instant::now();
                let replies=futures_util::future::join_all(offsets.into_iter().map(|start|{
                    let location=&remote.location;
                    async move{
                        let chunk_started = std::time::Instant::now();
                        let bytes=crate::domains::telegram::rpc::record_error(b,async {
                            tokio::time::timeout(std::time::Duration::from_secs(30),transport.read_chunk(location,start)).await.map_err(|_|ProviderError::Unavailable)?
                        }.await).await;
                        let chunk_ms = chunk_started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
                        let chunk_len = bytes.as_ref().map_or(0, |v| v.len() as u64);
                        crate::observability::metrics::record_download_chunk(chunk_len, chunk_ms, bytes.is_ok());
                        (start,bytes)
                    }
                })).await;
                if replies.iter().any(|(_,r)|r.as_ref().err().is_some_and(|e|e.downcast_ref::<crate::domains::telegram::rpc::ProviderEvidenceUnstored>().is_some())) {return Err(crate::domains::telegram::rpc::ProviderEvidenceUnstored.into());}
                if replies.iter().any(|(_,r)|r.as_ref().err().is_some_and(|e|e.downcast_ref::<crate::domains::telegram::rpc::InvalidSession>().is_some())) {return Err(crate::domains::telegram::rpc::InvalidSession.into());}
                if replies.iter().any(|(_,r)|r.as_ref().err().is_some_and(|e|e.downcast_ref::<crate::domains::telegram::rpc::AuthenticationRequired>().is_some())) {return Err(crate::domains::telegram::rpc::AuthenticationRequired.into());}
                if let Some(error)=replies.iter().find_map(|(_,r)|r.as_ref().err()?.downcast_ref::<crate::domains::telegram::rpc::DcMigrationRequired>()) {return Err((*error).into());}
                // Account pacing applies to the whole batch, even when the
                // longest wait belongs to a later offset or cancellation is pending.
                if let Some(seconds)=replies.iter().filter_map(|(_,reply)| {
                    match reply.as_ref().err()?.downcast_ref::<RemoteReadError>()? {
                        RemoteReadError::RateLimited(seconds)=>Some(*seconds),
                    }
                }).max() {
                    return Err(RemoteReadError::RateLimited(seconds).into());
                }
                // Validate and commit in order even when RPCs finish out of order.
                let mut replies=replies.into_iter();
                while let Some((start,reply))=replies.next(){
                    // An uncertain RPC still takes the normal retry path; never
                    // erase its pacing deadline just because cancellation arrived.
                    if self.cache_removal_requested(user,object).await? {
                        return match std::iter::once(reply).chain(replies.map(|(_,r)|r)).find_map(Result::err) {
                            Some(error)=>Err(error),
                            None=>Ok(CacheTick::Idle),
                        };
                    }
                    let bytes=refresh.retry_expired(transport,&mut remote,start,reply,||async {
                        // The file guard spans refresh. Also recheck the exact
                        // cursor/fence and removal intent before each new RPC.
                        let valid=db::query!("SELECT EXISTS(SELECT 1 FROM download_cache WHERE object_id={object} AND user_id={user} AND fence={fence} AND state='queued' AND NOT removal_requested AND confirmed_bytes={start} AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id={object} AND r.user_id={user}))").scalar::<bool>().await?;
                        if valid!=Some(true){return Err(DurableError::NotOwned.into());}
                        Ok(())
                    }).await?;
                    let expected=(total-start).min(CHUNK as i64) as usize;
                    if start!=next || bytes.len()!=expected{return Err(DurableError::ClaimConflict.into());}
                    let first=(start as u64/part_size) as usize;
                    for (idx,chunk) in bytes.chunks(part_size as usize).enumerate(){
                        let (_,len,hash)=parts.get(first+idx).ok_or(DurableError::CorruptCheckpoint)?;
                        if chunk.len()!=*len || Sha256::digest(chunk).as_slice()!=hash{return Err(DurableError::ClaimConflict.into());}
                    }
                    provider::check_scope(user,b.transfer,transport.scope()).await?;
                    let io_guard=guard.clone();let f=file.clone();let io_spool=self.clone();
                    tokio::task::spawn_blocking(move||->laravel::Result<()>{
                        let _guard=io_guard;io_spool.write_checkpoint(&f,start as u64,&bytes)
                    }).await?.map_err(classify_disk_io)?;
                    next=start+expected as i64;
                    let count=db::query!("UPDATE download_cache SET confirmed_bytes={next},updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND fence={fence} AND state='queued' AND NOT removal_requested AND confirmed_bytes={start}").update().await?;
                    if count!=1{
                        if self.cache_removal_requested(user,object).await? {
                            return match replies.find_map(|(_,r)|r.err()) {
                                Some(error)=>Err(error),
                                None=>Ok(CacheTick::Idle),
                            };
                        }
                        return Err(DurableError::NotOwned.into());
                    }
                }
                observation.drained((next-offset) as u64,batch_started.elapsed());
                super::download_monitoring::record(user,object,fence,&observation).await;
            }
            if self.cache_removal_requested(user,object).await? {return Ok(CacheTick::Idle);}
            if next!=total{return Ok(CacheTick::Progress);}
            let io_guard=guard.clone();
            let hash=tokio::task::spawn_blocking(move||->laravel::Result<Vec<u8>>{
                use std::os::unix::fs::FileExt;
                let _guard=io_guard;
                let mut sha=Sha256::new();
                let mut buf=vec![0;MAX_CHUNK];
                for (start,len,expected) in parts {
                    file.read_exact_at(&mut buf[..len],start)?;
                    if Sha256::digest(&buf[..len]).as_slice()!=expected{return Err(DurableError::ClaimConflict.into());}
                    sha.update(&buf[..len]);
                }
                Ok(sha.finalize().to_vec())
            }).await?.map_err(classify_disk_io)?;
            if hash!=digest{return Err(DurableError::ClaimConflict.into());}
            provider::check_scope(user,b.transfer,transport.scope()).await?;
            let changed=db::query!("UPDATE download_cache SET state='ready',updated_at=clock_timestamp(),last_access_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND fence={fence} AND state='queued' AND NOT removal_requested AND confirmed_bytes=total_bytes").update().await?;
            if changed!=1{
                if self.cache_removal_requested(user,object).await? {return Ok(CacheTick::Idle);}
                return Err(DurableError::NotOwned.into());
            }
            Ok(CacheTick::Ready)
        }.await;
        match result {
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                if error
                    .downcast_ref::<crate::domains::telegram::rpc::ProviderEvidenceUnstored>()
                    .is_some()
                {
                    return Err(error);
                }
                if database_failure(&error) {
                    // A cursor UPDATE may already have committed. Do not write
                    // a guessed offset, spend a network retry, or truncate now.
                    return Err(DatabaseCheckpoint.into());
                }
                // Read-only RPCs may safely retry. Identity/digest conflicts
                // fail closed; generic transport failures retry conservatively.
                let current_failures = db::query!(
                    "SELECT failures FROM download_cache WHERE object_id={object} AND user_id={user} AND fence={fence}"
                )
                .scalar::<i32>()
                .await?
                .unwrap_or(failures);
                let rate_wait = error.downcast_ref::<RemoteReadError>().map(|error| match error {
                    RemoteReadError::RateLimited(seconds) => i64::from((*seconds).max(1)),
                });
                let previous = u32::try_from(current_failures).map_err(|_| DurableError::CorruptCheckpoint)?;
                let delay_ms = rate_wait.map(|seconds| seconds * 1000).unwrap_or_else(|| {
                    jittered_delay_ms(
                        RetryLane::Cache,
                        object,
                        previous,
                        CACHE_BACKOFF_BASE_SECONDS,
                        CACHE_BACKOFF_CAP_SECONDS,
                    ) as i64
                });
                let auth_failed = error
                    .downcast_ref::<crate::domains::telegram::rpc::AuthenticationRequired>()
                    .is_some()
                    || error
                        .downcast_ref::<crate::domains::telegram::rpc::InvalidSession>()
                        .is_some()
                    || error
                        .downcast_ref::<crate::domains::telegram::rpc::DcMigrationRequired>()
                        .is_some();
                let local_disk = disk_failure(&error);
                let blocked = auth_failed || local_disk;
                // Non-retryable errors never consume the retry budget. A
                // successful prefix also cannot replenish it. A new cache
                // reservation after explicit removal is a separate operation.
                let nonretryable = blocked
                    || reference_failure(&error)
                    || error.downcast_ref::<DurableError>().is_some()
                    || error.downcast_ref::<SpoolError>().is_some()
                    || error
                        .downcast_ref::<ProviderError>()
                        .is_some_and(|e| matches!(e, ProviderError::ScopeMismatch | ProviderError::Unsupported));
                let consume = !nonretryable;
                let terminal = nonretryable || (rate_wait.is_none() && current_failures >= limit - 1);
                let state = if blocked {
                    "paused"
                } else if terminal {
                    "failed"
                } else {
                    "retry_waiting"
                };
                let count=db::query!("UPDATE download_cache SET state={state},
                    failures=CASE WHEN {consume} AND failures<{limit} THEN failures+1 ELSE failures END,
                    retry_at=CASE WHEN {terminal} THEN NULL ELSE GREATEST(retry_at,clock_timestamp()+(CAST({delay_ms} AS double precision)*interval '1 millisecond')) END,
                    updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND fence={fence} AND state='queued'").update().await?;
                if count != 1 {
                    return Err(error);
                }
                if blocked || reference_failure(&error) {
                    return Err(error);
                }
                Ok(if terminal {
                    CacheTick::Failed
                } else {
                    CacheTick::RetryWaiting
                })
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum CacheAction {
    Pause,
    Resume,
    Cancel,
    Evict,
}

impl Spool {
    async fn cache_removal_requested(&self, user: i64, object: i64) -> laravel::Result<bool> {
        Ok(
            db::query!("SELECT removal_requested OR EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id={object} AND r.user_id={user}) FROM download_cache WHERE object_id={object} AND user_id={user}")
                .scalar::<bool>()
                .await?
                .unwrap_or(false),
        )
    }

    /// Cancel records durable intent even while a read batch holds the lock.
    /// Eviction and pause/resume still require the stable file lock.
    pub async fn control_cache(&self, user: i64, object: i64, action: CacheAction) -> laravel::Result<CacheProgress> {
        self.control_cache_inner(user, object, action, false).await
    }
    async fn control_cache_inner(
        &self,
        user: i64,
        object: i64,
        action: CacheAction,
        stale_only: bool,
    ) -> laravel::Result<CacheProgress> {
        let identity = self.root_identity.as_str();
        let key=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={object} AND user_id={user} AND state='completed' AND spool_state='cleaned' AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").scalar::<String>().await?.ok_or(SpoolError::MissingBytes)?;
        let _guard = match self.guard(&key).await {
            Ok(guard) => Some(guard),
            Err(error)
                if matches!(action, CacheAction::Cancel)
                    && error
                        .downcast_ref::<SpoolError>()
                        .is_some_and(|e| matches!(e, SpoolError::Busy)) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        db::transaction(async |_|{
            // Do not race a new reservation with physical removal.
            db::query!("SELECT singleton FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            let row=db::query!("SELECT state,failures,removal_requested,last_access_at<clock_timestamp()-interval '24 hours' AS stale,COALESCE(retry_at<=clock_timestamp(),false) AS retry_due FROM download_cache WHERE object_id={object} AND user_id={user} FOR UPDATE").select_one().await?;
            let Some(row)=row else{return self.cache_status(user,object).await};
            let state:String=row.try_get("state")?;
            if row.try_get::<bool>("removal_requested")? {
                return match action {
                    CacheAction::Cancel | CacheAction::Evict => self.cache_status(user,object).await,
                    _ => Err(laravel::abort_with(409,"Cache removal is pending.")),
                };
            }
            match action{
                CacheAction::Pause if state=="paused"=>{},
                CacheAction::Pause if state=="queued" || (state=="retry_waiting" && row.try_get::<bool>("retry_due")?)=>{
                    db::query!("UPDATE download_cache SET state='paused',retry_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user}").update().await?;
                },
                CacheAction::Resume if state=="queued"=>{},
                CacheAction::Resume if state=="paused"=>{
                    if row.try_get::<i32>("failures")?>=CACHE_FAILURE_LIMIT {
                        return Err(laravel::abort_with(409,"Cache retry budget exhausted."));
                    }
                    let b=provider::read(user,UploadId::from_db(object)?).await?.ok_or(SpoolError::MissingBytes)?;
                    if let Err(error)=provider::check_scope(user,b.transfer,&b.scope()).await {
                        if database_failure(&error){return Err(error);}
                        return Err(laravel::abort_with(409,"Storage connection unavailable."));
                    }
                    let session_owner = provider::service_owner(b).await?;
                    if let Err(error)=crate::domains::telegram::rpc::ensure_ready(session_owner,b.session_id).await {
                        if database_failure(&error){return Err(error);}
                        return Err(laravel::abort_with(409,"Storage connection is blocked."));
                    }
                    db::query!("UPDATE download_cache SET state='queued',fence=fence+1,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user}").update().await?;
                },
                CacheAction::Cancel if matches!(state.as_str(),"queued"|"paused"|"failed") || (state=="retry_waiting" && row.try_get::<bool>("retry_due")?)=>{
                    db::query!("UPDATE download_cache SET removal_requested=true,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user}").update().await?;
                },
                CacheAction::Evict if state=="ready" && (!stale_only || row.try_get::<bool>("stale")?)=>{
                    let recoverable=db::query!("SELECT EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id WHERE b.transfer_id={object} AND b.user_id={user} AND b.available AND s.state='authorized' AND s.invalid_session_at IS NULL AND s.verified_home_dc=b.dc_id)").scalar::<bool>().await?;
                    if recoverable!=Some(true){return Err(laravel::abort_with(409,"Cannot evict cache of unavailable storage connection."));}

                    db::query!("UPDATE download_cache SET removal_requested=true,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={user}").update().await?;
                },
                _=>return Err(laravel::abort_with(409,"Cache state does not permit this operation.")),
            }
            self.cache_status(user,object).await
        }).await
    }
    // Intent is committed before unlink; the same durable row remains until
    // directory fsync succeeds. Repeating after a crash is safe.
    async fn finish_cache_removal(&self, user: i64, object: i64) -> laravel::Result<bool> {
        let identity = self.root_identity.as_str();
        let key=db::query!("SELECT t.spool_key::text FROM upload_transfers t JOIN download_cache c ON c.object_id=t.id AND c.user_id=t.user_id WHERE t.id={object} AND t.user_id={user} AND t.state='completed' AND t.spool_state='cleaned' AND c.removal_requested AND (c.retry_at IS NULL OR c.retry_at<=clock_timestamp()) AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").scalar::<String>().await?;
        let Some(key) = key else { return Ok(false) };
        let guard = match self.guard(&key).await {
            Ok(guard) => guard,
            Err(error)
                if error
                    .downcast_ref::<SpoolError>()
                    .is_some_and(|e| matches!(e, SpoolError::Busy)) =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let pending=db::query!("SELECT removal_requested AND (retry_at IS NULL OR retry_at<=clock_timestamp()) FROM download_cache WHERE object_id={object} AND user_id={user}").scalar::<bool>().await?;
        if pending != Some(true) {
            return Ok(false);
        }
        self.remove_cache_file(&key, guard.clone()).await?;
        let removed = db::transaction(async |_| {
            db::query!("SELECT singleton FROM upload_spool_budget WHERE singleton FOR UPDATE")
                .select_one()
                .await?
                .ok_or(SpoolError::Quota)?;
            db::query!("DELETE FROM download_cache WHERE object_id={object} AND user_id={user} AND removal_requested")
                .delete()
                .await
        })
        .await?;
        drop(guard);
        Ok(removed == 1)
    }

    pub async fn reconcile_download_cache_removals(&self) -> laravel::Result<u32> {
        let rows=db::query!("SELECT user_id,object_id FROM download_cache WHERE removal_requested AND (retry_at IS NULL OR retry_at<=clock_timestamp()) ORDER BY updated_at,object_id LIMIT 8").select().await?;
        let mut removed = 0;
        for row in rows {
            let user = row.try_get::<i64>("user_id")?;
            let object = row.try_get::<i64>("object_id")?;
            match self.finish_cache_removal(user, object).await {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(error) => tracing::warn!(object_id=object,error=%error,"Cache removal will retry"),
            }
        }
        Ok(removed)
    }

    async fn remove_cache_file(&self, key: &str, guard: Arc<File>) -> laravel::Result<()> {
        let root = self.root.clone();
        let name = key_name(key, "cache")?;
        tokio::task::spawn_blocking(move || -> laravel::Result<()> {
            let _guard = guard;
            match fs::openat(
                &*root,
                &name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            ) {
                Ok(fd) => {
                    let file = File::from(fd);
                    private_file(&file, false)?;
                    drop(file);
                    fs::unlinkat(&*root, &name, AtFlags::empty())?;
                }
                Err(rustix::io::Errno::NOENT) => {}
                Err(e) => return Err(e.into()),
            }
            root.sync_all()?;
            Ok(())
        })
        .await?
    }

    /// Bounded LRU maintenance. Only ready caches are eligible. Original
    /// upload spool, partial downloads and remote documents are untouched.
    pub async fn prune_download_cache(&self) -> laravel::Result<u32> {
        let root = self.root.clone();
        let free = tokio::task::spawn_blocking(move || {
            let s = fs::fstatvfs(&*root)?;
            Ok::<u64, rustix::io::Errno>(s.f_bavail.saturating_mul(s.f_frsize))
        })
        .await??;
        let pressure = free < self.min_free.get().saturating_mul(2);
        let rows=db::query!("SELECT user_id,object_id FROM download_cache WHERE state='ready' AND NOT removal_requested AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=download_cache.object_id AND r.user_id=download_cache.user_id) AND ({pressure} OR last_access_at<clock_timestamp()-interval '24 hours') ORDER BY last_access_at,object_id LIMIT 8").select().await?;
        let mut removed = self.reconcile_download_cache_removals().await?;
        for row in rows {
            let user = row.try_get::<i64>("user_id")?;
            let id = row.try_get::<i64>("object_id")?;
            match self.control_cache_inner(user, id, CacheAction::Evict, !pressure).await {
                Ok(status) if status.state == "removing" => match self.finish_cache_removal(user, id).await {
                    Ok(true) => removed += 1,
                    Ok(false) => {}
                    Err(error) => tracing::warn!(object_id=id,error=%error,"Cache eviction will retry"),
                },
                Ok(_) => {}
                Err(e) => tracing::debug!(object_id=id,error=%e,"Cache eviction skipped"),
            }
        }
        Ok(removed)
    }
}

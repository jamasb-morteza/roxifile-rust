//! Single-host private spool. Stable lock files serialize physical access across
//! processes. PostgreSQL owns committed offsets and reservations.
use super::*;
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

pub const MAX_CHUNK: usize = 1024 * 1024;
/// Limit outstanding ingress once a forwarding provider has been bound.
pub const MAX_FORWARD_BACKLOG: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub(super) struct SourcePartDigest {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub digest: [u8; 32],
}

#[derive(Debug, Clone)]
pub struct TusReservationOptions {
    pub metadata: String,
    pub ttl_seconds: i32,
}

#[derive(Debug, Error)]
pub enum SpoolError {
    #[error("spool root or file is not private and owned by the service user")]
    UnsafePath,
    #[error("spool quota exceeded or configuration differs from the persisted budget")]
    Quota,
    #[error("insufficient free disk space")]
    DiskSpace,
    #[error("forwarding backlog is at capacity")]
    Backpressure,
    #[error("spool is busy")]
    Busy,
    #[error("spool is missing committed bytes")]
    MissingBytes,
    #[error("committed source bytes do not match their durable digest")]
    Corrupt,
    #[error("invalid or oversized spool chunk")]
    Chunk,
}

pub struct PublicationSource {
    pub size: FileSize,
    pub parts: u32,
    pub provider_id: String,
    pub sha256: Sha256Digest,
    pub md5: String,
}

#[derive(Clone)]
pub struct Spool {
    root: Arc<File>,
    root_identity: String,
    global_limit: ByteCount,
    user_limit: ByteCount,
    min_free: ByteCount,
}

fn private_file(file: &File, directory: bool) -> laravel::Result<()> {
    let m = file.metadata()?;
    if m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o777 != if directory { 0o700 } else { 0o600 }
        || if directory {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        }
    {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(())
}

fn open_private(root: &File, name: &str, create: bool) -> laravel::Result<File> {
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let flags = if create { flags | OFlags::CREATE } else { flags };
    let fd = match fs::openat(root, name, flags, Mode::RUSR | Mode::WUSR) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Err(SpoolError::MissingBytes.into()),
        Err(error) => return Err(error.into()),
    };
    let file = File::from(fd);
    private_file(&file, false)?;
    Ok(file)
}

fn key_name(key: &str, suffix: &str) -> laravel::Result<String> {
    if key.len() != 36
        || !key.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(format!("{key}.{suffix}"))
}

fn lock(root: &File, key: &str) -> laravel::Result<Arc<File>> {
    let f = open_private(root, &key_name(key, "lock")?, true)?;
    match fs::flock(&f, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Arc::new(f)),
        Err(rustix::io::Errno::WOULDBLOCK) => Err(SpoolError::Busy.into()),
        Err(e) => Err(e.into()),
    }
}

async fn ensure_capacity(root: Arc<File>, min_free: ByteCount, additional: u64) -> laravel::Result<()> {
    let free = tokio::task::spawn_blocking(move || {
        let stat = fs::fstatvfs(&*root)?;
        Ok::<u64, rustix::io::Errno>(stat.f_bavail.saturating_mul(stat.f_frsize))
    })
    .await??;
    let available = i64::try_from(free).unwrap_or(i64::MAX);
    let additional = i64::try_from(additional).map_err(|_| SpoolError::DiskSpace)?;
    let min_free = min_free.to_db();
    let fits = db::query!("SELECT COALESCE(sum(total_bytes-ingress_bytes) FILTER (WHERE state NOT IN ('cancelled','failed')),0)+(SELECT COALESCE(sum(total_bytes-confirmed_bytes),0) FROM download_cache)+(SELECT COALESCE(sum(reserved_bytes),0) FROM source_repairs WHERE state='pending' AND abandoned_at IS NULL)+{additional}+{min_free} <= {available} FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state <> 'cleaned'").scalar::<bool>().await?;
    if fits != Some(true) {
        return Err(SpoolError::DiskSpace.into());
    }
    Ok(())
}

fn reconcile(file: &File, committed: u64) -> laravel::Result<()> {
    let len = file.metadata()?.len();
    if len < committed {
        return Err(SpoolError::MissingBytes.into());
    }
    if len > committed {
        file.set_len(committed)?;
        file.sync_all()?;
    }
    Ok(())
}

/// A stable local lock is retained by the session adapter, including while
/// any sender still owns it. The identity never contains session credentials.
#[cfg(feature = "grammers-client")]
pub(crate) struct SessionProcessGuard {
    _file: File,
    pub(crate) identity: String,
}

impl Spool {
    /// Root must already exist, be mode 0700, and have trusted ancestors.
    /// The deployment must use a separate persistent root per database/host.
    pub fn open(
        root: &Path,
        global_limit: ByteCount,
        user_limit: ByteCount,
        min_free: ByteCount,
    ) -> laravel::Result<Self> {
        if user_limit == ByteCount::ZERO || user_limit > global_limit {
            return Err(SpoolError::Quota.into());
        }
        let root = File::from(fs::open(
            root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        private_file(&root, true)?;
        let m = root.metadata()?;
        let root_identity = format!("{}:{}", m.dev(), m.ino());
        Ok(Self {
            root: Arc::new(root),
            root_identity,
            global_limit,
            user_limit,
            min_free,
        })
    }

    /// Recovery must open the original existing inode, never create a new lock.
    #[cfg(feature = "grammers-client")]
    pub(crate) fn lock_session(&self, user: i64, id: i64, create: bool) -> laravel::Result<SessionProcessGuard> {
        if user <= 0 || id <= 0 {
            return Err(SpoolError::UnsafePath.into());
        }
        let machine = std::fs::read_to_string("/etc/machine-id")?;
        let machine = machine.trim();
        if machine.len() != 32 || !machine.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SpoolError::UnsafePath.into());
        }
        let name = format!(".telegram-session-{user}-{id}.lock");
        let mut file = open_private(&self.root, &name, create)?;
        match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return Err(SpoolError::Busy.into()),
            Err(error) => return Err(error.into()),
        }
        let mut nonce = [0u8; 32];
        if file.metadata()?.len() == 0 && create {
            getrandom::fill(&mut nonce).map_err(|_| std::io::Error::other("randomness unavailable"))?;
            file.write_all(&nonce)?;
            file.sync_all()?;
            self.root.sync_all()?;
        } else {
            if file.metadata()?.len() != 32 {
                return Err(SpoolError::UnsafePath.into());
            }
            file.read_exact(&mut nonce)?;
        }
        // Verify that the name still refers to the same locked file.
        let check = open_private(&self.root, &name, false)?;
        let metadata = file.metadata()?;
        let other = check.metadata()?;
        if metadata.dev() != other.dev() || metadata.ino() != other.ino() {
            return Err(SpoolError::UnsafePath.into());
        }
        let mut hash = Sha256::new();
        hash.update(format!(
            "roxifile-session-v1:{machine}:{}:{}:{}:{user}:{id}:",
            self.root_identity,
            metadata.dev(),
            metadata.ino()
        ));
        hash.update(nonce);
        let identity = hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        Ok(SessionProcessGuard { _file: file, identity })
    }

    /// One automatic supervisor per private spool root. PostgreSQL session
    /// ownership remains authoritative; this lock only bounds local admission.
    #[cfg(feature = "grammers-client")]
    pub(crate) fn lock_supervisor(&self) -> laravel::Result<File> {
        let file = open_private(&self.root, ".transfer-supervisor.lock", true)?;
        match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(file),
            Err(rustix::io::Errno::WOULDBLOCK) => Err(SpoolError::Busy.into()),
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(feature = "grammers-client")]
    pub(crate) async fn supervisor_root_ready(&self) -> laravel::Result<bool> {
        self.retirement_root_matches().await
    }

    /// Reserve the whole declared length before creating a managed transfer.
    /// A single database budget row serializes reservations across users.
    pub async fn reserve(
        &self,
        user_id: i64,
        size: FileSize,
        part_size: NonZeroU32,
        provider_limit: NonZeroU32,
        width: NonZeroU32,
    ) -> laravel::Result<UploadId> {
        self.reserve_inner(user_id, size, part_size, provider_limit, width, None)
            .await
    }

    /// Reserve spool capacity and create a TUS resource in the same PostgreSQL transaction.
    pub async fn reserve_tus(
        &self,
        user_id: i64,
        size: FileSize,
        part_size: NonZeroU32,
        provider_limit: NonZeroU32,
        width: NonZeroU32,
        options: TusReservationOptions,
    ) -> laravel::Result<(String, i64)> {
        if options.metadata.len() > 65536 || !(60..=604800).contains(&options.ttl_seconds) {
            return Err(DurableError::InvalidConfiguration.into());
        }
        db::transaction(async |_| {
        let id = self
            .reserve_inner(
                user_id,
                size,
                part_size,
                provider_limit,
                width,
                Some((options.metadata, options.ttl_seconds)),
            )
            .await?;
        let key = id.get();
        let row = db::query!("SELECT tus_id::text AS public_id,floor(extract(epoch FROM tus_expires_at))::bigint AS expires_at FROM upload_transfers WHERE id={key} AND tus_enabled")
            .select_one().await?.ok_or(DurableError::CorruptCheckpoint)?;
        Ok((row.try_get("public_id")?, row.try_get("expires_at")?))
        }).await
    }

    async fn reserve_inner(
        &self,
        user_id: i64,
        size: FileSize,
        part_size: NonZeroU32,
        provider_limit: NonZeroU32,
        width: NonZeroU32,
        tus: Option<(String, i32)>,
    ) -> laravel::Result<UploadId> {
        if part_size.get() as usize > MAX_CHUNK {
            return Err(DurableError::InvalidConfiguration.into());
        }
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        let identity = self.root_identity.as_str();
        db::transaction(async |_| {
            db::query!("INSERT INTO upload_spool_budget (singleton,root_identity,global_limit,user_limit) VALUES (true,{identity},{global},{user_limit}) ON CONFLICT (singleton) DO NOTHING").insert().await?;
            let budget=db::query!("SELECT root_identity,global_limit,user_limit FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            if budget.try_get::<String>("root_identity")? != identity || budget.try_get::<i64>("global_limit")? != global || budget.try_get::<i64>("user_limit")? != user_limit { return Err(SpoolError::Quota.into()); }
            let size_db=size.to_db();
            ensure_capacity(self.root.clone(), self.min_free, size.get()).await?;
            let fits=db::query!("SELECT COALESCE(sum(total_bytes),0)+(SELECT COALESCE(sum(total_bytes),0) FROM download_cache)+(SELECT COALESCE(sum(reserved_bytes),0) FROM source_repairs WHERE released_at IS NULL AND abandoned_at IS NULL)+{size_db} <= {global} AND COALESCE(sum(total_bytes) FILTER (WHERE user_id={user_id}),0)+(SELECT COALESCE(sum(total_bytes),0) FROM download_cache WHERE user_id={user_id})+(SELECT COALESCE(sum(reserved_bytes),0) FROM source_repairs WHERE user_id={user_id} AND released_at IS NULL AND abandoned_at IS NULL)+{size_db} <= {user_limit} FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state<>'cleaned'").scalar::<bool>().await?;
            if fits!=Some(true) { return Err(SpoolError::Quota.into()); }
            let id=create(user_id,size,part_size,provider_limit,width).await?;
            let key=id.get();
            let changed=db::query!("UPDATE upload_transfers SET spool_key=gen_random_uuid() WHERE id={key} AND spool_key IS NULL").update().await?;
            if changed!=1 { return Err(DurableError::CorruptCheckpoint.into()); }
            if let Some((metadata, ttl)) = &tus {
                let metadata = metadata.as_str();
                let ttl = *ttl;
                let enabled = db::query!("UPDATE upload_transfers SET tus_enabled=true,ingress_integrity='verified',tus_metadata={metadata},tus_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl} AS double precision)) WHERE id={key} AND tus_enabled=false AND ingress_bytes=0").update().await?;
                if enabled != 1 { return Err(DurableError::CorruptCheckpoint.into()); }
            }
            Ok(id)
        }).await
    }

    async fn key(&self, lease: &UploadLease) -> laravel::Result<String> {
        let id = lease.id.0;
        let user = lease.user_id;
        let identity = self.root_identity.as_str();
        db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user} AND spool_key IS NOT NULL AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").scalar::<String>().await?.ok_or_else(||DurableError::NotOwned.into())
    }

    async fn key_ingress(&self, lease: &IngressLease) -> laravel::Result<String> {
        let id = lease.id.0;
        let user = lease.user_id;
        let identity = self.root_identity.as_str();
        db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user} AND tus_enabled AND spool_key IS NOT NULL AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})")
            .scalar::<String>().await?.ok_or_else(||DurableError::NotOwned.into())
    }

    async fn guard(&self, key: &str) -> laravel::Result<Arc<File>> {
        let root = self.root.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || lock(&root, &key)).await?
    }

    /// One bounded chunk. Lock survives cancellation of the async caller while
    /// blocking I/O is still running. Sync file and directory before DB commit.
    /// A failed/ambiguous commit leaves a tail for the next recovery, not a rollback truncate.
    pub async fn append(
        &self,
        lease: &UploadLease,
        expected: ByteCount,
        data: Vec<u8>,
    ) -> laravel::Result<DurableProgress> {
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(SpoolError::Chunk.into());
        }
        let length = ByteCount::new(data.len() as u64)?;
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = locked(lease).await?;
            if row.try_get::<bool>("tus_enabled")? {
                return Err(DurableError::InvalidConfiguration.into());
            }
            let mut p = progress(&row)?;
            let next = expected.checked_add(length)?;
            if p.ingress != expected || next > p.total {
                return Err(DurableError::IngressConflict.into());
            }
            ensure_capacity(root.clone(), self.min_free, 0).await?;
            let io_guard = guard.clone();
            tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard = io_guard;
                let name = key_name(&key, "data")?;
                let mut file = open_private(&root, &name, expected == ByteCount::ZERO)?;
                reconcile(&file, expected.get())?;
                file.seek(SeekFrom::Start(expected.get()))?;
                file.write_all(&data)?;
                file.sync_all()?;
                root.sync_all()?;
                Ok(())
            })
            .await??;
            persist(lease, next, p.confirmed).await?;
            p.ingress = next;
            Ok(p)
        })
        .await
    }

    /// Append browser bytes under the independent ingress fence. The same stable file lock
    /// serializes this operation against worker reads, without taking the worker's lease.
    pub async fn append_ingress(
        &self,
        lease: &IngressLease,
        expected: ByteCount,
        data: Vec<u8>,
    ) -> laravel::Result<DurableProgress> {
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(SpoolError::Chunk.into());
        }
        let length = ByteCount::new(data.len() as u64)?;
        let key = self.key_ingress(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = super::locked_ingress(lease).await?;
            let mut p = progress(&row)?;
            let next = expected.checked_add(length)?;
            if p.ingress != expected || next > p.total {
                return Err(DurableError::IngressConflict.into());
            }
            if row.try_get::<Option<String>>("provider_upload_id")?.is_some()
                && next.get() - p.confirmed.get() > MAX_FORWARD_BACKLOG
            {
                return Err(SpoolError::Backpressure.into());
            }
            let verified = match row.try_get::<String>("ingress_integrity")?.as_str() {
                "legacy" => false,
                "verified" => true,
                _ => return Err(DurableError::CorruptCheckpoint.into()),
            };
            let mut completed_ranges = Vec::new();
            if verified {
                let (plan, _, _) = super::geometry(&row, p)?;
                let part_size =
                    u64::try_from(row.try_get::<i64>("part_size")?).map_err(|_| DurableError::CorruptCheckpoint)?;
                let mut index =
                    u32::try_from(expected.get() / part_size).map_err(|_| DurableError::CorruptCheckpoint)?;
                while index < plan.part_count() {
                    let range = plan.part(PartIndex::new(index))?;
                    if range.end() <= expected {
                        index += 1;
                        continue;
                    }
                    if range.end() > next {
                        break;
                    }
                    completed_ranges.push(range);
                    index += 1;
                }
            }
            ensure_capacity(root.clone(), self.min_free, 0).await?;
            let io_guard = guard.clone();
            let digests = tokio::task::spawn_blocking(move || -> laravel::Result<Vec<SourcePartDigest>> {
                let _guard = io_guard;
                let name = key_name(&key, "data")?;
                let mut file = open_private(&root, &name, expected == ByteCount::ZERO)?;
                reconcile(&file, expected.get())?;
                file.seek(SeekFrom::Start(expected.get()))?;
                file.write_all(&data)?;
                file.sync_all()?;
                root.sync_all()?;
                let mut digests = Vec::with_capacity(completed_ranges.len());
                for range in completed_ranges {
                    let length = usize::try_from(range.len()).map_err(|_| SpoolError::Chunk)?;
                    let mut bytes = vec![0; length];
                    file.seek(SeekFrom::Start(range.start().get()))?;
                    file.read_exact(&mut bytes)?;
                    digests.push(SourcePartDigest {
                        index: range.index().get(),
                        start: range.start().get(),
                        end: range.end().get(),
                        digest: Sha256::digest(&bytes).into(),
                    });
                }
                Ok(digests)
            })
            .await??;
            super::persist_ingress(lease, next, &digests).await?;
            p.ingress = next;
            Ok(p)
        })
        .await
    }

    /// Repair a synced but uncommitted tail; never silently repair missing committed bytes.
    pub async fn recover(&self, lease: &UploadLease) -> laravel::Result<DurableProgress> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = locked(lease).await?;
            let p = progress(&row)?;
            let io_guard = guard.clone();
            tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard = io_guard;
                let file = open_private(&root, &key_name(&key, "data")?, p.ingress == ByteCount::ZERO)?;
                reconcile(&file, p.ingress.get())?;
                file.sync_all()?;
                root.sync_all()?;
                Ok(())
            })
            .await??;
            persist(lease, p.ingress, p.confirmed).await?;
            Ok(p)
        })
        .await
    }

    /// Read only a bounded, committed part. Return its actual source digest.
    pub async fn read_part(&self, lease: &UploadLease, part: PartIndex) -> laravel::Result<(Vec<u8>, Sha256Digest)> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = locked(lease).await?;
            let p = progress(&row)?;
            let (plan, _, _) = geometry(&row, p)?;
            let range = plan.part(part)?;
            if range.end() > p.ingress || range.len() > MAX_CHUNK as u64 {
                return Err(SpoolError::Chunk.into());
            }
            let integrity = row.try_get::<bool>("tus_enabled")?
                && row.try_get::<String>("ingress_integrity")? == "verified";
            let expected_digest = if integrity {
                let id = lease.id.0;
                let index = i64::from(part.get());
                let source = db::query!("SELECT start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} AND part_index={index}")
                    .select_one().await?.ok_or(SpoolError::Corrupt)?;
                if source.try_get::<i64>("start_byte")? != range.start().to_db()
                    || source.try_get::<i64>("end_byte")? != range.end().to_db()
                {
                    return Err(SpoolError::Corrupt.into());
                }
                Some(<[u8; 32]>::try_from(source.try_get::<Vec<u8>>("digest")?).map_err(|_| SpoolError::Corrupt)?)
            } else {
                None
            };
            let io_guard = guard.clone();
            let result = tokio::task::spawn_blocking(move || -> laravel::Result<(Vec<u8>, Sha256Digest)> {
                let _guard = io_guard;
                let mut file = open_private(&root, &key_name(&key, "data")?, false)?;
                if file.metadata()?.len() < p.ingress.get() {
                    return Err(SpoolError::MissingBytes.into());
                }
                file.seek(SeekFrom::Start(range.start().get()))?;
                let mut data = vec![0; range.len() as usize];
                file.read_exact(&mut data)?;
                let digest = Sha256Digest::from_bytes(Sha256::digest(&data).into());
                if expected_digest.is_some_and(|expected| expected != *digest.as_bytes()) {
                    return Err(SpoolError::Corrupt.into());
                }
                Ok((data, digest))
            })
            .await??;
            persist(lease, p.ingress, p.confirmed).await?;
            Ok(result)
        })
        .await
    }

    /// Re-read all acknowledged ranges before publication. Memory is bounded by
    /// one part plus the digest ledger; no transaction spans the filesystem scan.
    pub async fn publication_source(&self, lease: &UploadLease) -> laravel::Result<PublicationSource> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        let id = lease.id.0;
        let user = lease.user_id;
        let fence = lease.fence;
        let generation = lease.generation.get() as i64;
        let owner = lease.owner.as_str();
        let row = db::query!("SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,part_size,part_count,window_width,provider_upload_id FROM upload_transfers WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='ready_to_publish' AND spool_state='retained' AND confirmed_bytes=total_bytes AND publication_key IS NULL AND (NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at>clock_timestamp())))").select_one().await?.ok_or(DurableError::NotOwned)?;
        let p = progress(&row)?;
        let (plan, _, _) = geometry(&row, p)?;
        if p.total == ByteCount::ZERO || plan.part_count() > 4000 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        let provider_id: String = row
            .try_get::<Option<String>>("provider_upload_id")?
            .ok_or(DurableError::CorruptCheckpoint)?;
        let parts=db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} AND acknowledged_at IS NOT NULL ORDER BY part_index LIMIT 4001").select().await?;
        if parts.len() != plan.part_count() as usize {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let mut digests = Vec::with_capacity(parts.len());
        for (index, row) in parts.into_iter().enumerate() {
            let range = plan.part(PartIndex::new(index as u32))?;
            if row.try_get::<i64>("part_index")? != index as i64
                || row.try_get::<i64>("start_byte")? != range.start().to_db()
                || row.try_get::<i64>("end_byte")? != range.end().to_db()
                || range.len() > MAX_CHUNK as u64
            {
                return Err(DurableError::CorruptCheckpoint.into());
            }
            let digest =
                <[u8; 32]>::try_from(row.try_get::<Vec<u8>>("digest")?).map_err(|_| DurableError::CorruptCheckpoint)?;
            digests.push((range.len() as usize, digest));
        }
        let (sha256, md5) = tokio::task::spawn_blocking(move || -> laravel::Result<_> {
            let _guard = guard;
            let mut file = open_private(&root, &key_name(&key, "data")?, false)?;
            if file.metadata()?.len() != p.total.get() {
                return Err(SpoolError::MissingBytes.into());
            }
            let mut sha = Sha256::new();
            let mut md = md5::Context::new();
            let mut buf = vec![0; MAX_CHUNK];
            for (len, digest) in digests {
                let data = &mut buf[..len];
                file.read_exact(data)?;
                if Sha256::digest(&*data).as_slice() != digest {
                    return Err(DurableError::ClaimConflict.into());
                }
                sha.update(&*data);
                if p.total.get() <= 10 * 1024 * 1024 {
                    md.consume(&*data);
                }
            }
            Ok((
                Sha256Digest::from_bytes(sha.finalize().into()),
                if p.total.get() <= 10 * 1024 * 1024 {
                    format!("{:x}", md.finalize())
                } else {
                    String::new()
                },
            ))
        })
        .await??;
        renew(lease, 300).await?;
        Ok(PublicationSource {
            size: FileSize::new(p.total.get())?,
            parts: plan.part_count(),
            provider_id,
            sha256,
            md5,
        })
    }

    /// Terminal cleanup: unlink only the generated private data name, sync the
    /// directory, then record receipt. Retain the stable lock inode for retries.
    pub async fn cleanup(&self, lease: &UploadLease) -> laravel::Result<()> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let id=lease.id.0; let user=lease.user_id; let fence=lease.fence; let generation=lease.generation.get() as i64; let owner=lease.owner.as_str();
            let row=db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('completed','cancelled') AND spool_state='cleanup_pending' AND (state='completed' OR (publication_key IS NULL AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.acknowledged_at IS NULL))) FOR UPDATE").select_one().await?;
            if row.is_none(){return Err(DurableError::NotOwned.into());}
            let io_guard=guard.clone();
            tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard=io_guard;
                let name=key_name(&key,"data")?;
                match fs::openat(&*root,&name,OFlags::RDONLY|OFlags::NOFOLLOW|OFlags::NONBLOCK|OFlags::CLOEXEC,Mode::empty()) {
                    Ok(fd)=>{let file=File::from(fd); private_file(&file,false)?; drop(file); fs::unlinkat(&*root,&name,AtFlags::empty())?;}
                    Err(rustix::io::Errno::NOENT)=>{},
                    Err(e)=>return Err(e.into()),
                }
                root.sync_all()?;
                Ok(())
            }).await??;
            super::finalization::record_cleaned(lease,true).await
        }).await
    }
}

/// Bounded retained-source download snapshot. This is not a remote provider
/// download: cleaned spools deliberately return unavailable.
pub struct VerifiedSource {
    file: Arc<File>,
    guard: Arc<File>,
    parts: Vec<(u64, usize, [u8; 32])>,
    part_size: u64,
    pub size: u64,
    _permit: crate::support::transfers::qos::ReadPermit,
}

impl Spool {
    pub(crate) async fn deletion_guard(&self, user: i64, object: i64) -> laravel::Result<Arc<File>> {
        let identity = self.root_identity.as_str();
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        let key=db::query!("SELECT t.spool_key::text FROM upload_transfers t JOIN storage_object_deletion_requests r ON r.object_id=t.id AND r.user_id=t.user_id
            WHERE t.id={object} AND t.user_id={user} AND t.state='completed' AND r.state IN ('pending','needs_review')
            AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity} AND global_limit={global} AND user_limit={user_limit})").scalar::<String>().await?.ok_or(SpoolError::MissingBytes)?;
        self.guard(&key).await
    }

    pub async fn verified_source(&self, user: i64, object: i64) -> laravel::Result<VerifiedSource> {
        self.verified_source_for(user, object, crate::support::transfers::qos::ReadClass::Bulk)
            .await
    }

    pub async fn verified_source_for(
        &self,
        user: i64,
        object: i64,
        class: crate::support::transfers::qos::ReadClass,
    ) -> laravel::Result<VerifiedSource> {
        let permit = crate::support::transfers::qos::admit_read(user, class).ok_or(SpoolError::Busy)?;
        let identity = self.root_identity.as_str();
        let row=db::query!("SELECT t.spool_key::text AS key,t.total_bytes,t.ingress_bytes,t.confirmed_bytes,t.generation,t.part_size,t.part_count,t.window_width
            FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
            JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id
            WHERE o.id={object} AND o.user_id={user} AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id) AND t.state='completed' AND (t.spool_state='retained' OR EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=o.id AND c.user_id=o.user_id AND c.state='ready' AND NOT c.removal_requested AND c.confirmed_bytes=o.size_bytes)) AND t.spool_key IS NOT NULL
            AND t.total_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at
            AND t.ingress_bytes=t.total_bytes AND t.confirmed_bytes=t.total_bytes
            AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").select_one().await?.ok_or(SpoolError::MissingBytes)?;
        let key: String = row.try_get("key")?;
        let guard = self.guard(&key).await?;
        // Cleanup may have acquired its lease before we acquired the lock.
        // Recheck state under the stable lock; never reopen a deleted source.
        let suffix=db::query!("SELECT CASE WHEN t.spool_state='retained' THEN 'data' WHEN EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=t.id AND c.user_id=t.user_id AND c.state='ready' AND NOT c.removal_requested AND c.confirmed_bytes=t.total_bytes) THEN 'cache' END FROM upload_transfers t WHERE t.id={object} AND t.user_id={user} AND t.state='completed' AND t.spool_key::text={key} AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=t.id AND r.user_id=t.user_id)").scalar::<Option<String>>().await?.flatten().ok_or(SpoolError::MissingBytes)?;
        let p = progress(&row)?;
        let (plan, _, _) = geometry(&row, p)?;
        if plan.part_count() > 4000 {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let generation = p.generation.get() as i64;
        let part_size = row.try_get::<i64>("part_size")? as u64;
        let parts = verified_parts(object, generation, &plan).await?;
        let root = self.root.clone();
        let io_guard = guard.clone();
        let size = p.total.get();
        let cached = suffix == "cache";
        let file = tokio::task::spawn_blocking(move || -> laravel::Result<File> {
            let _guard = io_guard;
            let file = open_private(&root, &key_name(&key, &suffix)?, false)?;
            if file.metadata()?.len() != size {
                return Err(SpoolError::MissingBytes.into());
            }
            Ok(file)
        })
        .await??;
        if cached {
            db::query!("UPDATE download_cache SET last_access_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND state='ready'").update().await?;
        }
        Ok(VerifiedSource {
            file: Arc::new(file),
            guard,
            parts,
            part_size,
            size,
            _permit: permit,
        })
    }
}
impl VerifiedSource {
    /// Read one whole acknowledged part, verify its digest, then return only
    /// the requested interval. Never emit bytes from an unverified part.
    pub async fn read_next(&self, start: u64, end: u64) -> laravel::Result<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        if start >= end || end > self.size {
            return Err(SpoolError::Chunk.into());
        }
        let index = usize::try_from(start / self.part_size).map_err(|_| SpoolError::Chunk)?;
        let (offset, len, digest) = *self.parts.get(index).ok_or(DurableError::CorruptCheckpoint)?;
        let file = self.file.clone();
        let guard = self.guard.clone();
        tokio::task::spawn_blocking(move || -> laravel::Result<Vec<u8>> {
            let _guard = guard;
            let mut data = vec![0; len];
            file.read_exact_at(&mut data, offset)?;
            if Sha256::digest(&data).as_slice() != digest {
                return Err(DurableError::ClaimConflict.into());
            }
            let first = (start - offset) as usize;
            let last = (end - offset).min(len as u64) as usize;
            Ok(data[first..last].to_vec())
        })
        .await?
    }
}

async fn verified_parts(object: i64, generation: i64, plan: &PartPlan) -> laravel::Result<Vec<(u64, usize, [u8; 32])>> {
    let rows=db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_transfer_parts WHERE transfer_id={object} AND generation={generation} AND acknowledged_at IS NOT NULL ORDER BY part_index LIMIT 4001").select().await?;
    if rows.len() != plan.part_count() as usize {
        return Err(DurableError::CorruptCheckpoint.into());
    }
    let mut parts = Vec::with_capacity(rows.len());
    for (index, r) in rows.into_iter().enumerate() {
        let range = plan.part(PartIndex::new(index as u32))?;
        if r.try_get::<i64>("part_index")? != index as i64
            || r.try_get::<i64>("start_byte")? != range.start().to_db()
            || r.try_get::<i64>("end_byte")? != range.end().to_db()
            || range.len() > MAX_CHUNK as u64
        {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let digest =
            <[u8; 32]>::try_from(r.try_get::<Vec<u8>>("digest")?).map_err(|_| DurableError::CorruptCheckpoint)?;
        parts.push((range.start().get(), range.len() as usize, digest));
    }
    Ok(parts)
}

mod retirement;
pub use retirement::{OrphanAudit, RetirementReport};
mod download_cache;
pub use download_cache::{CacheAction, CacheProgress, CacheTick};
mod integrity;
pub use integrity::{BudgetAudit, FileAudit, Finding, LocalAudit};
mod recovery;
pub use recovery::RecoveryTarget;

mod quarantine;
mod repair;
mod settlement;
pub use settlement::RepairSettlement;

#[cfg(all(test, feature = "grammers-client"))]
mod supervisor_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn supervisor_lock_is_exclusive_and_released_without_unlink() -> laravel::Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
        let limit = ByteCount::new(1024 * 1024)?;
        let first = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
        let second = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
        let guard = first.lock_supervisor()?;
        assert!(second.lock_supervisor().is_err());
        let inode = guard.metadata()?.ino();
        drop(guard);
        assert_eq!(second.lock_supervisor()?.metadata()?.ino(), inode);
        Ok(())
    }
}

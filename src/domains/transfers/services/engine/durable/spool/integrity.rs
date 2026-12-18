//! Non-mutating inspection of known managed files. Never create lock files,
//! truncate crash tails, update LRU timestamps or release reservations here.
use super::*;

const HASH_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Finding {
    NotExpected,
    NotStarted,
    CleanupPending,
    Missing,
    Short,
    UncommittedTail,
    UnreservedFile,
    ExceedsReservation,
    LengthMatches,
    ContentMatches,
    ContentMismatch,
    HashLimit,
    NoVerifiedDigest,
    UnsafeFile,
    IoUnavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FileAudit {
    pub reserved_bytes: u64,
    pub committed_bytes: u64,
    pub observed_bytes: Option<u64>,
    pub finding: Finding,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LocalAudit {
    Busy,
    MissingLock,
    UnsafeLock,
    EvidenceChanged,
    Inspected { spool: FileAudit, cache: FileAudit },
}

#[derive(Debug)]
pub struct BudgetAudit {
    pub global_reserved_bytes: String,
    pub owner_reserved_bytes: String,
    pub global_within_limit: bool,
    pub owner_within_limit: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct Evidence {
    key: String,
    spool_state: String,
    total: u64,
    ingress: u64,
    cache_total: Option<u64>,
    cache_committed: u64,
    cache_pending: bool,
    cache_state: Option<String>,
    digest: Option<Vec<u8>>,
    fence: i64,
    cache_fence: Option<i64>,
}

async fn evidence(user: i64, id: i64) -> laravel::Result<Option<Evidence>> {
    let row=db::query!("SELECT t.spool_key::text AS key,t.spool_state,t.total_bytes,t.ingress_bytes,t.fence,
        c.total_bytes AS cache_total,c.confirmed_bytes AS cache_committed,c.removal_requested,c.state AS cache_state,c.fence AS cache_fence,
        CASE WHEN t.state='completed' AND t.total_bytes=o.size_bytes AND t.ingress_bytes=o.size_bytes
          AND t.confirmed_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256
          AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at THEN o.sha256 END AS digest
        FROM upload_transfers t LEFT JOIN storage_objects o ON o.id=t.id AND o.user_id=t.user_id
        LEFT JOIN download_cache c ON c.object_id=t.id AND c.user_id=t.user_id
        WHERE t.id={id} AND t.user_id={user} AND t.spool_key IS NOT NULL").select_one().await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(Evidence {
        key: row.try_get("key")?,
        spool_state: row.try_get("spool_state")?,
        total: u64::try_from(row.try_get::<i64>("total_bytes")?)?,
        ingress: u64::try_from(row.try_get::<i64>("ingress_bytes")?)?,
        cache_total: row
            .try_get::<Option<i64>>("cache_total")?
            .map(u64::try_from)
            .transpose()?,
        cache_committed: u64::try_from(row.try_get::<Option<i64>>("cache_committed")?.unwrap_or(0))?,
        cache_pending: row.try_get::<Option<bool>>("removal_requested")?.unwrap_or(false),
        cache_state: row.try_get("cache_state")?,
        digest: row.try_get("digest")?,
        fence: row.try_get("fence")?,
        cache_fence: row.try_get("cache_fence")?,
    }))
}

fn open_read(root: &File, name: &str) -> Result<Option<File>, Finding> {
    match fs::openat(
        root,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let file = File::from(fd);
            private_file(&file, false).map_err(|_| Finding::UnsafeFile)?;
            Ok(Some(file))
        }
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(rustix::io::Errno::LOOP) => Err(Finding::UnsafeFile),
        Err(_) => Err(Finding::IoUnavailable),
    }
}

struct ExpectedFile<'a> {
    reserved: u64,
    committed: u64,
    expected: bool,
    pending: bool,
    digest: Option<&'a [u8]>,
}
fn inspect(root: &File, name: &str, spec: ExpectedFile<'_>, full: bool) -> FileAudit {
    let ExpectedFile {
        reserved,
        committed,
        expected,
        pending,
        digest,
    } = spec;
    let mut report = FileAudit {
        reserved_bytes: reserved,
        committed_bytes: committed,
        observed_bytes: None,
        finding: Finding::IoUnavailable,
    };
    let mut file = match open_read(root, name) {
        Err(finding) => {
            report.finding = finding;
            return report;
        }
        Ok(None) => {
            report.finding = if pending {
                Finding::CleanupPending
            } else if !expected {
                Finding::NotExpected
            } else if committed == 0 {
                Finding::NotStarted
            } else {
                Finding::Missing
            };
            return report;
        }
        Ok(Some(file)) => file,
    };
    let Ok(meta) = file.metadata() else {
        return report;
    };
    let size = meta.len();
    report.observed_bytes = Some(size);
    report.finding = if !expected {
        Finding::UnreservedFile
    } else if size > reserved {
        Finding::ExceedsReservation
    } else if pending {
        Finding::CleanupPending
    } else if size < committed {
        Finding::Short
    } else if size > committed {
        Finding::UncommittedTail
    } else if !full {
        Finding::LengthMatches
    } else if digest.is_none() {
        Finding::NoVerifiedDigest
    } else if size > HASH_LIMIT {
        Finding::HashLimit
    } else {
        let mut hash = Sha256::new();
        let mut remaining = size;
        let mut buffer = vec![0u8; MAX_CHUNK.min(512 * 1024)];
        while remaining > 0 {
            let n = remaining.min(buffer.len() as u64) as usize;
            if file.read_exact(&mut buffer[..n]).is_err() {
                return report;
            }
            hash.update(&buffer[..n]);
            remaining -= n as u64;
        }
        // Detect an external size change even though cooperative writers
        // are excluded by the stable lock.
        if !file.metadata().is_ok_and(|m| {
            m.len() == size
                && m.mtime() == meta.mtime()
                && m.mtime_nsec() == meta.mtime_nsec()
                && m.ctime() == meta.ctime()
                && m.ctime_nsec() == meta.ctime_nsec()
        }) {
            Finding::IoUnavailable
        } else if digest == Some(hash.finalize().as_slice()) {
            Finding::ContentMatches
        } else {
            Finding::ContentMismatch
        }
    };
    report
}

impl Spool {
    /// Ledger totals are NUMERIC aggregates (returned as decimal strings).
    /// A partial upload reserves its declared length, not its physical bytes.
    pub async fn audit_budget(&self, user: i64) -> laravel::Result<BudgetAudit> {
        if user <= 0 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        if !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let identity = self.root_identity.as_str();
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        let row=db::query!("WITH reservations AS (
            SELECT user_id,total_bytes FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state<>'cleaned'
            UNION ALL SELECT user_id,total_bytes FROM download_cache UNION ALL SELECT user_id,reserved_bytes FROM source_repairs WHERE released_at IS NULL AND abandoned_at IS NULL
        ), totals AS (SELECT COALESCE(sum(total_bytes),0) AS global_used,COALESCE(sum(total_bytes) FILTER(WHERE user_id={user}),0) AS owner_used FROM reservations)
        SELECT global_used::text AS global_reserved,owner_used::text AS owner_reserved,
            global_used<=b.global_limit AS global_ok,owner_used<=b.user_limit AS owner_ok
        FROM totals CROSS JOIN upload_spool_budget b WHERE b.singleton AND b.root_identity={identity} AND b.global_limit={global} AND b.user_limit={user_limit}").select_one().await?.ok_or(SpoolError::Quota)?;
        Ok(BudgetAudit {
            global_reserved_bytes: row.try_get("global_reserved")?,
            owner_reserved_bytes: row.try_get("owner_reserved")?,
            global_within_limit: row.try_get("global_ok")?,
            owner_within_limit: row.try_get("owner_ok")?,
        })
    }

    /// The existing stable lock protects both .data and .cache. Missing locks
    /// are inconclusive; creating one would change evidence and race a writer.
    pub async fn audit_local(&self, user: i64, id: i64, full: bool) -> laravel::Result<LocalAudit> {
        if user <= 0 || id <= 0 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        if !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let first = evidence(user, id).await?.ok_or(DurableError::NotOwned)?;
        let name = key_name(&first.key, "lock")?;
        let root = self.root.clone();
        let acquired = tokio::task::spawn_blocking(move || {
            let file = match open_read(&root, &name) {
                Ok(Some(file)) => file,
                Ok(None) => return Err(LocalAudit::MissingLock),
                Err(_) => return Err(LocalAudit::UnsafeLock),
            };
            match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => Ok(file),
                Err(rustix::io::Errno::WOULDBLOCK) => Err(LocalAudit::Busy),
                Err(_) => Err(LocalAudit::UnsafeLock),
            }
        })
        .await?;
        let guard = match acquired {
            Ok(file) => Arc::new(file),
            Err(outcome) => return Ok(outcome),
        };
        let current = evidence(user, id).await?;
        let Some(current) = current.filter(|e| e.key == first.key) else {
            return Ok(LocalAudit::EvidenceChanged);
        };
        let root = self.root.clone();
        let io_guard = guard.clone();
        let data_name = key_name(&current.key, "data")?;
        let cache_name = key_name(&current.key, "cache")?;
        let expected = current.spool_state != "cleaned";
        let pending = current.spool_state == "cleanup_pending";
        let reserved = if expected { current.total } else { 0 };
        let committed = if expected { current.ingress } else { 0 };
        let cache_expected = current.cache_total.is_some();
        let cache_reserved = current.cache_total.unwrap_or(0);
        let cache_committed = current.cache_committed;
        let cache_pending = current.cache_pending;
        let digest = current.digest.clone();
        let spool_complete = expected && committed == current.total;
        let cache_complete = current.cache_state.as_deref() == Some("ready") && cache_committed == current.total;
        let report = tokio::task::spawn_blocking(move || {
            let _guard = io_guard;
            let spool = inspect(
                &root,
                &data_name,
                ExpectedFile {
                    reserved,
                    committed,
                    expected,
                    pending,
                    digest: if spool_complete { digest.as_deref() } else { None },
                },
                full,
            );
            let cache = inspect(
                &root,
                &cache_name,
                ExpectedFile {
                    reserved: cache_reserved,
                    committed: cache_committed,
                    expected: cache_expected,
                    pending: cache_pending,
                    digest: if cache_complete { digest.as_deref() } else { None },
                },
                full,
            );
            LocalAudit::Inspected { spool, cache }
        })
        .await?;
        // DB-only control operations can change cache/retirement intent
        // without the file lock; discard stale observations.
        if evidence(user, id).await?.as_ref() != Some(&current) || !self.retirement_root_matches().await? {
            return Ok(LocalAudit::EvidenceChanged);
        }
        Ok(report)
    }
}

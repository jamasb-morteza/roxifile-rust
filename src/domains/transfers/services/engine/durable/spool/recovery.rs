//! Explicit missing-source recovery. Existing bytes are never overwritten.
//! No receipt, reservation, publication or deletion state is rewritten.
use super::*;
use crate::domains::telegram::{
    provider::{self, ProviderError, UploadBinding},
    publication::{PublicationTransport, ReferenceRefresh, check_document},
    remote_audit,
};
use std::time::Duration;

const LIMIT: u64 = 64 * 1024 * 1024;
const CHUNK: u64 = 512 * 1024;
const RPC: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryTarget {
    Spool,
    Cache,
}
impl RecoveryTarget {
    pub(super) fn suffix(self) -> &'static str {
        match self {
            Self::Spool => "data",
            Self::Cache => "cache",
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
struct Target {
    key: String,
    fence: i64,
    cache_fence: Option<i64>,
}

async fn target(b: UploadBinding, kind: RecoveryTarget) -> laravel::Result<Option<Target>> {
    let id = b.transfer.get();
    let owner = b.user_id;
    let spool = kind == RecoveryTarget::Spool;
    let row=db::query!("SELECT t.spool_key::text AS key,t.fence,c.fence AS cache_fence
        FROM upload_transfers t LEFT JOIN download_cache c ON c.object_id=t.id AND c.user_id=t.user_id
        WHERE t.id={id} AND t.user_id={owner} AND t.state='completed' AND t.spool_key IS NOT NULL AND t.lease_owner IS NULL
        AND (({spool} AND t.spool_state='retained') OR (NOT {spool} AND t.spool_state='cleaned'
          AND c.state='ready' AND NOT c.removal_requested AND c.confirmed_bytes=t.total_bytes AND c.total_bytes=t.total_bytes))").select_one().await?;
    row.map(|r| {
        Ok(Target {
            key: r.try_get("key")?,
            fence: r.try_get("fence")?,
            cache_fence: r.try_get("cache_fence")?,
        })
    })
    .transpose()
}

fn require_absent(root: &File, name: &str) -> laravel::Result<()> {
    match fs::statat(root, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => Ok(()),
        Ok(_) => Err(laravel::abort_with(
            409,
            "Recovery destination exists; preserve it for review.",
        )),
        Err(e) => Err(e.into()),
    }
}

fn private_stage(file: &File) -> laravel::Result<()> {
    let m = file.metadata()?;
    if m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o777 != 0o600 || !m.is_file() || m.nlink() != 0 {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(())
}

impl Spool {
    /// Reconstruct one missing retained spool or missing ready cache from the
    /// exact recorded Telegram document. Stage only against its existing
    /// reservation, validate each acknowledged part and the whole digest,
    /// then install with an atomic no-replace link.
    pub async fn recover_missing_source(
        &self,
        transport: &impl PublicationTransport,
        b: UploadBinding,
        kind: RecoveryTarget,
    ) -> laravel::Result<()> {
        self.recover_source_inner(transport, b, kind, false).await
    }
    pub async fn recover_corrupted_source(
        &self,
        transport: &impl PublicationTransport,
        b: UploadBinding,
        kind: RecoveryTarget,
    ) -> laravel::Result<()> {
        self.recover_source_inner(transport, b, kind, true).await
    }
    async fn recover_source_inner(
        &self,
        transport: &impl PublicationTransport,
        b: UploadBinding,
        kind: RecoveryTarget,
        corrupt: bool,
    ) -> laravel::Result<()> {
        if transport.scope() != b.scope() || provider::read(b.user_id, b.transfer).await? != Some(b) {
            return Err(ProviderError::ScopeMismatch.into());
        }
        let service_owner = provider::service_owner(b).await?;
        crate::domains::telegram::rpc::ensure_ready(service_owner, b.session_id).await?;
        if !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let initial = target(b, kind).await?.ok_or(ProviderError::Unavailable)?;
        let guard = self.guard(&initial.key).await?;
        let current = target(b, kind)
            .await?
            .filter(|t| t == &initial)
            .ok_or(ProviderError::Unavailable)?;
        let expected = remote_audit::evidence(b).await?.ok_or(ProviderError::Unavailable)?;
        let size = expected.size.get();
        if size == 0 || size > LIMIT {
            return Err(laravel::abort_with(422, "Recovery supports at most 64 MiB per object."));
        }
        let id = b.transfer.get();
        let owner = b.user_id;
        let row = db::query!(
            "SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,part_size,part_count,window_width
            FROM upload_transfers WHERE id={id} AND user_id={owner}"
        )
        .select_one()
        .await?
        .ok_or(ProviderError::Unavailable)?;
        let p = progress(&row)?;
        let (plan, _, _) = geometry(&row, p)?;
        let part_size = u64::try_from(row.try_get::<i64>("part_size")?)?;
        if part_size == 0 || !CHUNK.is_multiple_of(part_size) || plan.part_count() > 4000 || p.total.get() != size {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let parts = verified_parts(id, p.generation.get() as i64, &plan).await?;
        let name = key_name(&current.key, kind.suffix())?;
        let repair = if corrupt {
            Some(
                self.prepare_repair(b, kind.suffix(), name.clone(), &current.key, &expected, guard.clone())
                    .await?,
            )
        } else {
            require_absent(&self.root, &name)?;
            if super::repair::receipt(b, kind.suffix())
                .await?
                .is_some_and(|r| !r.released && !r.abandoned)
            {
                return Err(laravel::abort_with(
                    409,
                    "Repair journal exists; use corrupted-source recovery.",
                ));
            }
            ensure_capacity(self.root.clone(), self.min_free, size).await?;
            None
        };
        let resume = if let Some(r) = &repair {
            super::repair::staged(&self.root, r)?
        } else {
            false
        };
        let file = if resume {
            None
        } else {
            if repair.is_some() {
                ensure_capacity(self.root.clone(), self.min_free, 0).await?;
            }
            let mut remote = crate::domains::telegram::rpc::call(b, async {
                tokio::time::timeout(RPC, transport.inspect(expected.locator.message_id)).await?
            })
            .await?;
            check_document(
                &remote,
                b,
                expected.locator.message_id,
                expected.size,
                expected.random_id,
                Some(expected.locator),
            )?;
            let mut refresh = ReferenceRefresh::new(b, &remote, expected.random_id);
            // Linux anonymous inode: no named partial file can survive a crash.
            // Fail closed on filesystems without O_TMPFILE support.
            let fd = fs::openat(
                &*self.root,
                ".",
                OFlags::RDWR | OFlags::TMPFILE | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )?;
            let file = Arc::new(File::from(fd));
            private_stage(&file)?;
            tokio::time::timeout(Duration::from_secs(120), async {
                let mut offset = 0;
                let mut hash = Sha256::new();
                while offset < size {
                    let reply = crate::domains::telegram::rpc::call(b, async {
                        tokio::time::timeout(RPC, transport.read_chunk(&remote.location, offset as i64)).await?
                    })
                    .await;
                    let bytes = refresh
                        .retry_expired(transport, &mut remote, offset as i64, reply, || async {
                            if target(b, kind).await?.as_ref() != Some(&current)
                                || remote_audit::evidence(b).await?.as_ref() != Some(&expected)
                            {
                                return Err(ProviderError::Unavailable.into());
                            }
                            Ok(())
                        })
                        .await?;
                    if bytes.len() as u64 != (size - offset).min(CHUNK) {
                        return Err(DurableError::ClaimConflict.into());
                    }
                    for (n, chunk) in bytes.chunks(part_size as usize).enumerate() {
                        let (_, len, digest) = parts
                            .get((offset / part_size) as usize + n)
                            .ok_or(DurableError::CorruptCheckpoint)?;
                        if chunk.len() != *len || Sha256::digest(chunk).as_slice() != digest {
                            return Err(DurableError::ClaimConflict.into());
                        }
                    }
                    provider::check_scope(owner, b.transfer, transport.scope()).await?;
                    hash.update(&bytes);
                    let f = file.clone();
                    let g = guard.clone();
                    let start = offset;
                    offset += bytes.len() as u64;
                    tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                        use std::os::unix::fs::FileExt;
                        let _guard = g;
                        f.write_all_at(&bytes, start)?;
                        Ok(())
                    })
                    .await??;
                }
                if Sha256Digest::from_bytes(hash.finalize().into()) != expected.digest {
                    return Err(DurableError::ClaimConflict.into());
                }
                let f = file.clone();
                let g = guard.clone();
                let parts = parts.clone();
                let digest = expected.digest;
                tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                    use std::os::unix::fs::FileExt;
                    let _guard = g;
                    f.sync_all()?;
                    if f.metadata()?.len() != size {
                        return Err(SpoolError::MissingBytes.into());
                    }
                    let mut sha = Sha256::new();
                    let mut buf = vec![0; MAX_CHUNK];
                    for (start, len, part) in parts {
                        f.read_exact_at(&mut buf[..len], start)?;
                        if Sha256::digest(&buf[..len]).as_slice() != part {
                            return Err(DurableError::ClaimConflict.into());
                        }
                        sha.update(&buf[..len]);
                    }
                    if Sha256Digest::from_bytes(sha.finalize().into()) != digest {
                        return Err(DurableError::ClaimConflict.into());
                    }
                    Ok(())
                })
                .await??;
                let last = crate::domains::telegram::rpc::call(b, async {
                    tokio::time::timeout(RPC, transport.inspect(expected.locator.message_id)).await?
                })
                .await?;
                check_document(
                    &last,
                    b,
                    expected.locator.message_id,
                    expected.size,
                    expected.random_id,
                    Some(expected.locator),
                )?;
                Ok::<_, laravel::Error>(())
            })
            .await??;
            Some(file)
        };
        async {
            // Do not hold database locks during network I/O. Lock the owner,
            // object, transfer and existing cache row for the final install.
            db::transaction(async |_| {
                crate::domains::catalog::lock_owner(owner).await?;
                db::query!("SELECT id FROM storage_objects WHERE id={id} AND user_id={owner} FOR UPDATE")
                    .select_one()
                    .await?
                    .ok_or(ProviderError::Unavailable)?;
                db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={owner} FOR UPDATE")
                    .select_one()
                    .await?
                    .ok_or(ProviderError::Unavailable)?;
                db::query!("SELECT object_id FROM download_cache WHERE object_id={id} AND user_id={owner} FOR UPDATE")
                    .select_one()
                    .await?;
                let session = b.session_id;
                let service_owner = provider::service_owner(b).await?;
                db::query!("SELECT id FROM telegram_sessions WHERE id={session} AND user_id={service_owner} FOR SHARE")
                    .select_one()
                    .await?
                    .ok_or(ProviderError::Unavailable)?;

                if !self.retirement_root_matches().await?
                    || target(b, kind).await?.as_ref() != Some(&current)
                    || remote_audit::evidence(b).await?.as_ref() != Some(&expected)
                {
                    return Err(ProviderError::Unavailable.into());
                }
                if let Some(repair) = &repair {
                    if super::repair::receipt(b, kind.suffix()).await?.as_ref() != Some(&repair.receipt) {
                        return Err(SpoolError::Busy.into());
                    }
                    // Keep the transaction alive during the short synchronous
                    // namespace operation; no cancellation gap at exchange.
                    super::repair::install(&self.root, repair, &expected, file.as_deref())?;
                    super::repair::complete(b, kind.suffix(), repair.receipt.generation).await?;
                } else {
                    let f = file.as_ref().ok_or(SpoolError::MissingBytes)?;
                    use std::os::fd::AsRawFd;
                    private_stage(f)?;
                    if f.metadata()?.len() != size {
                        return Err(SpoolError::UnsafePath.into());
                    }
                    fs::linkat(
                        fs::CWD,
                        format!("/proc/self/fd/{}", f.as_raw_fd()),
                        &*self.root,
                        &name,
                        AtFlags::SYMLINK_FOLLOW,
                    )?;
                    self.root.sync_all()?;
                }
                Ok::<_, laravel::Error>(())
            })
            .await
        }
        .await
    }
}

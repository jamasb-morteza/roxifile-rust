//! Journaled no-loss repair of a damaged local source. The quarantine name
//! holds the verified stage before exchange and the original afterward.
use super::*;
use crate::support::telegram::{provider::UploadBinding, remote_audit::Evidence};
use std::os::fd::AsRawFd;

const LIMIT: u64 = 64 * 1024 * 1024;
#[derive(Clone, PartialEq, Eq)]
pub(super) struct RepairReceipt {
    pub generation: i32,
    pub state: String,
    pub damaged_bytes: i64,
    pub reserved_bytes: i64,
    digest: Vec<u8>,
    pub release_requested: bool,
    pub released: bool,
    pub abandoned: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Fingerprint {
    pub size: u64,
    pub digest: Vec<u8>,
}
pub(super) fn fingerprint(root: &File, name: &str) -> laravel::Result<Option<Fingerprint>> {
    match fs::statat(root, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    let file = open_private(root, name, false)?;
    let before = file.metadata()?;
    if before.len() > LIMIT {
        return Err(laravel::abort_with(422, "Damaged source exceeds 64 MiB."));
    }
    let mut sha = Sha256::new();
    let mut reader = std::io::BufReader::new(&file);
    let mut buf = vec![0; 512 * 1024];
    let mut remaining = before.len();
    while remaining > 0 {
        let n = remaining.min(buf.len() as u64) as usize;
        reader.read_exact(&mut buf[..n])?;
        sha.update(&buf[..n]);
        remaining -= n as u64;
    }
    let after = file.metadata()?;
    if (
        before.len(),
        before.mtime(),
        before.mtime_nsec(),
        before.ctime(),
        before.ctime_nsec(),
    ) != (
        after.len(),
        after.mtime(),
        after.mtime_nsec(),
        after.ctime(),
        after.ctime_nsec(),
    ) {
        return Err(SpoolError::Busy.into());
    }
    Ok(Some(Fingerprint {
        size: before.len(),
        digest: sha.finalize().to_vec(),
    }))
}
impl RepairReceipt {
    pub(super) fn damaged(&self) -> Fingerprint {
        Fingerprint {
            size: self.damaged_bytes as u64,
            digest: self.digest.clone(),
        }
    }
}
fn healthy(e: &Evidence) -> Fingerprint {
    Fingerprint {
        size: e.size.get(),
        digest: e.digest.as_bytes().to_vec(),
    }
}
pub(super) async fn receipt(b: UploadBinding, suffix: &str) -> laravel::Result<Option<RepairReceipt>> {
    receipt_for(b.user_id, b.transfer.get(), suffix, None).await
}
pub(super) async fn receipt_for(
    owner: i64,
    id: i64,
    suffix: &str,
    generation: Option<i32>,
) -> laravel::Result<Option<RepairReceipt>> {
    let r=db::query!("SELECT generation,state,damaged_bytes,reserved_bytes,damaged_digest,release_requested_at IS NOT NULL AS release_requested,released_at IS NOT NULL AS released,abandoned_at IS NOT NULL AS abandoned FROM source_repairs WHERE object_id={id} AND user_id={owner} AND target={suffix} AND (CAST({generation} AS integer) IS NULL OR generation={generation}) ORDER BY generation DESC LIMIT 1").select_one().await?;
    r.map(|r| {
        Ok(RepairReceipt {
            generation: r.try_get("generation")?,
            state: r.try_get("state")?,
            damaged_bytes: r.try_get("damaged_bytes")?,
            reserved_bytes: r.try_get("reserved_bytes")?,
            digest: r.try_get("damaged_digest")?,
            release_requested: r.try_get("release_requested")?,
            released: r.try_get("released")?,
            abandoned: r.try_get("abandoned")?,
        })
    })
    .transpose()
}
pub(super) fn quarantine_suffix(target: &str, generation: i32) -> laravel::Result<String> {
    if !matches!(target, "data" | "cache") || !(1..=1000).contains(&generation) {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(if generation == 1 {
        format!("quarantine-{target}")
    } else {
        format!("quarantine-{target}-g{generation}")
    })
}
pub(super) fn parse_quarantine_suffix(suffix: &str) -> Option<(&str, i32)> {
    let rest = suffix.strip_prefix("quarantine-")?;
    let (target, generation) = if let Some((target, n)) = rest.split_once("-g") {
        (target, n.parse::<i32>().ok()?)
    } else {
        (rest, 1)
    };
    (quarantine_suffix(target, generation).ok()?.as_str() == suffix).then_some((target, generation))
}
pub(super) fn quarantine_name(key: &str, target: &str, generation: i32) -> laravel::Result<String> {
    key_name(key, &quarantine_suffix(target, generation)?)
}
pub(super) struct RepairFiles {
    pub name: String,
    pub quarantine: String,
    pub receipt: RepairReceipt,
}
impl Spool {
    pub(super) async fn prepare_repair(
        &self,
        b: UploadBinding,
        suffix: &str,
        name: String,
        key: &str,
        e: &Evidence,
        guard: Arc<File>,
    ) -> laravel::Result<RepairFiles> {
        let id = b.transfer.get();
        let owner = b.user_id;
        let latest = receipt(b, suffix).await?;
        let existing = latest.clone().filter(|r| !r.released && !r.abandoned);
        let generation = match &latest {
            Some(r) if existing.is_some() => r.generation,
            Some(r) => r.generation + 1,
            None => 1,
        };
        let quarantine = quarantine_name(key, suffix, generation)?;
        if let Some(previous) = latest.as_ref().filter(|r| r.released || r.abandoned)
            && fingerprint(&self.root, &quarantine_name(key, suffix, previous.generation)?)?.is_some()
        {
            return Err(laravel::abort_with(
                409,
                "Unexpected prior quarantine; manual review required.",
            ));
        }
        let root = self.root.clone();
        let n = name.clone();
        let q = quarantine.clone();
        let (original, stage) = tokio::task::spawn_blocking(move || -> laravel::Result<_> {
            let _guard = guard;
            Ok((fingerprint(&root, &n)?, fingerprint(&root, &q)?))
        })
        .await??;
        if let Some(record) = existing {
            if record.release_requested {
                return Err(laravel::abort_with(
                    409,
                    "Quarantine release journal exists; manual review required.",
                ));
            }
            let old = record.damaged();
            let good = healthy(e);
            let valid = match record.state.as_str() {
                "pending" => {
                    matches!((&original,&stage),(Some(a),None) if a==&old)
                        || matches!((&original,&stage),(Some(a),Some(z)) if (a==&old&&z==&good)||(a==&good&&z==&old))
                }
                "completed" => original.as_ref() == Some(&good) && stage.as_ref() == Some(&old),
                _ => false,
            };
            if !valid {
                return Err(laravel::abort_with(
                    409,
                    "Repair evidence changed; manual review required.",
                ));
            }
            return Ok(RepairFiles {
                name,
                quarantine,
                receipt: record,
            });
        }
        let old = original.ok_or(SpoolError::MissingBytes)?;
        if stage.is_some() || old == healthy(e) {
            return Err(laravel::abort_with(
                409,
                "Source is healthy or quarantine already exists.",
            ));
        }
        let damaged = i64::try_from(old.size)?;
        let reserve = i64::try_from(old.size.max(e.size.get()))?;
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        db::transaction(async |_|{
            db::query!("SELECT singleton FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            if !self.retirement_root_matches().await?{return Err(SpoolError::Quota.into());}
            if receipt(b,suffix).await?!=latest{return Err(SpoolError::Busy.into());}
            let fits=db::query!("WITH reservations AS (
                SELECT user_id,total_bytes FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state<>'cleaned'
                UNION ALL SELECT user_id,total_bytes FROM download_cache UNION ALL SELECT user_id,reserved_bytes FROM source_repairs WHERE released_at IS NULL AND abandoned_at IS NULL)
                SELECT COALESCE(sum(total_bytes),0)+{reserve}<={global} AND COALESCE(sum(total_bytes) FILTER(WHERE user_id={owner}),0)+{reserve}<={user_limit} FROM reservations").scalar::<bool>().await?;
            if fits!=Some(true){return Err(SpoolError::Quota.into());}
            ensure_capacity(self.root.clone(),self.min_free,e.size.get()).await?;
            db::query!("INSERT INTO source_repairs(object_id,user_id,target,generation,damaged_bytes,damaged_digest,reserved_bytes)
                VALUES({id},{owner},{suffix},{generation},{damaged},{old.digest},{reserve})").insert().await?;
            Ok::<_,laravel::Error>(())
        }).await?;
        Ok(RepairFiles {
            name,
            quarantine,
            receipt: receipt_for(owner, id, suffix, Some(generation))
                .await?
                .ok_or(SpoolError::MissingBytes)?,
        })
    }
}
/// Called under the stable lock and final SQL locks. The healthy stage is
/// linked before atomic exchange. Either crash layout can be recognized by
/// the journal's two distinct fingerprints. Never overwrite the quarantine.
pub(super) fn install(root: &File, files: &RepairFiles, e: &Evidence, stage: Option<&File>) -> laravel::Result<()> {
    let good = healthy(e);
    install_verified(root, files, &good, stage)
}

pub(super) fn install_verified(
    root: &File,
    files: &RepairFiles,
    good: &Fingerprint,
    stage: Option<&File>,
) -> laravel::Result<()> {
    let old = files.receipt.damaged();
    let live = fingerprint(root, &files.name)?;
    let mut q = fingerprint(root, &files.quarantine)?;
    if live.as_ref() == Some(good) && q.as_ref() == Some(&old) {
        root.sync_all()?;
        return Ok(());
    }
    if live.as_ref() != Some(&old) {
        return Err(SpoolError::Busy.into());
    }
    if q.is_none() {
        let stage = stage.ok_or(SpoolError::MissingBytes)?;
        fs::linkat(
            fs::CWD,
            format!("/proc/self/fd/{}", stage.as_raw_fd()),
            root,
            &files.quarantine,
            AtFlags::SYMLINK_FOLLOW,
        )?;
        root.sync_all()?;
        q = fingerprint(root, &files.quarantine)?;
    }
    if q.as_ref() != Some(good) {
        return Err(laravel::abort_with(
            409,
            "Quarantine stage does not match verified content.",
        ));
    }
    fs::renameat_with(root, &files.name, root, &files.quarantine, fs::RenameFlags::EXCHANGE)?;
    root.sync_all()?;
    Ok(())
}
pub(super) fn staged(root: &File, files: &RepairFiles) -> laravel::Result<bool> {
    Ok(fingerprint(root, &files.quarantine)?.is_some())
}
pub(super) async fn complete(b: UploadBinding, suffix: &str, generation: i32) -> laravel::Result<()> {
    let id = b.transfer.get();
    let owner = b.user_id;
    db::query!("UPDATE source_repairs SET state='completed',completed_at=clock_timestamp() WHERE object_id={id} AND user_id={owner} AND target={suffix} AND generation={generation} AND state='pending' AND abandoned_at IS NULL").update().await?;
    Ok(())
}

//! Explicit, journaled quarantine release. The receipt is retained forever;
//! only the reservation is released after unlink/absence and directory fsync.
use super::recovery::RecoveryTarget;
use super::repair::{Fingerprint, fingerprint};
use super::*;

#[derive(Clone, PartialEq, Eq)]
struct ReleaseEvidence {
    key: String,
    damaged: Fingerprint,
    healthy: Fingerprint,
    completed: bool,
    requested: bool,
    released: bool,
    eligible: bool,
    provider_deleted: bool,
}

async fn evidence(owner: i64, id: i64, suffix: &str, generation: i32) -> laravel::Result<ReleaseEvidence> {
    let row=db::query!("SELECT t.spool_key::text AS key,r.damaged_bytes,r.damaged_digest,o.size_bytes,o.sha256,
        r.state='completed' AS completed,r.release_requested_at IS NOT NULL AS requested,
        r.released_at IS NOT NULL AS released,
        COALESCE(r.completed_at<=clock_timestamp()-interval '24 hours',false) AS eligible,
        EXISTS(SELECT 1 FROM storage_object_deletion_requests d WHERE d.object_id=o.id AND d.user_id=o.user_id
            AND d.state IN ('verified','reclaimed')
            AND NOT EXISTS(SELECT 1 FROM files f WHERE f.object_id=o.id AND f.user_id=o.user_id)
            AND NOT EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=o.id AND v.user_id=o.user_id)) AS provider_deleted
        FROM source_repairs r JOIN storage_objects o ON o.id=r.object_id AND o.user_id=r.user_id
        JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
        WHERE r.object_id={id} AND r.user_id={owner} AND r.target={suffix} AND r.generation={generation} AND t.spool_key IS NOT NULL
        AND t.state='completed' AND t.total_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes
        AND t.source_digest=o.sha256 AND t.verified_digest=o.sha256 AND t.destination_verified_at=o.verified_at")
        .select_one().await?.ok_or(DurableError::NotOwned)?;
    Ok(ReleaseEvidence {
        key: row.try_get("key")?,
        damaged: Fingerprint {
            size: u64::try_from(row.try_get::<i64>("damaged_bytes")?)?,
            digest: row.try_get("damaged_digest")?,
        },
        healthy: Fingerprint {
            size: u64::try_from(row.try_get::<i64>("size_bytes")?)?,
            digest: row.try_get("sha256")?,
        },
        completed: row.try_get("completed")?,
        requested: row.try_get("requested")?,
        released: row.try_get("released")?,
        eligible: row.try_get("eligible")?,
        provider_deleted: row.try_get("provider_deleted")?,
    })
}

/// The caller must own the stable lock and have durable release intent.
/// No arbitrary filename, recursive removal or overwrite.
fn remove_verified_quarantine(root: &File, name: &str, damaged: &Fingerprint) -> laravel::Result<()> {
    if let Some(actual) = fingerprint(root, name)? {
        if &actual != damaged {
            return Err(laravel::abort_with(409, "Quarantine fingerprint changed; preserve it."));
        }
        fs::unlinkat(root, name, AtFlags::empty())?;
    }
    root.sync_all()?;
    Ok(())
}

impl Spool {
    /// Explicit operator action. 24h minimum retention. A healthy local
    /// source (or verified provider deletion with no remaining references)
    /// is required before destroying the damaged copy.
    pub async fn release_quarantine(
        &self,
        owner: i64,
        id: i64,
        kind: RecoveryTarget,
        generation: i32,
    ) -> laravel::Result<()> {
        if owner <= 0 || id <= 0 || !(1..=1000).contains(&generation) || !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let suffix = kind.suffix();
        let initial = evidence(owner, id, suffix, generation).await?;
        let _guard = self.guard(&initial.key).await?;
        let current = evidence(owner, id, suffix, generation).await?;
        if initial.key != current.key || !current.completed || !current.eligible {
            return Err(laravel::abort_with(
                409,
                "Repair incomplete or minimum retention not reached.",
            ));
        }
        let name = super::repair::quarantine_name(&current.key, suffix, generation)?;
        if current.released {
            if fingerprint(&self.root, &name)?.is_some() {
                return Err(laravel::abort_with(409, "Unexpected file at released quarantine path."));
            }
            return Ok(());
        }
        // If a committed intent exists and unlink already happened, only
        // directory sync and durable quota settlement remain.
        let q = fingerprint(&self.root, &name)?;
        if q.is_none() && !current.requested {
            return Err(laravel::abort_with(409, "Quarantine missing without release intent."));
        }
        if let Some(q) = q {
            if q != current.damaged {
                return Err(laravel::abort_with(409, "Quarantine fingerprint changed."));
            }
            if !current.provider_deleted {
                let live = key_name(&current.key, suffix)?;
                if fingerprint(&self.root, &live)?.as_ref() != Some(&current.healthy) {
                    return Err(laravel::abort_with(409, "Verified healthy local source required."));
                }
            }
        }
        // Persist intent before removing any bytes; no quota is freed here.
        if !current.requested {
            db::transaction(async |_| {
                db::query!("SELECT id FROM storage_objects WHERE id={id} AND user_id={owner} FOR UPDATE")
                    .select_one()
                    .await?
                    .ok_or(DurableError::NotOwned)?;
                if evidence(owner, id, suffix,generation).await? != current {
                    return Err(SpoolError::Busy.into());
                }
                let changed = db::query!(
                    "UPDATE source_repairs SET release_requested_at=clock_timestamp()
                    WHERE object_id={id} AND user_id={owner} AND target={suffix} AND generation={generation} AND state='completed'
                    AND release_requested_at IS NULL AND released_at IS NULL"
                )
                .update()
                .await?;
                if changed != 1 {
                    return Err(SpoolError::Busy.into());
                }
                Ok::<_, laravel::Error>(())
            })
            .await?;
        }
        // Under the stable lock, serialize the final evidence check and
        // namespace operation with object changes. No cancellable background
        // unlink can outlive the lock.
        db::transaction(async |_|{
            db::query!("SELECT singleton FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            db::query!("SELECT id FROM storage_objects WHERE id={id} AND user_id={owner} FOR UPDATE").select_one().await?.ok_or(DurableError::NotOwned)?;
            if !self.retirement_root_matches().await?{return Err(SpoolError::Quota.into());}
            let final_evidence=evidence(owner,id,suffix,generation).await?;
            if !final_evidence.requested||final_evidence.released||!final_evidence.completed||final_evidence.key!=current.key
                ||final_evidence.damaged!=current.damaged||final_evidence.healthy!=current.healthy{return Err(SpoolError::Busy.into());}
            if fingerprint(&self.root,&name)?.is_some() && !final_evidence.provider_deleted
                && fingerprint(&self.root,&key_name(&current.key,suffix)?)?.as_ref()!=Some(&current.healthy){
                return Err(laravel::abort_with(409,"Healthy source unavailable; preserve quarantine."));
            }
            remove_verified_quarantine(&self.root,&name,&current.damaged)?;
            let changed=db::query!("UPDATE source_repairs SET released_at=clock_timestamp()
                WHERE object_id={id} AND user_id={owner} AND target={suffix} AND generation={generation} AND release_requested_at IS NOT NULL AND released_at IS NULL").update().await?;
            if changed!=1{return Err(SpoolError::Busy.into());}
            Ok::<_,laravel::Error>(())
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::{fs::PermissionsExt, process::ExitStatusExt},
        time::{Duration, Instant},
    };
    const DAMAGED: &[u8] = b"isolated synthetic quarantine fixture";
    fn damaged() -> Fingerprint {
        Fingerprint {
            size: DAMAGED.len() as u64,
            digest: Sha256::digest(DAMAGED).to_vec(),
        }
    }

    #[test]
    #[ignore = "subprocess fixture; only invoked by quarantine_unlink_sigkill"]
    fn quarantine_unlink_child() {
        let root = std::path::PathBuf::from(
            std::env::var_os("ROXI_TEST_QUARANTINE_ROOT").expect("private temporary test root"),
        );
        let directory = File::open(&root).unwrap();
        private_file(&directory, true).unwrap();
        // This is a fixed synthetic path and fingerprint, not a user file.
        let guard = open_private(&directory, "fixture.lock", false).unwrap();
        fs::flock(&guard, FlockOperation::LockExclusive).unwrap();
        assert!(fingerprint(&directory, "fixture.quarantine").unwrap().as_ref() == Some(&damaged()));
        remove_verified_quarantine(&directory, "fixture.quarantine", &damaged()).unwrap();
        std::fs::write(root.join("unlink-ready"), b"synced").unwrap();
        std::thread::sleep(Duration::from_secs(30));
        panic!("test child was not killed");
    }

    #[test]
    fn quarantine_unlink_sigkill() {
        let root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let directory = File::open(root.path()).unwrap();
        let file = open_private(&directory, "fixture.quarantine", true).unwrap();
        use std::os::unix::fs::FileExt;
        file.write_all_at(DAMAGED, 0).unwrap();
        file.sync_all().unwrap();
        drop(file);
        drop(open_private(&directory, "fixture.lock", true).unwrap());
        directory.sync_all().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "domains::transfers::services::engine::durable::spool::quarantine::tests::quarantine_unlink_child",
                "--ignored",
                "--nocapture",
            ])
            .env("ROXI_TEST_QUARANTINE_ROOT", root.path())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        let marker = root.path().join("unlink-ready");
        while !marker.exists() && started.elapsed() < Duration::from_secs(5) {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("fixture exited before checkpoint: {status}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let ready = marker.exists();
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        assert!(ready, "child must execute production unlink and fsync");
        assert!(!root.path().join("fixture.quarantine").exists());
        let guard = open_private(&directory, "fixture.lock", false).unwrap();
        fs::flock(&guard, FlockOperation::NonBlockingLockExclusive).unwrap();
        remove_verified_quarantine(&directory, "fixture.quarantine", &damaged()).unwrap();
    }
}

//! Offline reconciliation of a repair journal, never deleting source bytes.
use super::recovery::RecoveryTarget;
use super::repair::{Fingerprint, RepairFiles, fingerprint, install_verified, receipt_for};
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub enum RepairSettlement {
    Completed,
    Abandoned,
    NeedsRemoteRetry,
    AlreadyTerminal,
}

impl Spool {
    /// Explicit local-only settlement. A valid stage can finish a repair
    /// without credentials. Abandonment requires no stage and a damaged
    /// source still fully covered by its original reservation.
    pub async fn settle_repair(
        &self,
        owner: i64,
        id: i64,
        kind: RecoveryTarget,
        generation: i32,
        abandon: bool,
    ) -> laravel::Result<RepairSettlement> {
        if owner <= 0 || id <= 0 || !(1..=1000).contains(&generation) || !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let suffix = kind.suffix();
        let key = db::query!(
            "SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={owner} AND spool_key IS NOT NULL"
        )
        .scalar::<String>()
        .await?
        .ok_or(DurableError::NotOwned)?;
        let _guard = self.guard(&key).await?;
        db::transaction(async |_|{
            // Same lock order as quarantine release.
            db::query!("SELECT singleton FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            db::query!("SELECT id FROM storage_objects WHERE id={id} AND user_id={owner} FOR UPDATE").select_one().await?.ok_or(DurableError::NotOwned)?;
            db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={owner} FOR UPDATE").select_one().await?.ok_or(DurableError::NotOwned)?;
            db::query!("SELECT object_id FROM download_cache WHERE object_id={id} AND user_id={owner} FOR UPDATE").select_one().await?;
            if !self.retirement_root_matches().await?{return Err(SpoolError::Quota.into());}
            let record=receipt_for(owner,id,suffix,Some(generation)).await?.ok_or(DurableError::NotOwned)?;
            if record.abandoned||record.state=="completed"{return Ok(RepairSettlement::AlreadyTerminal);}
            if record.state!="pending"||record.release_requested||record.released{return Err(SpoolError::Busy.into());}
            let is_spool=kind==RecoveryTarget::Spool;
            let row=db::query!("SELECT o.size_bytes,o.sha256
                FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
                LEFT JOIN download_cache c ON c.object_id=o.id AND c.user_id=o.user_id
                WHERE o.id={id} AND o.user_id={owner} AND t.spool_key::text={key}
                AND t.state='completed' AND t.lease_owner IS NULL AND t.total_bytes=o.size_bytes
                AND t.ingress_bytes=o.size_bytes AND t.confirmed_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes
                AND t.source_digest=o.sha256 AND t.verified_digest=o.sha256 AND t.destination_verified_at=o.verified_at
                AND (({is_spool} AND t.spool_state='retained') OR (NOT {is_spool} AND t.spool_state='cleaned'
                    AND c.state='ready' AND NOT c.removal_requested AND c.total_bytes=o.size_bytes AND c.confirmed_bytes=o.size_bytes))
                AND EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=o.id AND v.user_id=o.user_id)
                AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests d WHERE d.object_id=o.id AND d.user_id=o.user_id)")
                .select_one().await?.ok_or(DurableError::NotOwned)?;
            let good=Fingerprint{size:u64::try_from(row.try_get::<i64>("size_bytes")?)?,digest:row.try_get("sha256")?};
            let old=record.damaged();
            if good==old||good.size>64*1024*1024{return Err(DurableError::CorruptCheckpoint.into());}
            let name=key_name(&key,suffix)?;
            let quarantine=super::repair::quarantine_name(&key,suffix,generation)?;
            let live=fingerprint(&self.root,&name)?;
            let staged=fingerprint(&self.root,&quarantine)?;
            if live.as_ref()==Some(&old)&&staged.is_none(){
                if !abandon{return Ok(RepairSettlement::NeedsRemoteRetry);}
                if old.size>good.size{return Err(laravel::abort_with(409,"Original reservation does not cover damaged bytes."));}
                self.root.sync_all()?;
                let changed=db::query!("UPDATE source_repairs SET abandoned_at=clock_timestamp()
                    WHERE object_id={id} AND user_id={owner} AND target={suffix} AND generation={generation}
                    AND state='pending' AND abandoned_at IS NULL").update().await?;
                if changed!=1{return Err(SpoolError::Busy.into());}
                return Ok(RepairSettlement::Abandoned);
            }
            if abandon{return Err(laravel::abort_with(409,"A staged or changed source must be preserved; cannot abandon."));}
            // Accept only the two exact durable crash layouts. No new file
            // allocation, provider mutation or local unlink.
            if !matches!((&live,&staged),(Some(a),Some(b)) if (a==&old&&b==&good)||(a==&good&&b==&old)){
                return Err(laravel::abort_with(409,"Ambiguous repair layout; manual review required."));
            }
            install_verified(&self.root,&RepairFiles{name,quarantine,receipt:record},&good,None)?;
            let changed=db::query!("UPDATE source_repairs SET state='completed',completed_at=clock_timestamp()
                WHERE object_id={id} AND user_id={owner} AND target={suffix} AND generation={generation} AND state='pending' AND abandoned_at IS NULL").update().await?;
            if changed!=1{return Err(SpoolError::Busy.into());}
            Ok(RepairSettlement::Completed)
        }).await
    }
}

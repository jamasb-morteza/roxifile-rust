//! Classify expired forwarding leases using committed evidence only.
//! Never infer remote absence from a clock or take over a Telegram session.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Unchanged,
    Resumable,
    PartReview,
    PublicationReview,
}

/// The caller must be an internal owner-scoped supervisor. This operation
/// only fences the previous lease and classifies its checkpoint; no remote
/// request, spool deletion or session ownership change is performed.
pub async fn recover_expired(user_id: i64, id: UploadId) -> laravel::Result<RecoveryOutcome> {
    let key = id.get();
    db::transaction(async |_| {
        // Acquire the transfer row lock before inspecting the ACK ledger.
        // Every claim/ACK also locks this row, so a stale worker cannot create
        // another committed claim between classification and fencing.
        let row=db::query!("SELECT state,generation,fence,publication_key IS NOT NULL AS has_intent,provider_upload_id IS NOT NULL AS has_provider
            FROM upload_transfers WHERE id={key} AND user_id={user_id}
            AND state IN ('transferring','ready_to_publish','publishing','verifying','needs_review')
            AND lease_owner IS NOT NULL AND lease_expires_at<=clock_timestamp()
            AND spool_state='retained' AND spool_key IS NOT NULL
            AND EXISTS (SELECT 1 FROM telegram_upload_bindings b WHERE b.transfer_id={key} AND b.user_id={user_id})
            FOR UPDATE").select_one().await?;
        let Some(row)=row else {return Ok(RecoveryOutcome::Unchanged)};
        let state:String=row.try_get("state")?;
        let generation:i64=row.try_get("generation")?;
        let fence:i64=row.try_get("fence")?;
        let has_intent:bool=row.try_get("has_intent")?;
        let has_provider:bool=row.try_get("has_provider")?;
        let (next,outcome)=if has_intent {
            ("needs_review",RecoveryOutcome::PublicationReview)
        } else if matches!(state.as_str(),"publishing"|"verifying"|"needs_review") {
            return Err(DurableError::CorruptCheckpoint.into());
        } else {
            let pending=db::query!("SELECT EXISTS(SELECT 1 FROM upload_transfer_parts WHERE transfer_id={key} AND generation={generation} AND acknowledged_at IS NULL)").scalar::<bool>().await?.ok_or(DurableError::CorruptCheckpoint)?;
            if pending {
                if !has_provider {return Err(DurableError::CorruptCheckpoint.into());}
                ("paused",RecoveryOutcome::PartReview)
            } else {
                // No unresolved committed dispatch exists. Any future claim
                // using the old fence is rejected. Already recorded ACKs are
                // retained; temporary provider lifetime is a separate issue.
                (state.as_str(),RecoveryOutcome::Resumable)
            }
        };
        let changed=db::query!("UPDATE upload_transfers SET state={next},fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp()
            WHERE id={key} AND user_id={user_id} AND fence={fence} AND generation={generation}
            AND lease_owner IS NOT NULL AND lease_expires_at<=clock_timestamp()").update().await?;
        if changed!=1 {return Err(DurableError::NotOwned.into());}
        Ok(outcome)
    }).await
}

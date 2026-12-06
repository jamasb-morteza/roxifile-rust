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
    db::transaction(async |_| recover_locked(user_id, key).await).await
}

async fn recover_locked(user_id: i64, key: i64) -> laravel::Result<RecoveryOutcome> {
    // Acquire the transfer row lock before inspecting the ACK ledger.
    // Every claim/ACK also locks this row, so a stale worker cannot create
    // another committed claim between classification and fencing.
    let row=db::query!("SELECT state,generation,fence,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,provider_upload_id,publication_key IS NOT NULL AS has_intent,provider_upload_id IS NOT NULL AS has_provider
            FROM upload_transfers WHERE id={key} AND user_id={user_id}
            AND state IN ('transferring','ready_to_publish','publishing','verifying','needs_review')
            AND lease_owner IS NOT NULL AND lease_expires_at<=clock_timestamp()
            AND spool_state='retained' AND spool_key IS NOT NULL
            AND EXISTS (SELECT 1 FROM telegram_upload_bindings b WHERE b.transfer_id={key} AND b.user_id={user_id})
            FOR UPDATE SKIP LOCKED").select_one().await?;
    let Some(row) = row else {
        return Ok(RecoveryOutcome::Unchanged);
    };
    let state: String = row.try_get("state")?;
    let generation: i64 = row.try_get("generation")?;
    let fence: i64 = row.try_get("fence")?;
    let has_intent: bool = row.try_get("has_intent")?;
    let has_provider: bool = row.try_get("has_provider")?;
    let (next, outcome) = if has_intent {
        ("needs_review", RecoveryOutcome::PublicationReview)
    } else if matches!(state.as_str(), "publishing" | "verifying" | "needs_review") {
        return Err(DurableError::CorruptCheckpoint.into());
    } else {
        let pending = has_unknown_claim(key, generation).await?;
        let cursor = geometry(&row, progress(&row)?)?.1;
        let handle = row.try_get::<Option<String>>("provider_upload_id")?;
        let receipt=db::query!("SELECT provider_upload_id FROM upload_provider_generations WHERE transfer_id={key} AND generation={generation}").scalar::<String>().await?;
        let consistent = handle == receipt && valid_ledger_prefix(key, generation, cursor).await?;
        if pending || !consistent {
            if pending && !has_provider {
                return Err(DurableError::CorruptCheckpoint.into());
            }
            ("paused", RecoveryOutcome::PartReview)
        } else {
            // No unresolved committed dispatch exists. Any future claim
            // using the old fence is rejected. Already recorded ACKs are
            // retained; temporary provider lifetime is a separate issue.
            (state.as_str(), RecoveryOutcome::Resumable)
        }
    };
    let changed=db::query!("UPDATE upload_transfers SET state={next},fence=fence+1,manual_retry_fence=NULL,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp()
            WHERE id={key} AND user_id={user_id} AND fence={fence} AND generation={generation}
            AND lease_owner IS NOT NULL AND lease_expires_at<=clock_timestamp()").update().await?;
    if changed != 1 {
        return Err(DurableError::NotOwned.into());
    }
    Ok(outcome)
}

/// Local maintenance can classify committed evidence without opening a
/// provider session, even while the account is blocked or unowned. The
/// matching private spool root is required; no physical file is modified.
impl spool::Spool {
    /// Fence abandoned browser leases independently of the forwarding lease.
    /// No filesystem length is trusted here. The next guarded append
    /// reconciles an uncommitted tail against the committed ingress offset.
    pub async fn recover_expired_ingress(&self) -> laravel::Result<u64> {
        if !self.retirement_root_matches().await? {
            return Ok(0);
        }
        db::query!(
            "WITH expired AS (
            SELECT id FROM upload_transfers
            WHERE tus_enabled AND spool_key IS NOT NULL AND spool_state='retained'
            AND ingress_lease_owner IS NOT NULL AND ingress_lease_expires_at<=clock_timestamp()
            ORDER BY ingress_lease_expires_at,id LIMIT 32 FOR UPDATE SKIP LOCKED
        ) UPDATE upload_transfers t SET ingress_fence=ingress_fence+1,
            ingress_lease_owner=NULL,ingress_lease_expires_at=NULL,updated_at=clock_timestamp()
            FROM expired WHERE t.id=expired.id"
        )
        .update()
        .await
    }

    pub async fn recover_expired_transfers(&self) -> laravel::Result<Vec<(UploadId, RecoveryOutcome)>> {
        if !self.retirement_root_matches().await? {
            return Ok(Vec::new());
        }
        db::transaction(async |_| {
            let rows = db::query!(
                "SELECT t.id,t.user_id FROM upload_transfers t
                WHERE t.state IN ('transferring','ready_to_publish','publishing','verifying','needs_review')
                AND t.lease_owner IS NOT NULL AND t.lease_expires_at<=clock_timestamp()
                AND t.spool_state='retained' AND t.spool_key IS NOT NULL
                AND EXISTS(SELECT 1 FROM telegram_upload_bindings b WHERE b.transfer_id=t.id AND b.user_id=t.user_id)
                ORDER BY t.lease_expires_at,t.id LIMIT 32 FOR UPDATE OF t SKIP LOCKED"
            )
            .select()
            .await?;
            let mut outcomes = Vec::with_capacity(rows.len());
            for row in rows {
                let id = UploadId::from_db(row.try_get("id")?)?;
                let user = row.try_get("user_id")?;
                let outcome = recover_locked(user, id.get()).await?;
                if outcome != RecoveryOutcome::Unchanged {
                    outcomes.push((id, outcome));
                }
            }
            Ok(outcomes)
        })
        .await
    }
}

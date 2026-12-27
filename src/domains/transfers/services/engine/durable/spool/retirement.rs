//! Single-host retirement: persisted intent, stable filesystem lock and
//! conservative cancellation evidence. Unowned files are audit-only.
use super::*;

const BATCH: i64 = 32;
const AUDIT_PAGE: usize = 128;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RetirementReport {
    pub settled: u64,
    pub cleaned: u64,
    pub deferred: u64,
}

#[derive(Debug, Default)]
pub struct OrphanAudit {
    pub candidates: Vec<String>,
    pub next_after: Option<String>,
    pub unrecognized: u64,
    pub budget_initialized: bool,
}

impl Spool {
    pub(crate) async fn retirement_root_matches(&self) -> laravel::Result<bool> {
        let identity = self.root_identity.as_str();
        let global = self.global_limit.to_db();
        let user = self.user_limit.to_db();
        let row = db::query!("SELECT root_identity,global_limit,user_limit FROM upload_spool_budget WHERE singleton")
            .select_one()
            .await?;
        let Some(row) = row else { return Ok(false) };
        if row.try_get::<i64>("global_limit")? != global || row.try_get::<i64>("user_limit")? != user {
            return Err(SpoolError::Quota.into());
        }
        let persisted: String = row.try_get("root_identity")?;
        if persisted == identity {
            return Ok(true);
        }
        if self.can_upgrade_legacy_identity(&persisted) {
            let changed = db::query!(
                "UPDATE upload_spool_budget
                 SET root_identity={identity}
                 WHERE singleton AND root_identity={persisted} AND global_limit={global} AND user_limit={user}"
            )
            .update()
            .await?;
            if changed == 1 {
                tracing::info!("Upgraded persisted spool root identity from legacy device id to persistent fsid");
                return Ok(true);
            }
            let current = db::query!(
                "SELECT EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity} AND global_limit={global} AND user_limit={user})"
            )
            .scalar::<bool>()
            .await?;
            if current == Some(true) {
                return Ok(true);
            }
        }
        Err(SpoolError::Quota.into())
    }

    /// Explicit operator intent for an already verified Telegram storage
    /// object. Keep successful source bytes by default until requested.
    pub async fn request_verified_retirement(&self, user: i64, transfer: UploadId) -> laravel::Result<()> {
        if !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let id = transfer.get();
        let changed=db::query!("UPDATE upload_transfers t SET spool_state='cleanup_pending',
            cleanup_requested_at=COALESCE(cleanup_requested_at,clock_timestamp()),updated_at=clock_timestamp()
            WHERE t.id={id} AND t.user_id={user} AND t.spool_key IS NOT NULL AND t.state='completed'
            AND t.spool_state IN ('retained','cleanup_pending') AND t.lease_owner IS NULL
            AND t.telegram_message_id IS NOT NULL AND t.file_identifier IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=t.id AND r.user_id=t.user_id)
            AND EXISTS(SELECT 1 FROM storage_objects o JOIN telegram_transfer_routes b ON b.transfer_id=o.id AND b.user_id=o.user_id AND b.available
                WHERE o.id=t.id AND o.user_id=t.user_id AND o.size_bytes=t.total_bytes
                AND o.sha256=t.source_digest AND o.sha256=t.verified_digest
                AND t.verified_bytes=t.total_bytes AND o.verified_at=t.destination_verified_at)").update().await?;
        if changed != 1 {
            return Err(DurableError::NotOwned.into());
        }
        Ok(())
    }

    /// All generations must lack outstanding claims. Cancellation already
    /// fenced ingress/forwarding; the stable lock proves local I/O drained.
    /// No Telegram RPC is issued. Ambiguous parts require explicit review.
    async fn settle_for_retirement(&self, user: i64, id: UploadId, key: &str) -> laravel::Result<bool> {
        let _guard = self.guard(key).await?;
        let id = id.get();
        let changed=db::query!("UPDATE upload_transfers SET state='cancelled',cancellation_settled_at=clock_timestamp(),
            spool_state='cleanup_pending',cleanup_requested_at=clock_timestamp(),
            fence=fence+1,lease_owner=NULL,lease_expires_at=NULL,updated_at=clock_timestamp()
            WHERE id={id} AND user_id={user} AND spool_key::text={key}
            AND state='cancellation_requested' AND spool_state='retained'
            AND ingress_lease_owner IS NULL AND (lease_owner IS NULL OR lease_expires_at<=clock_timestamp())
            AND publication_key IS NULL AND file_identifier IS NULL
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.acknowledged_at IS NULL)").update().await?;
        Ok(changed == 1)
    }

    /// Bounded scheduler pass. No automatic retirement of successful files
    /// without operator intent; cancelled files with unresolved claims remain.
    pub async fn retire_spools(&self) -> laravel::Result<RetirementReport> {
        let mut report = RetirementReport::default();
        if !self.retirement_root_matches().await? {
            return Ok(report);
        }
        let rows = db::query!(
            "SELECT id,user_id,spool_key::text AS key FROM upload_transfers t
            WHERE spool_key IS NOT NULL AND state='cancellation_requested' AND spool_state='retained'
            AND ingress_lease_owner IS NULL AND (lease_owner IS NULL OR lease_expires_at<=clock_timestamp())
            AND publication_key IS NULL AND file_identifier IS NULL
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.acknowledged_at IS NULL)
            ORDER BY updated_at,id LIMIT {BATCH}"
        )
        .select()
        .await?;
        for row in rows {
            let id = UploadId::from_db(row.try_get("id")?)?;
            let user: i64 = row.try_get("user_id")?;
            let key: String = row.try_get("key")?;
            match self.settle_for_retirement(user, id, &key).await {
                Ok(true) => report.settled += 1,
                Ok(false) => report.deferred += 1,
                Err(_) => {
                    report.deferred += 1;
                    // Rotate blocked candidates so other eligible rows progress.
                    let id = id.get();
                    db::query!("UPDATE upload_transfers SET updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND state='cancellation_requested'").update().await?;
                    tracing::warn!(transfer_id = id, "Spool cancellation settlement deferred");
                }
            }
        }
        let rows=db::query!("SELECT id,user_id FROM upload_transfers t
            WHERE spool_key IS NOT NULL AND state IN ('completed','cancelled') AND spool_state='cleanup_pending'
            AND (lease_owner IS NULL OR lease_expires_at<=clock_timestamp())
            AND (state='completed' OR (publication_key IS NULL AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.acknowledged_at IS NULL)))
            ORDER BY updated_at,id LIMIT {BATCH}").select().await?;
        for row in rows {
            let id = UploadId::from_db(row.try_get("id")?)?;
            let user: i64 = row.try_get("user_id")?;
            match acquire_cleanup(user, id, "spool-retirement", 60).await {
                Ok(lease) => match self.cleanup(&lease).await {
                    Ok(()) => report.cleaned += 1,
                    Err(_) => {
                        // Keep the durable cleanup intent; the short lease
                        // expires and a successor can confirm absence.
                        report.deferred += 1;
                        tracing::warn!(transfer_id = id.get(), "Spool cleanup deferred");
                    }
                },
                Err(_) => report.deferred += 1,
            }
        }
        Ok(report)
    }

    /// Read-only paged inventory. Unrecognized or unowned files can be
    /// restored DB evidence; never infer permission to unlink them.
    /// Stable lock inodes are intentionally retained, even for cleaned rows.
    pub async fn audit_orphans(&self, after: Option<String>) -> laravel::Result<OrphanAudit> {
        self.check_root()?;
        let budget_initialized = self.retirement_root_matches().await?;
        if !budget_initialized {
            let has_spool_rows = db::query!(
                "SELECT EXISTS(SELECT 1 FROM upload_transfers WHERE spool_key IS NOT NULL)
                 OR EXISTS(SELECT 1 FROM download_cache)
                 OR EXISTS(SELECT 1 FROM source_repairs)"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
            if has_spool_rows {
                return Err(SpoolError::Quota.into());
            }
        }
        let root = self.root.clone();
        let (names, unrecognized) = tokio::task::spawn_blocking(move || -> laravel::Result<_> {
            let mut names = std::collections::BTreeSet::new();
            let mut unrecognized = 0;
            for entry in fs::Dir::read_from(&*root)? {
                let entry = entry?;
                let Ok(name) = entry.file_name().to_str() else {
                    unrecognized += 1;
                    continue;
                };
                if matches!(
                    name,
                    "." | ".."
                        | ".transfer-supervisor.lock"
                        | ".telegram-runtime.sock"
                        | ".transfer-maintenance.lock"
                        | UPLOAD_POLICY
                        | ACCOUNT_UPLOAD_POLICY
                        | CONNECTION_UPLOAD_POLICY
                        | DC_UPLOAD_POLICY
                ) || name
                    .strip_prefix(".upload-slot-")
                    .and_then(|v| v.strip_suffix(".lock"))
                    .is_some_and(|v| {
                        v.parse::<usize>()
                            .is_ok_and(|n| n < MAX_UPLOAD_SLOTS && v == n.to_string())
                    })
                    || name
                        .strip_prefix(".upload-account-")
                        .and_then(|v| v.strip_suffix(".lock"))
                        .and_then(|v| v.split_once("-slot-"))
                        .is_some_and(|(account, slot)| {
                            account.parse::<i64>().is_ok_and(|n| n > 0 && account == n.to_string())
                                && slot
                                    .parse::<usize>()
                                    .is_ok_and(|n| n < MAX_UPLOAD_SLOTS && slot == n.to_string())
                        })
                    || name
                        .strip_prefix(".upload-connection-")
                        .and_then(|v| v.strip_suffix(".lock"))
                        .and_then(|v| v.split_once("-slot-"))
                        .is_some_and(|(session, slot)| {
                            session.parse::<i64>().is_ok_and(|n| n > 0 && session == n.to_string())
                                && slot
                                    .parse::<usize>()
                                    .is_ok_and(|n| n < MAX_UPLOAD_SLOTS && slot == n.to_string())
                        })
                    || name
                        .strip_prefix(".upload-dc-")
                        .and_then(|v| v.strip_suffix(".lock"))
                        .and_then(|v| v.split_once("-slot-"))
                        .is_some_and(|(dc, slot)| {
                            dc.parse::<i32>()
                                .is_ok_and(|n| (1..=5).contains(&n) && dc == n.to_string())
                                && slot
                                    .parse::<usize>()
                                    .is_ok_and(|n| n < MAX_UPLOAD_SLOTS && slot == n.to_string())
                        })
                    || name
                        .strip_prefix(".telegram-session-")
                        .or_else(|| name.strip_prefix(".telegram-waiting-"))
                        .and_then(|v| v.strip_suffix(".lock"))
                        .and_then(|v| v.split_once('-'))
                        .is_some_and(|(user, id)| {
                            user.parse::<i64>().is_ok_and(|v| v > 0) && id.parse::<i64>().is_ok_and(|v| v > 0)
                        })
                {
                    continue;
                }
                let Some((key, suffix)) = name.rsplit_once('.') else {
                    unrecognized += 1;
                    continue;
                };
                if (!matches!(suffix, "data" | "cache" | "lock")
                    && super::repair::parse_quarantine_suffix(suffix).is_none())
                    || key_name(key, suffix).is_err()
                    || key.bytes().any(|b| b.is_ascii_uppercase())
                {
                    unrecognized += 1;
                    continue;
                }
                if after.as_ref().is_some_and(|cursor| name <= cursor.as_str()) {
                    continue;
                }
                names.insert(name.to_owned());
                if names.len() > AUDIT_PAGE + 1 {
                    names.pop_last();
                }
            }
            Ok((names, unrecognized))
        })
        .await??;
        let more = names.len() > AUDIT_PAGE;
        let mut report = OrphanAudit {
            unrecognized,
            budget_initialized,
            ..Default::default()
        };
        for name in names.into_iter().take(AUDIT_PAGE) {
            let (key, suffix) = name.rsplit_once('.').ok_or(SpoolError::UnsafePath)?;
            let candidate = if let Some((target, generation)) = super::repair::parse_quarantine_suffix(suffix) {
                db::query!("SELECT NOT EXISTS(SELECT 1 FROM source_repairs q JOIN upload_transfers t ON t.id=q.object_id AND t.user_id=q.user_id
                    WHERE t.spool_key=CAST({key} AS uuid) AND q.target={target} AND q.generation={generation} AND q.released_at IS NULL AND q.abandoned_at IS NULL)").scalar::<bool>().await?.unwrap_or(true)
            } else {
                let row=db::query!("SELECT t.spool_state,EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=t.id AND c.user_id=t.user_id) AS cache FROM upload_transfers t WHERE t.spool_key=CAST({key} AS uuid)").select_one().await?;
                match row {
                    None => true,
                    Some(row) => match suffix {
                        "data" => row.try_get::<String>("spool_state")? == "cleaned",
                        "cache" => !row.try_get::<bool>("cache")?,
                        _ => false,
                    },
                }
            };
            if candidate {
                report.candidates.push(name.clone());
            }
            if more {
                report.next_after = Some(name);
            }
        }
        Ok(report)
    }
}

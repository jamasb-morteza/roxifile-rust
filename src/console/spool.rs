use crate::{config::SpoolStorage, domains::transfers::durable::UploadId};
use laravel::{
    config::Section,
    console::{Console, command},
};

/// Request retirement of a verified retained source. Scheduler performs cleanup.
#[command("spool:retire")]
async fn retire(
    user_id: i64,
    transfer_id: i64,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    config
        .open()?
        .request_verified_retirement(user_id, UploadId::from_db(transfer_id)?)
        .await?;
    console.success("Verified source retirement requested; cleanup is deferred until safe.");
    Ok(())
}

/// Read-only orphan inventory. Never deletes unknown files.
#[command("spool:audit-orphans")]
async fn audit(
    #[arg(long)] after: Option<String>,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    let report = config.open()?.audit_orphans(after).await?;
    if !report.budget_initialized {
        console.line(
            "Spool budget not yet initialized (no spool reservations recorded); read-only directory scan completed without anchoring root identity.",
        );
    }
    for candidate in report.candidates {
        console.line(format!("Review candidate: {candidate}"));
    }
    console.line(format!("Unrecognized directory entries: {}", report.unrecognized));
    if let Some(after) = report.next_after {
        console.line(format!("Next page: spool:audit-orphans --after {after}"));
    }
    Ok(())
}

/// Inspect one managed spool/cache pair and the current reservation ledger.
#[command("spool:audit-integrity")]
async fn audit_integrity(
    user_id: i64,
    transfer_id: i64,
    #[arg(long)] full: bool,
    #[arg(long)] record: bool,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    let spool = config.open()?;
    let result = if record {
        crate::domains::storage::audit_history::record_local(&spool, user_id, transfer_id, full).await?
    } else {
        spool.audit_local(user_id, transfer_id, full).await?
    };
    let budget = spool.audit_budget(user_id).await?;
    console.line(format!("Transfer {transfer_id}: {result:?}"));
    console.line(format!("Reservation ledger: {budget:?}"));
    console.line("No repair, truncation or quota release performed. --record persists audit evidence only.");
    Ok(())
}

/// Inspect durable repair/quarantine reservations for a single owned object.
#[command("spool:repair-status")]
async fn repair_status(
    user_id: i64,
    object_id: i64,
    #[arg(long)] cache: bool,
    #[arg(long)] before: Option<i32>,
    console: &mut Console,
) -> laravel::Result<()> {
    let rows = crate::domains::storage::actions::repair::repair_status(user_id, object_id, cache, before).await?;
    for row in &rows {
        console.line(format!(
            "generation={} target={} state={} damaged_bytes={} reserved_bytes={} started={} completed={}",
            row.generation,
            row.target,
            row.state,
            row.damaged_bytes,
            row.reserved_bytes,
            row.started,
            row.completed.as_deref().unwrap_or("pending")
        ));
    }
    if rows.len() == 50 {
        console.line(format!("Next page: --before {}", rows.last().unwrap().generation));
    }
    Ok(())
}

/// Release one completed quarantine after the minimum retention period.
#[command("spool:release-quarantine")]
async fn release_quarantine(
    user_id: i64,
    object_id: i64,
    generation: i32,
    #[arg(long)] cache: bool,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::domains::transfers::durable::spool::RecoveryTarget;
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(laravel::abort_with(422, "Interactive terminal required."));
    }
    if !console
        .confirm("Permanently remove the verified repair's damaged quarantine copy and release its reservation?")
        .default(false)
        .await?
    {
        return Ok(());
    }
    config
        .open()?
        .release_quarantine(
            user_id,
            object_id,
            if cache {
                RecoveryTarget::Cache
            } else {
                RecoveryTarget::Spool
            },
            generation,
        )
        .await?;
    console.success("Quarantine absence verified and reservation released; repair receipt retained.");
    Ok(())
}

/// Resolve a staged repair or explicitly abandon an unstarted extra reservation.
#[command("spool:settle-repair")]
async fn settle_repair(
    user_id: i64,
    object_id: i64,
    generation: i32,
    #[arg(long)] cache: bool,
    #[arg(long)] abandon: bool,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::domains::transfers::durable::spool::RecoveryTarget;
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(laravel::abort_with(422, "Interactive terminal required."));
    }
    if !console
        .confirm(if abandon {
            "Abandon this unstaged repair and release only the extra reservation? Damaged source remains unchanged."
        } else {
            "Settle this repair using existing verified local evidence? No Telegram call or source deletion."
        })
        .default(false)
        .await?
    {
        return Ok(());
    }
    let result = config
        .open()?
        .settle_repair(
            user_id,
            object_id,
            if cache {
                RecoveryTarget::Cache
            } else {
                RecoveryTarget::Spool
            },
            generation,
            abandon,
        )
        .await?;
    console.line(format!("Repair settlement: {result:?}"));
    Ok(())
}

/// Process pending cross-provider transfer jobs (Telegram account migration / Mesh staging).
#[command("storage:process-cross-transfers")]
async fn process_cross_transfers(
    #[arg(long, default_value_t = 10)] limit: i64,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    let report =
        crate::domains::storage::actions::cross_provider::process_pending_cross_transfers(&config, limit.clamp(1, 50))
            .await?;
    console.line(format!(
        "Cross-provider batch: processed={}, completed={}, failed={}",
        report.processed, report.completed, report.failed
    ));
    Ok(())
}

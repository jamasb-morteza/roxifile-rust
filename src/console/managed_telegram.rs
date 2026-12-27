use crate::domains::telegram::actions::managed_ops;
use laravel::console::{Console, command};

#[command("telegram:managed-outbox")]
async fn managed_outbox(#[arg(long)] limit: Option<i64>, console: &mut Console) -> laravel::Result<()> {
    let report = managed_ops::process_due_outbox(limit.unwrap_or(50)).await?;
    console.line(format!(
        "Managed outbox: claimed={} processed={} retrying={} failed={}",
        report.claimed, report.processed, report.retrying, report.failed
    ));
    Ok(())
}

#[command("telegram:managed-reconcile")]
async fn managed_reconcile(#[arg(long)] process_outbox: bool, console: &mut Console) -> laravel::Result<()> {
    let run = managed_ops::reconcile_all(None).await?;
    console.line(format!(
        "Managed reconcile #{}: accounts={} drives={} stale_grants_revoked={} challenges_swept={} permission_lost={} quota_drift={} alerts_raised={}",
        run.id,
        run.accounts_checked,
        run.drives_checked,
        run.stale_workspace_grants_revoked,
        run.expired_challenges_swept,
        run.permission_lost_drives,
        run.quota_drift_accounts,
        run.alerts_raised
    ));
    if process_outbox {
        let report = managed_ops::process_due_outbox(50).await?;
        console.line(format!(
            "Managed outbox: claimed={} processed={} retrying={} failed={}",
            report.claimed, report.processed, report.retrying, report.failed
        ));
    }
    Ok(())
}

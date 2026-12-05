mod catalog;
mod inspire;
mod proxy;
mod spool;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(transfer_maintenance).every_minute();
    schedule
        .call(crate::support::telegram::proxy_probe::scheduled)
        .every_minute();
}

#[cfg(feature = "grammers-client")]
mod telegram;

async fn expire_incomplete_uploads() -> laravel::Result<()> {
    let count = crate::support::transfers::durable::expire_incomplete_tus().await?;
    if count > 0 {
        tracing::info!(
            expired_uploads = count,
            "Expired incomplete TUS uploads fenced; cancellation settlement pending"
        );
    }
    Ok(())
}

async fn prune_download_cache(config: laravel::config::Section<crate::config::SpoolStorage>) -> laravel::Result<()> {
    let spool = config.open()?;
    if !spool.retirement_root_matches().await? {
        return Ok(());
    }
    let count = spool.prune_download_cache().await?;
    if count > 0 {
        tracing::info!(count, "Removed eligible verified download caches");
    }
    Ok(())
}

async fn retire_spools(config: laravel::config::Section<crate::config::SpoolStorage>) -> laravel::Result<()> {
    let report = config.open()?.retire_spools().await?;
    if report.settled + report.cleaned + report.deferred > 0 {
        tracing::info!(
            settled = report.settled,
            cleaned = report.cleaned,
            deferred = report.deferred,
            "Spool retirement pass"
        );
    }
    Ok(())
}

async fn record_reclaimed() -> laravel::Result<()> {
    crate::support::telegram::deletion::record_reclaimed().await?;
    Ok(())
}

async fn transfer_maintenance(
    queue: laravel::config::Section<crate::config::MaintenanceQueue>,
    config: laravel::config::Section<crate::config::SpoolStorage>,
) -> laravel::Result<()> {
    if queue.enabled {
        crate::jobs::TransferMaintenance {}.dispatch().await?;
        return Ok(());
    }
    let expire = expire_incomplete_uploads().await;
    let prune = prune_download_cache(config.clone()).await;
    let retire = retire_spools(config).await;
    let reclaimed = record_reclaimed().await;
    expire?;
    prune?;
    retire?;
    reclaimed
}

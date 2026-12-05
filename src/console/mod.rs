mod catalog;
mod inspire;
mod proxy;
mod spool;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(expire_incomplete_uploads).every_minute();
    schedule.call(prune_download_cache).every_minute();
    schedule.call(retire_spools).every_minute();
    schedule.call(record_reclaimed).every_minute();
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
    let count = config.open()?.prune_download_cache().await?;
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

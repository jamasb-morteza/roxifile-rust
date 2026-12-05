use crate::{
    config::SpoolStorage,
    events::TransferMaintenanceCompleted,
    support::{telegram::deletion, transfers::durable},
};
use laravel::{
    config::Section,
    queue::{Queueable, job},
};

#[derive(Queueable)]
pub struct TransferMaintenance {}

#[job(queue = "roxifile-maintenance", tries = 3, backoff = [10.seconds(), 30.seconds()], timeout = 120.seconds())]
impl TransferMaintenance {
    pub async fn handle(self, config: Section<SpoolStorage>) -> laravel::Result<()> {
        run_maintenance(&config).await
    }
}

/// Only periodic, independently fenced local maintenance can fall back.
/// A dispatch error may mean a job was queued; both paths use the same guard.
/// Never apply this policy to provider RPCs, catalog workflows or other jobs.
pub async fn dispatch_maintenance(config: &SpoolStorage, queued: bool) -> laravel::Result<()> {
    if queued {
        match tokio::time::timeout(std::time::Duration::from_secs(8), TransferMaintenance {}.dispatch()).await {
            Ok(Ok(_)) => return Ok(()),
            _ => tracing::warn!("Maintenance queue dispatch unconfirmed; attempting fenced local maintenance"),
        }
    }
    run_maintenance(config).await
}

async fn run_maintenance(config: &SpoolStorage) -> laravel::Result<()> {
    let spool = config.open()?;
    if !spool.retirement_root_matches().await? {
        return Ok(());
    }
    let Some(_guard) = spool.lock_maintenance()? else {
        return Ok(());
    };
    let expired = durable::expire_incomplete_tus().await;
    let pruned = spool.prune_download_cache().await;
    let retired = spool.retire_spools().await;
    let reclaimed = deletion::record_reclaimed().await;
    // Keep every phase eligible even if another fails.
    let event = TransferMaintenanceCompleted {
        expired: expired?,
        pruned: u64::from(pruned?),
        retired: retired?.cleaned,
    };
    reclaimed?;
    if event.dispatch().await.is_err() {
        tracing::warn!("Maintenance completed; optional metrics event unavailable");
    }
    Ok(())
}

use crate::{config::SpoolStorage, domains::transfers::actions::maintenance::run_maintenance};
use laravel::{
    config::Section,
    queue::{Queueable, job},
};

#[derive(Queueable)]
pub struct TransferMaintenance {}

#[job(name = "app::jobs::TransferMaintenance", queue = "roxifile-maintenance", unique_for = 8.minutes(), tries = 3, backoff = [10.seconds(), 30.seconds()], timeout = 120.seconds())]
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
        match laravel::task::timeout(std::time::Duration::from_secs(8), TransferMaintenance {}.dispatch()).await {
            Ok(Ok(_)) => return Ok(()),
            _ => tracing::warn!("Maintenance queue dispatch unconfirmed; attempting fenced local maintenance"),
        }
    }
    run_maintenance(config).await
}

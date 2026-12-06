mod catalog;
mod inspire;
mod proxy;
mod spool;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(transfer_maintenance).every_minute();
    schedule
        .call(crate::domains::networking::proxy_probe::scheduled)
        .every_minute();
}

#[cfg(feature = "grammers-client")]
mod telegram;

async fn transfer_maintenance(
    queue: laravel::config::Section<crate::config::MaintenanceQueue>,
    config: laravel::config::Section<crate::config::SpoolStorage>,
) -> laravel::Result<()> {
    crate::domains::transfers::jobs::maintenance::dispatch_maintenance(&config, queue.enabled).await
}

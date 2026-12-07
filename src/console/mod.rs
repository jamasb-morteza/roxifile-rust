mod catalog;
mod inspire;
mod proxy;
mod spool;
mod webhooks;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(transfer_maintenance).every_minute();
    schedule
        .call(crate::domains::networking::proxy_probe::scheduled)
        .every_minute();
    schedule.call(webhooks_dispatch).every_minute();
}

async fn webhooks_dispatch() -> laravel::Result<()> {
    crate::domains::identity::webhooks::dispatch_due_deliveries(25).await?;
    Ok(())
}

#[cfg(feature = "grammers-client")]
mod telegram;

async fn transfer_maintenance(
    queue: laravel::config::Section<crate::config::MaintenanceQueue>,
    config: laravel::config::Section<crate::config::SpoolStorage>,
) -> laravel::Result<()> {
    crate::domains::transfers::jobs::maintenance::dispatch_maintenance(&config, queue.enabled).await
}

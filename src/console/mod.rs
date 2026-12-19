mod catalog;
mod inspire;
mod proxy;
mod spool;
mod webhooks;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .call(crate::domains::telegram::actions::pairings::expire_pending)
        .every_minute();
    #[cfg(feature = "grammers-client")]
    schedule
        .call(crate::domains::telegram::jobs::pairing::schedule_receivers)
        .every_minute();
    schedule
        .call(crate::domains::telegram::jobs::inbox::schedule_inbox_drains)
        .every_minute();
    schedule.call(transfer_maintenance).every_minute();
    schedule
        .call(crate::domains::networking::proxy_probe::scheduled)
        .every_minute();
    schedule.call(webhooks_dispatch).every_minute();
    schedule.call(mesh_transfer_expiry).every_minute();
    schedule.call(cross_provider_transfers).every_minute();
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

async fn mesh_transfer_expiry() -> laravel::Result<()> {
    crate::domains::storage::actions::mesh::expire_due_mesh_transfers(None).await
}

async fn cross_provider_transfers(
    config: laravel::config::Section<crate::config::SpoolStorage>,
) -> laravel::Result<()> {
    crate::domains::storage::actions::cross_provider::process_pending_cross_transfers(&config, 10).await?;
    Ok(())
}

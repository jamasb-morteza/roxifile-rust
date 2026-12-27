mod catalog;
mod managed_telegram;
mod proxy;
mod spool;
mod webhooks;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .call(crate::domains::telegram::actions::pairings::expire_pending)
        .name("telegram-pairings-expire")
        .every_minute()
        .without_overlapping();
    #[cfg(feature = "grammers-client")]
    schedule
        .call(crate::domains::telegram::jobs::pairing::schedule_receivers)
        .name("telegram-pairing-receivers")
        .every_minute()
        .without_overlapping();
    schedule
        .call(crate::domains::telegram::jobs::inbox::schedule_inbox_drains)
        .name("telegram-inbox-drains")
        .every_minute()
        .without_overlapping();
    schedule
        .call(transfer_maintenance)
        .name("transfer-maintenance")
        .every_minute()
        .without_overlapping();
    schedule
        .call(crate::domains::networking::proxy_probe::scheduled)
        .name("proxy-probe-scheduled")
        .every_minute()
        .without_overlapping();
    schedule
        .job(crate::domains::identity::jobs::webhooks::DispatchDueWebhooks {})
        .name("webhooks-dispatch")
        .every_minute()
        .without_overlapping();
    schedule
        .job(crate::domains::storage::jobs::maintenance::ExpireDueMeshTransfers {})
        .name("mesh-transfer-expiry")
        .every_minute()
        .without_overlapping();
    schedule
        .job(crate::domains::storage::jobs::maintenance::ProcessPendingCrossTransfers {})
        .name("cross-provider-transfers")
        .every_minute()
        .without_overlapping();
    schedule
        .job(crate::domains::telegram::jobs::managed_ops::ProcessManagedOutbox {})
        .name("managed-telegram-outbox")
        .every_minute()
        .without_overlapping();
    schedule
        .job(crate::domains::telegram::jobs::managed_ops::ReconcileManagedTelegram {})
        .name("managed-telegram-reconcile")
        .daily()
        .without_overlapping();
}

#[cfg(feature = "grammers-client")]
mod telegram;

async fn transfer_maintenance(
    queue: laravel::config::Section<crate::config::MaintenanceQueue>,
    config: laravel::config::Section<crate::config::SpoolStorage>,
) -> laravel::Result<()> {
    crate::domains::transfers::jobs::maintenance::dispatch_maintenance(&config, queue.enabled).await
}

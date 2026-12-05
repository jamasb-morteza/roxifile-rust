use laravel::event::{Event, listener};

use crate::events::ExampleEvent;

#[listener]
pub async fn handle_example(event: Event<ExampleEvent>) {
    tracing::info!(id = event.id, "Example event received");
}

use crate::events::TransferMaintenanceCompleted;
use std::sync::Mutex;

// Process-local observability, never a source of durable transfer state.
static MAINTENANCE: Mutex<[u64; 4]> = Mutex::new([0; 4]);

#[listener]
pub async fn record_transfer_maintenance(event: Event<TransferMaintenanceCompleted>) {
    if laravel::foundation::host().is_some_and(|host| host.is_worker()) {
        let mut totals = MAINTENANCE.lock().unwrap_or_else(|error| error.into_inner());
        for (total, increment) in totals.iter_mut().zip([1, event.expired, event.pruned, event.retired]) {
            *total = total.saturating_add(increment);
        }
    } else {
        tracing::info!(
            expired = event.expired,
            pruned = event.pruned,
            retired = event.retired,
            "Transfer maintenance completed"
        );
    }
}

pub async fn flush_transfer_maintenance_metrics() {
    let [passes, expired, pruned, retired] = {
        let mut totals = MAINTENANCE.lock().unwrap_or_else(|error| error.into_inner());
        std::mem::take(&mut *totals)
    };
    if passes > 0 {
        tracing::info!(passes, expired, pruned, retired, "Transfer maintenance worker metrics");
    }
}

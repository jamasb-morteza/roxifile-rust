use crate::domains::identity::webhooks;
use laravel::console::{Console, command};

/// Dispatch queued and retrying outbound webhooks with HMAC signatures and backoff.
#[command("webhooks:dispatch")]
async fn dispatch(#[arg(long, default_value_t = 25)] limit: i64, console: &mut Console) -> laravel::Result<()> {
    let report = webhooks::dispatch_due_deliveries(limit).await?;
    console.info(format!(
        "Webhooks processed: delivered={}, retrying={}, failed={}",
        report.delivered, report.retrying, report.failed
    ));
    Ok(())
}

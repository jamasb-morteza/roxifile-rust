use crate::domains::identity::webhooks::dispatch_due_deliveries;
use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct DispatchDueWebhooks {}

#[job(
    name = "app::jobs::DispatchDueWebhooks",
    queue = "roxifile-maintenance",
    unique_for = 2.minutes(),
    tries = 3,
    backoff = [10.seconds(), 30.seconds()],
    timeout = 60.seconds()
)]
impl DispatchDueWebhooks {
    pub async fn handle(self) -> laravel::Result<()> {
        dispatch_due_deliveries(25).await?;
        Ok(())
    }
}

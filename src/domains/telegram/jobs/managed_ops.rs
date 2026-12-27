use crate::domains::telegram::actions::managed_ops;
use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct ProcessManagedOutbox {}

#[job(
    queue = "roxifile-maintenance",
    unique_for = 2.minutes(),
    tries = 1,
    timeout = 60.seconds()
)]
impl ProcessManagedOutbox {
    pub async fn handle(self) -> laravel::Result<()> {
        let _ = managed_ops::process_due_outbox(50).await?;
        Ok(())
    }
}

#[derive(Queueable)]
pub struct ReconcileManagedTelegram {}

#[job(
    queue = "roxifile-maintenance",
    unique_for = 10.minutes(),
    tries = 1,
    timeout = 120.seconds()
)]
impl ReconcileManagedTelegram {
    pub async fn handle(self) -> laravel::Result<()> {
        let _ = managed_ops::reconcile_all(None).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::testing::prelude::*;

    fn test_app() -> laravel::Application {
        crate::testing::configure().create()
    }

    #[laravel::test(app = test_app)]
    async fn managed_ops_jobs_coalesce_when_dispatched_repeatedly(_app: Application) -> laravel::Result<()> {
        let queue = laravel::queue::fake();
        ProcessManagedOutbox {}.dispatch().await?;
        ProcessManagedOutbox {}.dispatch().await?;
        ReconcileManagedTelegram {}.dispatch().await?;
        ReconcileManagedTelegram {}.dispatch().await?;
        queue.assert_pushed_times::<ProcessManagedOutbox>(1);
        queue.assert_pushed_times::<ReconcileManagedTelegram>(1);
        Ok(())
    }
}

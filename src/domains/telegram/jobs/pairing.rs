use crate::domains::telegram::actions::pairing_receiver;
use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct ReceivePairings {
    pub account_id: i64,
}

#[job(queue = "default", unique_for = 2.minutes(), tries = 1, timeout = 90.seconds())]
impl ReceivePairings {
    fn unique_id(&self) -> i64 {
        self.account_id
    }

    pub async fn handle(self) -> laravel::Result<()> {
        pairing_receiver::receive(self.account_id).await
    }
}

pub async fn schedule_receivers() -> laravel::Result<()> {
    for account_id in pairing_receiver::due_accounts().await? {
        ReceivePairings { account_id }.dispatch().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::testing::prelude::*;

    fn test_app() -> laravel::Application {
        crate::testing::configure().create()
    }

    #[laravel::test(app = test_app)]
    async fn pairing_jobs_coalesce_per_service_without_blocking_another_service(
        _app: Application,
    ) -> laravel::Result<()> {
        let queue = laravel::queue::fake();
        for account_id in [731, 731, 732] {
            ReceivePairings { account_id }.dispatch().await?;
        }
        queue.assert_pushed_times::<ReceivePairings>(2);
        Ok(())
    }
}

use crate::domains::telegram::actions::managed_inbox;
use laravel::queue::{Queueable, job};

const DEFAULT_BATCH_LIMIT: i64 = 50;

#[derive(Queueable)]
pub struct DrainManagedInbox {
    pub drive_id: i64,
    pub generation: i64,
}

#[job(queue = "default", unique_for = 2.minutes(), tries = 1, timeout = 90.seconds())]
impl DrainManagedInbox {
    fn unique_id(&self) -> String {
        format!("{}:{}", self.drive_id, self.generation)
    }

    pub async fn handle(self) -> laravel::Result<()> {
        let _ = managed_inbox::drain_drive(self.drive_id, self.generation, DEFAULT_BATCH_LIMIT).await?;
        Ok(())
    }
}

pub async fn dispatch_drive_drain(drive_id: i64, generation: i64) -> laravel::Result<()> {
    DrainManagedInbox { drive_id, generation }.dispatch().await?;
    Ok(())
}

pub async fn schedule_inbox_drains() -> laravel::Result<()> {
    for (drive_id, generation) in managed_inbox::due_drain_drives().await? {
        dispatch_drive_drain(drive_id, generation).await?;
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
    async fn inbox_drain_jobs_coalesce_per_drive_generation(_app: Application) -> laravel::Result<()> {
        let queue = laravel::queue::fake();
        for (drive_id, generation) in [(91, 1), (91, 1), (91, 2), (92, 1)] {
            dispatch_drive_drain(drive_id, generation).await?;
        }
        queue.assert_pushed_times::<DrainManagedInbox>(3);
        Ok(())
    }
}

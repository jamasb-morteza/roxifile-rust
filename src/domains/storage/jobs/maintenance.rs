use crate::{
    config::SpoolStorage,
    domains::storage::actions::{cross_provider, mesh},
};
use laravel::{
    config::Section,
    queue::{Queueable, job},
};

#[derive(Queueable)]
pub struct ExpireDueMeshTransfers {}

#[job(
    name = "app::jobs::ExpireDueMeshTransfers",
    queue = "roxifile-maintenance",
    unique_for = 2.minutes(),
    tries = 3,
    backoff = [10.seconds(), 30.seconds()],
    timeout = 60.seconds()
)]
impl ExpireDueMeshTransfers {
    pub async fn handle(self) -> laravel::Result<()> {
        mesh::expire_due_mesh_transfers(None).await
    }
}

#[derive(Queueable)]
pub struct ProcessPendingCrossTransfers {}

#[job(
    name = "app::jobs::ProcessPendingCrossTransfers",
    queue = "roxifile-maintenance",
    unique_for = 5.minutes(),
    tries = 3,
    backoff = [10.seconds(), 30.seconds()],
    timeout = 120.seconds()
)]
impl ProcessPendingCrossTransfers {
    pub async fn handle(self, config: Section<SpoolStorage>) -> laravel::Result<()> {
        cross_provider::process_pending_cross_transfers(&config, 10).await?;
        Ok(())
    }
}

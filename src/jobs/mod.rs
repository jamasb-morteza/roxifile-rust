use crate::{
    config::SpoolStorage,
    events::TransferMaintenanceCompleted,
    support::{telegram::deletion, transfers::durable},
};
use laravel::{
    cache,
    config::Section,
    queue::{Queueable, job},
    time::ToSpan,
};

#[derive(Queueable)]
pub struct TransferMaintenance {}

#[job(queue = "roxifile-maintenance", tries = 3, backoff = [10.seconds(), 30.seconds()], timeout = 120.seconds())]
impl TransferMaintenance {
    pub async fn handle(self, config: Section<SpoolStorage>) -> laravel::Result<()> {
        // Advisory admission only; physical and DB mutations remain independently fenced.
        let _: Option<()> = cache::lock("roxifile:transfer-maintenance:v1", 5.minutes())?
            .get(async || {
                let spool = config.open()?;
                if !spool.retirement_root_matches().await? {
                    return Ok(());
                }
                let expired = durable::expire_incomplete_tus().await;
                let pruned = spool.prune_download_cache().await;
                let retired = spool.retire_spools().await;
                let reclaimed = deletion::record_reclaimed().await;
                // All maintenance phases get a chance even if another returns an error.
                let event = TransferMaintenanceCompleted {
                    expired: expired?,
                    pruned: u64::from(pruned?),
                    retired: retired?.cleaned,
                };
                reclaimed?;
                if let Err(error) = event.dispatch().await {
                    laravel::report(error);
                }
                Ok(())
            })
            .await?;
        Ok(())
    }
}

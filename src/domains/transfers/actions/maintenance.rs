use crate::{config::SpoolStorage, domains::transfers::durable, events::TransferMaintenanceCompleted};

pub(crate) async fn run_maintenance(config: &SpoolStorage) -> laravel::Result<()> {
    let spool = config.open()?;
    if !spool.retirement_root_matches().await? {
        return Ok(());
    }
    let Some(_guard) = spool.lock_maintenance()? else {
        return Ok(());
    };
    let expired = durable::expire_incomplete_tus().await;
    let ingress = spool.recover_expired_ingress().await;
    let recovered = spool.recover_expired_transfers().await;
    let pruned = spool.prune_download_cache().await;
    let retired = spool.retire_spools().await;
    let reclaimed = crate::domains::storage::actions::deletion::record_reclaimed().await;
    // Keep every phase eligible even if another fails.
    let event = TransferMaintenanceCompleted {
        expired: expired?,
        pruned: u64::from(pruned?),
        retired: retired?.cleaned,
    };
    let ingress = ingress?;
    let recovered = recovered?;
    if ingress > 0 || !recovered.is_empty() {
        tracing::info!(
            count = recovered.len(),
            ingress,
            "Expired transfer checkpoints classified"
        );
    }
    reclaimed?;
    if event.dispatch().await.is_err() {
        tracing::warn!("Maintenance completed; optional metrics event unavailable");
    }
    Ok(())
}

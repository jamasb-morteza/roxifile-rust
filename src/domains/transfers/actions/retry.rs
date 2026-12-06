use crate::{config::SpoolStorage, domains::catalog, domains::transfers::durable, models::User};

pub(in crate::domains::transfers) async fn retry_transfer(
    user: &User,
    id: &str,
    spool: &SpoolStorage,
    fence: i64,
) -> laravel::Result<()> {
    let owner = catalog::owner(user)?;
    let transfer = durable::tus_info(owner, id).await.map_err(|e| {
        if e.downcast_ref::<durable::DurableError>().is_some() {
            laravel::abort(404)
        } else {
            e
        }
    })?;
    spool
        .open()?
        .manual_retry(owner, transfer.id, fence)
        .await
        .map_err(|e| {
            if durable::database_failure(&e) {
                laravel::abort_with(503, "Transfer state unavailable.")
            } else {
                laravel::abort_with(409, "Transfer retry is not safe or available.")
            }
        })?;
    Ok(())
}

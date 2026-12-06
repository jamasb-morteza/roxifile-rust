use crate::{
    config::SpoolStorage,
    models::User,
    support::{catalog, transfers::durable},
};
use laravel::config::Section;
use laravel::prelude::*;

#[laravel::input]
#[validate(authenticated)]
pub struct RetryTransfer {
    #[validate(required, max_length(19))]
    fence: String,
}

pub async fn store(
    user: Authenticated<User>,
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    Valid(input): Valid<RetryTransfer>,
) -> laravel::Result<Response> {
    if !super::tus::valid_uuid(&id) {
        return Err(laravel::abort(404));
    }
    let fence = input
        .fence
        .parse::<i64>()
        .ok()
        .filter(|v| *v > 0 && v.to_string() == input.fence)
        .ok_or_else(|| laravel::abort_with(422, "Invalid retry token."))?;
    let owner = catalog::owner(&user)?;
    let transfer = durable::tus_info(owner, &id).await.map_err(|e| {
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
    Ok(Response::new("")
        .with_status(laravel::http::StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}

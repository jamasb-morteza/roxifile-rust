use crate::{config::SpoolStorage, models::User};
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
    crate::domains::transfers::actions::retry::retry_transfer(&user, &id, &spool, fence).await?;
    Ok(Response::new("")
        .with_status(laravel::http::StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}

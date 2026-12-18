use crate::{domains::telegram::actions::pairings, models::User};
use laravel::prelude::*;

fn response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPairingInput {
    #[validate(required, max_length(20))]
    peer_id: String,
}

pub async fn start(actor: Authenticated<User>) -> laravel::Result<Response> {
    response(pairings::start(&actor).await?, StatusCode::CREATED)
}

pub async fn status(actor: Authenticated<User>) -> laravel::Result<Response> {
    response(pairings::status(&actor).await?, StatusCode::OK)
}

pub async fn confirm(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<ConfirmPairingInput>,
) -> laravel::Result<Response> {
    let pairing_id = parse_id(&id)?;
    let peer_id = form
        .peer_id
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid Telegram peer."))?;
    response(pairings::confirm(&actor, pairing_id, peer_id).await?, StatusCode::OK)
}

pub async fn cancel(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    pairings::cancel(&actor, parse_id(&id)?).await?;
    Ok(Response::new("").with_status(StatusCode::NO_CONTENT))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid Telegram pairing."))
}

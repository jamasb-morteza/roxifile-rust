use crate::{domains::telegram::actions::managed_channels, models::User};
use laravel::prelude::*;

fn response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StartChannelChallengeInput {
    #[validate(required, max_length(120))]
    label: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmChannelChallengeInput {
    #[validate(required, max_length(24))]
    channel_chat_id: String,
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    response(managed_channels::status(&actor).await?, StatusCode::OK)
}

pub async fn store_challenge(
    actor: Authenticated<User>,
    Valid(form): Valid<StartChannelChallengeInput>,
) -> laravel::Result<Response> {
    response(
        managed_channels::start_challenge(&actor, &form.label).await?,
        StatusCode::CREATED,
    )
}

pub async fn confirm_challenge(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<ConfirmChannelChallengeInput>,
) -> laravel::Result<Response> {
    let challenge_id = parse_positive_id(&id, "Invalid channel verification.")?;
    let channel_chat_id = form
        .channel_chat_id
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|id| *id <= -1_000_000_000_001)
        .ok_or_else(|| laravel::abort_with(422, "Invalid Telegram channel identifier."))?;
    response(
        managed_channels::confirm_challenge(&actor, challenge_id, channel_chat_id).await?,
        StatusCode::OK,
    )
}

pub async fn destroy_challenge(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let challenge_id = parse_positive_id(&id, "Invalid channel verification.")?;
    managed_channels::cancel_challenge(&actor, challenge_id).await?;
    Ok(Response::new("").with_status(StatusCode::NO_CONTENT))
}

pub async fn recover(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Channel Drive.")?;
    response(
        managed_channels::request_recovery(&actor, drive_id).await?,
        StatusCode::OK,
    )
}

pub async fn destroy(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Channel Drive.")?;
    managed_channels::revoke_drive(&actor, drive_id).await?;
    Ok(Response::new("").with_status(StatusCode::NO_CONTENT))
}

fn parse_positive_id(raw: &str, message: &'static str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, message))
}

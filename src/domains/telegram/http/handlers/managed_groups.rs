use crate::{domains::telegram::actions::managed_groups, models::User};
use laravel::prelude::*;

fn response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StartGroupChallengeInput {
    #[validate(required, max_length(120))]
    label: String,
    #[validate(one_of(["retain_telegram", "delete_telegram"]))]
    deletion_policy: Option<String>,
    #[validate(max_length(24))]
    workspace_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmGroupChallengeInput {
    #[validate(required, max_length(24))]
    group_chat_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateGroupDrivePolicyInput {
    #[validate(required, one_of(["retain_telegram", "delete_telegram"]))]
    deletion_policy: String,
    #[validate(max_length(24))]
    workspace_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateGroupGrantInput {
    #[validate(required, max_length(255))]
    email: String,
    #[validate(required, one_of(["family", "workspace"]))]
    scope: String,
    #[validate(max_length(24))]
    workspace_id: Option<String>,
    #[validate(required, one_of(["viewer", "uploader", "manager"]))]
    role: String,
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    response(managed_groups::status(&actor).await?, StatusCode::OK)
}

pub async fn store_challenge(
    actor: Authenticated<User>,
    Valid(form): Valid<StartGroupChallengeInput>,
) -> laravel::Result<Response> {
    let workspace_id = parse_optional_id(form.workspace_id.as_deref(), "Invalid workspace identifier.")?;
    response(
        managed_groups::start_challenge(&actor, &form.label, form.deletion_policy.as_deref(), workspace_id).await?,
        StatusCode::CREATED,
    )
}

pub async fn confirm_challenge(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<ConfirmGroupChallengeInput>,
) -> laravel::Result<Response> {
    let challenge_id = parse_positive_id(&id, "Invalid group verification.")?;
    let group_chat_id = form
        .group_chat_id
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|id| *id <= -1_000_000_000_001)
        .ok_or_else(|| laravel::abort_with(422, "Invalid Telegram group identifier."))?;
    response(
        managed_groups::confirm_challenge(&actor, challenge_id, group_chat_id).await?,
        StatusCode::OK,
    )
}

pub async fn destroy_challenge(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let challenge_id = parse_positive_id(&id, "Invalid group verification.")?;
    managed_groups::cancel_challenge(&actor, challenge_id).await?;
    Ok(Response::new("").with_status(StatusCode::NO_CONTENT))
}

pub async fn update_policy(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateGroupDrivePolicyInput>,
) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Group Drive identifier.")?;
    let workspace_id = parse_optional_id(form.workspace_id.as_deref(), "Invalid workspace identifier.")?;
    response(
        managed_groups::update_drive_policy(&actor, drive_id, &form.deletion_policy, workspace_id).await?,
        StatusCode::OK,
    )
}

pub async fn store_grant(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CreateGroupGrantInput>,
) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Group Drive identifier.")?;
    let workspace_id = parse_optional_id(form.workspace_id.as_deref(), "Invalid workspace identifier.")?;
    response(
        managed_groups::grant_member(&actor, drive_id, &form.email, &form.scope, workspace_id, &form.role).await?,
        StatusCode::CREATED,
    )
}

pub async fn destroy_grant(
    actor: Authenticated<User>,
    Params((id, grant_id)): Params<(String, String)>,
) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Group Drive identifier.")?;
    let grant_id = parse_positive_id(&grant_id, "Invalid Group Drive grant identifier.")?;
    managed_groups::revoke_grant(&actor, drive_id, grant_id).await?;
    Ok(Response::new("").with_status(StatusCode::NO_CONTENT))
}

pub async fn recover(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Group Drive identifier.")?;
    response(
        managed_groups::request_recovery(&actor, drive_id).await?,
        StatusCode::OK,
    )
}

pub async fn destroy(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Private Group Drive identifier.")?;
    managed_groups::revoke_drive(&actor, drive_id).await?;
    Ok(Response::new("").with_status(StatusCode::NO_CONTENT))
}

fn parse_positive_id(raw: &str, message: &'static str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, message))
}

fn parse_optional_id(raw: Option<&str>, message: &'static str) -> laravel::Result<Option<i64>> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(value) => parse_positive_id(value, message).map(Some),
    }
}

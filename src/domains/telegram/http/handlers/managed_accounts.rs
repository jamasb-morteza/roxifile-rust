use crate::domains::telegram::dto::managed_accounts::ManagedPolicy;
use crate::{domains::telegram::actions::managed_accounts, models::User};
use laravel::prelude::*;

fn default_username() -> String {
    String::new()
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateManagedAccountInput {
    #[validate(required, max_length(120))]
    label: String,
    #[serde(default = "default_username")]
    #[validate(max_length(64))]
    username: String,
    #[validate(min_value(1), max_value(1048576))]
    quota_mib: i64,
    #[validate(min_value(1), max_value(1048576))]
    max_file_mib: i64,
    #[validate(min_value(1), max_value(100000))]
    max_users: i64,
    #[validate(one_of(["paused", "pairing"]))]
    state: String,
    allow_channel_drives: Option<bool>,
    allow_group_drives: Option<bool>,
    allow_inbox: Option<bool>,
}

fn response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    response(managed_accounts::list(&actor).await?, StatusCode::OK)
}

pub async fn store(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let session_id = id
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid session identifier."))?;
    response(
        managed_accounts::register(&actor, session_id).await?,
        StatusCode::CREATED,
    )
}

pub async fn update(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateManagedAccountInput>,
) -> laravel::Result<Response> {
    let managed_id = id
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid managed account identifier."))?;
    response(
        managed_accounts::update(
            &actor,
            managed_id,
            ManagedPolicy {
                label: form.label,
                username: form.username,
                quota_mib: form.quota_mib,
                max_file_mib: form.max_file_mib,
                max_users: form.max_users,
                state: form.state,
                allow_channel_drives: form.allow_channel_drives,
                allow_group_drives: form.allow_group_drives,
                allow_inbox: form.allow_inbox,
            },
        )
        .await?,
        StatusCode::OK,
    )
}

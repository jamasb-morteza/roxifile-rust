use crate::domains::telegram::{
    actions::connections,
    dto::connections::{
        CreateInviteDto, CreateTelegramConnectionDto, CreateTelegramDestinationDto, UpdateTelegramConnectionDto,
    },
};
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::Sometimes;

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

fn json_response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_opt_i64(val: Option<serde_json::Value>) -> laravel::Result<Option<i64>> {
    let Some(val) = val else {
        return Ok(None);
    };
    match val {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::Number(num) => num
            .as_i64()
            .map(Some)
            .ok_or_else(|| laravel::abort_with(422, "Expected 64-bit signed integer.")),
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed
                    .parse::<i64>()
                    .map(Some)
                    .map_err(|_| laravel::abort_with(422, "Expected 64-bit signed integer."))
            }
        }
        _ => Err(laravel::abort_with(422, "Expected integer or decimal string.")),
    }
}

fn parse_patch_i64(val: Sometimes<Option<serde_json::Value>>) -> laravel::Result<Option<Option<i64>>> {
    match val {
        Sometimes::Missing => Ok(None),
        Sometimes::Present(inner) => parse_opt_i64(inner).map(Some),
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateConnectionInput {
    #[serde(default = "default_kind")]
    #[validate(max_length(32))]
    kind: String,
    #[serde(default)]
    #[validate(max_length(120))]
    label: String,
    #[serde(default = "default_dest_kind")]
    #[validate(max_length(32))]
    destination_kind: String,
    #[serde(default)]
    destination_chat_id: Option<serde_json::Value>,
    #[validate(max_length(200))]
    destination_title: Option<String>,
    #[serde(default)]
    quota_bytes: Option<serde_json::Value>,
    #[serde(default)]
    max_upload_bytes: Option<serde_json::Value>,
    #[serde(default)]
    is_default: bool,
    #[serde(default)]
    proxy_ids: Option<Vec<String>>,
    #[serde(default = "default_proxy_failure_limit")]
    proxy_failure_limit: u8,
}

fn default_proxy_failure_limit() -> u8 {
    crate::domains::networking::proxy_registry::DEFAULT_PROXY_ATTEMPTS
}

fn parse_proxy_ids(ids: Option<Vec<String>>) -> laravel::Result<Option<Vec<i64>>> {
    ids.map(|ids| ids.iter().map(|raw| parse_id(raw)).collect()).transpose()
}

fn default_kind() -> String {
    "personal".to_owned()
}

fn default_dest_kind() -> String {
    "saved_messages".to_owned()
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateConnectionInput {
    #[validate(max_length(120))]
    label: Option<String>,
    #[validate(max_length(32))]
    destination_kind: Option<String>,
    #[serde(default)]
    destination_chat_id: Option<serde_json::Value>,
    #[validate(max_length(200))]
    destination_title: Option<String>,
    quota_bytes: Sometimes<Option<serde_json::Value>>,
    max_upload_bytes: Sometimes<Option<serde_json::Value>>,
    is_default: Option<bool>,
    shared_enabled: Option<bool>,
    proxy_ids: Option<Vec<String>>,
    proxy_failure_limit: Option<u8>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DisconnectConnectionInput {
    #[validate(required)]
    password: laravel::hash::Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangeAccountInput {
    #[validate(required, max_length(20))]
    current_account_id: String,
    #[validate(max_length(24))]
    phone: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PhoneAuthInput {
    #[validate(required, max_length(24))]
    phone: String,
    #[validate(max_length(20))]
    confirmed_account_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CodeAuthInput {
    #[validate(required, max_length(128))]
    challenge_id: String,
    #[validate(required, max_length(16))]
    code: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PasswordAuthInput {
    #[validate(required, max_length(128))]
    challenge_id: String,
    #[validate(required, max_length(1024))]
    password: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct BotAuthInput {
    #[validate(required, max_length(512))]
    bot_token: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CancelAuthInput {
    #[serde(default)]
    #[validate(max_length(128))]
    challenge_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PollQrInput {
    #[validate(required, max_length(128))]
    challenge_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateInviteInput {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    invited_email: String,
    #[serde(default)]
    quota_bytes: Option<serde_json::Value>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AcceptInviteInput {
    #[validate(required, max_length(256))]
    invite_token: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct GrantSharedInput {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    grantee_email: String,
    #[serde(default)]
    quota_bytes: Option<serde_json::Value>,
}

fn default_true() -> bool {
    true
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateDestinationInput {
    #[validate(required, max_length(32))]
    destination_kind: String,
    #[validate(required, max_length(128))]
    title: String,
    #[serde(default)]
    #[validate(max_length(255))]
    about: String,
    #[serde(default = "default_true")]
    bind_as_destination: bool,
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    let payload = connections::list_connections(&actor).await?;
    json_response(payload, StatusCode::OK)
}

pub async fn store(actor: Authenticated<User>, Valid(form): Valid<CreateConnectionInput>) -> laravel::Result<Response> {
    let created = connections::create_connection(
        &actor,
        CreateTelegramConnectionDto {
            kind: form.kind,
            label: form.label,
            destination_kind: form.destination_kind,
            destination_chat_id: parse_opt_i64(form.destination_chat_id)?,
            destination_title: form.destination_title,
            quota_bytes: parse_opt_i64(form.quota_bytes)?,
            max_upload_bytes: parse_opt_i64(form.max_upload_bytes)?,
            is_default: form.is_default,
            proxy_ids: parse_proxy_ids(form.proxy_ids)?,
            proxy_failure_limit: form.proxy_failure_limit,
        },
    )
    .await?;
    json_response(created, StatusCode::CREATED)
}

pub async fn update(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateConnectionInput>,
) -> laravel::Result<Response> {
    let updated = connections::update_connection(
        &actor,
        parse_id(&id)?,
        UpdateTelegramConnectionDto {
            label: form.label,
            destination_kind: form.destination_kind,
            destination_chat_id: parse_opt_i64(form.destination_chat_id)?,
            destination_title: form.destination_title,
            quota_bytes: parse_patch_i64(form.quota_bytes)?,
            max_upload_bytes: parse_patch_i64(form.max_upload_bytes)?,
            is_default: form.is_default,
            shared_enabled: form.shared_enabled,
            proxy_ids: parse_proxy_ids(form.proxy_ids)?,
            proxy_failure_limit: form.proxy_failure_limit,
        },
    )
    .await?;
    json_response(updated, StatusCode::OK)
}

pub async fn disconnect(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<DisconnectConnectionInput>,
) -> laravel::Result<Response> {
    connections::disconnect_connection(&actor, parse_id(&id)?, &form.password).await?;
    json_response(serde_json::json!({ "disconnected": true }), StatusCode::OK)
}

pub async fn reconnect(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let item = connections::reconnect_connection(&actor, parse_id(&id)?).await?;
    json_response(item, StatusCode::OK)
}

#[laravel::query]
pub struct DeleteConnectionQuery {
    pub purge_synced_index: Option<bool>,
}

pub async fn destroy(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Query(query): Query<DeleteConnectionQuery>,
) -> laravel::Result<Response> {
    connections::delete_connection_with_options(&actor, parse_id(&id)?, query.purge_synced_index.unwrap_or(false))
        .await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn auth_phone(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<PhoneAuthInput>,
) -> laravel::Result<Response> {
    let step = connections::start_phone_auth(
        &actor,
        parse_id(&id)?,
        form.phone,
        form.confirmed_account_id.as_deref().map(parse_id).transpose()?,
    )
    .await?;
    json_response(step, StatusCode::OK)
}

pub async fn auth_code(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CodeAuthInput>,
) -> laravel::Result<Response> {
    let step = connections::submit_phone_code(&actor, parse_id(&id)?, form.challenge_id, form.code).await?;
    json_response(step, StatusCode::OK)
}

pub async fn auth_password(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<PasswordAuthInput>,
) -> laravel::Result<Response> {
    let step =
        connections::submit_2fa_password(&actor, parse_id(&id)?, form.challenge_id, form.password.into_bytes()).await?;
    json_response(step, StatusCode::OK)
}

pub async fn auth_bot(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<BotAuthInput>,
) -> laravel::Result<Response> {
    let step = connections::sign_in_bot(&actor, parse_id(&id)?, form.bot_token).await?;
    json_response(step, StatusCode::OK)
}

pub async fn auth_qr(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let step = connections::start_qr_auth(&actor, parse_id(&id)?).await?;
    json_response(step, StatusCode::OK)
}

pub async fn change_account(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<ChangeAccountInput>,
) -> laravel::Result<Response> {
    let step =
        connections::start_account_change(&actor, parse_id(&id)?, parse_id(&form.current_account_id)?, form.phone)
            .await?;
    json_response(step, StatusCode::OK)
}

pub async fn auth_qr_poll(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<PollQrInput>,
) -> laravel::Result<Response> {
    let step = connections::poll_qr_auth(&actor, parse_id(&id)?, form.challenge_id).await?;
    json_response(step, StatusCode::OK)
}

pub async fn auth_cancel(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CancelAuthInput>,
) -> laravel::Result<Response> {
    connections::cancel_auth(&actor, parse_id(&id)?, form.challenge_id).await?;
    json_response(serde_json::json!({ "cancelled": true }), StatusCode::OK)
}

pub async fn create_invite(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CreateInviteInput>,
) -> laravel::Result<Response> {
    let created = connections::create_invite(
        &actor,
        parse_id(&id)?,
        CreateInviteDto {
            invited_email: form.invited_email,
            quota_bytes: parse_opt_i64(form.quota_bytes)?,
        },
    )
    .await?;
    json_response(created, StatusCode::CREATED)
}

pub async fn accept_invite(
    actor: Authenticated<User>,
    Valid(form): Valid<AcceptInviteInput>,
) -> laravel::Result<Response> {
    let granted = connections::accept_invite(&actor, &form.invite_token).await?;
    json_response(granted, StatusCode::OK)
}

pub async fn revoke_invite(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    connections::revoke_invite(&actor, parse_id(&id)?).await?;
    json_response(serde_json::json!({ "revoked": true }), StatusCode::OK)
}

pub async fn grant_shared(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<GrantSharedInput>,
) -> laravel::Result<Response> {
    let grant = connections::grant_shared_access(
        &actor,
        parse_id(&id)?,
        &form.grantee_email,
        parse_opt_i64(form.quota_bytes)?,
    )
    .await?;
    json_response(grant, StatusCode::CREATED)
}

pub async fn revoke_grant(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    connections::revoke_grant(&actor, parse_id(&id)?).await?;
    json_response(serde_json::json!({ "revoked": true }), StatusCode::OK)
}

pub async fn reset_circuit(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let item = connections::reset_circuit(&actor, parse_id(&id)?).await?;
    json_response(item, StatusCode::OK)
}

pub async fn release_lock(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let item = connections::release_session_lock(&actor, parse_id(&id)?).await?;
    json_response(item, StatusCode::OK)
}

pub async fn create_destination(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CreateDestinationInput>,
) -> laravel::Result<Response> {
    let created = connections::create_destination(
        &actor,
        parse_id(&id)?,
        CreateTelegramDestinationDto {
            destination_kind: form.destination_kind,
            title: form.title,
            about: form.about,
            bind_as_destination: form.bind_as_destination,
        },
    )
    .await?;
    json_response(created, StatusCode::CREATED)
}

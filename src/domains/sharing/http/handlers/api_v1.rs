use crate::domains::protection::actions::devices as device_actions;
use crate::domains::sharing::actions::{
    encrypted_grants as grant_actions, links as link_actions, requests as request_actions,
    workspaces as workspace_actions,
};
use crate::domains::sharing::dto::encrypted_grants::{CreateEncryptedGrantInput, WrappedKeyEnvelope};
use crate::domains::sharing::dto::links::CreateShareLinkInput;
use crate::domains::sharing::dto::requests::CreateFileRequestInput;
use crate::http::middleware::require_api_scope;
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::{Deserialize, Serialize};

fn json_api(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    let id = raw
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    Ok(id)
}

#[derive(Deserialize)]
pub struct WorkspaceMemberPath {
    id: String,
    member_id: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiCreateShareLinkPayload {
    #[validate(required, max_length(16))]
    target_kind: String,
    #[validate(required, min_value(1))]
    target_id: i64,
    #[validate(required, max_length(16))]
    audience: String,
    recipient_user_id: Option<i64>,
    #[validate(max_length(72))]
    password: Option<String>,
    expires_in_seconds: Option<i64>,
    max_downloads: Option<i32>,
    allow_download: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiSaveSharedFilePayload {
    destination_directory_id: Option<i64>,
    #[validate(required, max_length(255))]
    copied_name: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiCreateFileRequestPayload {
    #[validate(required, max_length(120))]
    name: String,
    directory_id: Option<i64>,
    #[validate(max_length(72))]
    password: Option<String>,
    expires_in_seconds: Option<i64>,
    max_submissions: Option<i32>,
    max_total_bytes: Option<i64>,
}

#[laravel::input]
pub struct ApiWrappedKeyEnvelopePayload {
    #[validate(required)]
    version: u8,
    #[validate(required, max_length(32))]
    algorithm: String,
    #[allow(non_snake_case)]
    #[validate(required, max_length(1024))]
    wrappedKey: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiCreateEncryptedGrantPayload {
    #[validate(required, min_value(1))]
    file_id: i64,
    #[validate(required, min_value(1))]
    recipient_user_id: i64,
    #[validate(required, min_value(1))]
    recipient_device_id: i64,
    #[validate(required, max_length(64))]
    recipient_fingerprint: String,
    #[validate(required, max_length(128))]
    header_b64: String,
    #[validate(required)]
    wrapped_key_envelope: ApiWrappedKeyEnvelopePayload,
    expires_in_seconds: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiConsumeEncryptedGrantPayload {
    #[validate(required, max_length(64))]
    replay_nonce: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiCreateWorkspacePayload {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(max_length(500))]
    description: Option<String>,
    encrypted: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiInviteMemberPayload {
    #[validate(required, max_length(255))]
    email: String,
    #[validate(required, max_length(16))]
    role: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiUpdateMemberRolePayload {
    #[validate(required, max_length(16))]
    role: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiAttachFilePayload {
    #[validate(required, min_value(1))]
    file_id: i64,
}

#[laravel::input]
#[validate(anyone)]
pub struct ApiCommentPayload {
    file_id: Option<i64>,
    #[validate(required, max_length(4000))]
    body: String,
}

pub async fn incoming_shares(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let data = link_actions::list_incoming_shares(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn create_share_link(
    user: Authenticated<User>,
    form: ValidRequest<ApiCreateShareLinkPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "sharing:write")?;
    let created = link_actions::create_share_link(
        &user,
        CreateShareLinkInput {
            target_kind: input.target_kind,
            target_id: input.target_id,
            audience: input.audience,
            recipient_user_id: input.recipient_user_id,
            password: input.password,
            expires_in_seconds: input.expires_in_seconds,
            max_downloads: input.max_downloads,
            allow_download: input.allow_download.unwrap_or(true),
        },
    )
    .await?;
    json_api(created, StatusCode::CREATED)
}

pub async fn revoke_share_link(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:write")?;
    let revoked = link_actions::revoke_share_link(&user, parse_id(&id)?).await?;
    json_api(revoked, StatusCode::OK)
}

pub async fn save_shared_file(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiSaveSharedFilePayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "sharing:write")?;
    let saved = link_actions::save_shared_file_to_library(
        &user,
        parse_id(&id)?,
        input.destination_directory_id,
        &input.copied_name,
    )
    .await?;
    json_api(saved, StatusCode::CREATED)
}

pub async fn list_file_requests(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let data = request_actions::list_file_requests(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn create_file_request(
    user: Authenticated<User>,
    form: ValidRequest<ApiCreateFileRequestPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "sharing:write")?;
    let created = request_actions::create_file_request(
        &user,
        CreateFileRequestInput {
            name: input.name,
            directory_id: input.directory_id,
            password: input.password,
            expires_in_seconds: input.expires_in_seconds,
            max_submissions: input.max_submissions,
            max_total_bytes: input.max_total_bytes,
        },
    )
    .await?;
    json_api(created, StatusCode::CREATED)
}

pub async fn revoke_file_request(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:write")?;
    let revoked = request_actions::revoke_file_request(&user, parse_id(&id)?).await?;
    json_api(revoked, StatusCode::OK)
}

pub async fn list_request_submissions(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let data = request_actions::list_request_submissions(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn list_encrypted_grants(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let lists = grant_actions::list_encrypted_grants(&user).await?;
    json_api(lists, StatusCode::OK)
}

pub async fn create_encrypted_grant(
    user: Authenticated<User>,
    form: ValidRequest<ApiCreateEncryptedGrantPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "sharing:write")?;
    let grant = grant_actions::create_encrypted_grant(
        &user,
        CreateEncryptedGrantInput {
            file_id: input.file_id,
            recipient_user_id: input.recipient_user_id,
            recipient_device_id: input.recipient_device_id,
            recipient_fingerprint: input.recipient_fingerprint,
            header_b64: input.header_b64,
            wrapped_key_envelope: WrappedKeyEnvelope {
                version: input.wrapped_key_envelope.version,
                algorithm: input.wrapped_key_envelope.algorithm,
                wrapped_key: input.wrapped_key_envelope.wrappedKey,
            },
            expires_in_seconds: input.expires_in_seconds,
        },
    )
    .await?;
    json_api(grant, StatusCode::CREATED)
}

pub async fn consume_encrypted_grant(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiConsumeEncryptedGrantPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "sharing:write")?;
    let res = grant_actions::consume_encrypted_grant(&user, parse_id(&id)?, &input.replay_nonce).await?;
    json_api(res, StatusCode::OK)
}

pub async fn revoke_encrypted_grant(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:write")?;
    let revoked = grant_actions::revoke_encrypted_grant(&user, parse_id(&id)?).await?;
    json_api(revoked, StatusCode::OK)
}

pub async fn list_protection_devices(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let data = device_actions::list_devices(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn list_trusted_recipients(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "sharing:read")?;
    let data = device_actions::list_trusted_recipients(&user).await?;
    json_api(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn create_workspace(
    user: Authenticated<User>,
    form: ValidRequest<ApiCreateWorkspacePayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "workspaces:write")?;
    let ws = workspace_actions::create_workspace(
        &user,
        &input.name,
        input.description.as_deref(),
        input.encrypted.unwrap_or(false),
    )
    .await?;
    json_api(ws, StatusCode::CREATED)
}

pub async fn show_workspace(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "workspaces:read")?;
    let detail = workspace_actions::get_workspace(&user, parse_id(&id)?).await?;
    json_api(detail, StatusCode::OK)
}

pub async fn invite_workspace_member(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiInviteMemberPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "workspaces:write")?;
    let created = workspace_actions::invite_member(&user, parse_id(&id)?, &input.email, &input.role).await?;
    json_api(created, StatusCode::CREATED)
}

pub async fn accept_workspace_invitation(
    user: Authenticated<User>,
    Params(token): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "workspaces:write")?;
    let ws = workspace_actions::accept_invitation(&user, &token).await?;
    json_api(ws, StatusCode::OK)
}

pub async fn update_workspace_member(
    user: Authenticated<User>,
    Params(path): Params<WorkspaceMemberPath>,
    form: ValidRequest<ApiUpdateMemberRolePayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "workspaces:write")?;
    workspace_actions::update_member_role(&user, parse_id(&path.id)?, parse_id(&path.member_id)?, &input.role).await?;
    json_api(serde_json::json!({ "updated": true }), StatusCode::OK)
}

pub async fn remove_workspace_member(
    user: Authenticated<User>,
    Params(path): Params<WorkspaceMemberPath>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "workspaces:write")?;
    workspace_actions::remove_member(&user, parse_id(&path.id)?, parse_id(&path.member_id)?).await?;
    json_api(serde_json::json!({ "removed": true }), StatusCode::OK)
}

pub async fn attach_workspace_file(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiAttachFilePayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "workspaces:write")?;
    let item = workspace_actions::attach_workspace_file(&user, parse_id(&id)?, input.file_id).await?;
    json_api(item, StatusCode::CREATED)
}

pub async fn post_workspace_comment(
    user: Authenticated<User>,
    Params(id): Params<String>,
    form: ValidRequest<ApiCommentPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "workspaces:write")?;
    let comment = workspace_actions::post_comment(&user, parse_id(&id)?, input.file_id, &input.body).await?;
    json_api(comment, StatusCode::CREATED)
}

pub async fn mark_workspace_read(
    user: Authenticated<User>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "workspaces:write")?;
    let latest = workspace_actions::mark_workspace_read(&user, parse_id(&id)?).await?;
    json_api(serde_json::json!({ "last_read_activity_id": latest }), StatusCode::OK)
}

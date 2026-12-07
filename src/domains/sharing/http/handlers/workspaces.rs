use crate::domains::sharing::actions::workspaces as actions;
use crate::models::User;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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
pub struct WorkspaceInvitationPath {
    id: String,
    invitation_id: String,
}

#[derive(Deserialize)]
pub struct WorkspaceMemberPath {
    id: String,
    member_id: String,
}

#[derive(Deserialize)]
pub struct WorkspaceFilePath {
    id: String,
    file_id: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateWorkspacePayload {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(max_length(500))]
    description: Option<String>,
    encrypted: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct InviteMemberPayload {
    #[validate(required, max_length(255))]
    email: String,
    #[validate(required, max_length(16))]
    role: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMemberRolePayload {
    #[validate(required, max_length(16))]
    role: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AttachFilePayload {
    #[validate(required, min_value(1))]
    file_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EditFilePayload {
    #[validate(required, max_length(255))]
    display_name: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CommentPayload {
    file_id: Option<i64>,
    #[validate(required, max_length(4000))]
    body: String,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_workspaces(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateWorkspacePayload>,
) -> laravel::Result<Response> {
    let ws = actions::create_workspace(
        &user,
        &input.name,
        input.description.as_deref(),
        input.encrypted.unwrap_or(false),
    )
    .await?;
    json(ws, StatusCode::CREATED)
}

pub async fn show(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let detail = actions::get_workspace(&user, parse_id(&id)?).await?;
    json(detail, StatusCode::OK)
}

pub async fn invite(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<InviteMemberPayload>,
) -> laravel::Result<Response> {
    let created = actions::invite_member(&user, parse_id(&id)?, &input.email, &input.role).await?;
    json(created, StatusCode::CREATED)
}

pub async fn accept(user: Authenticated<User>, Params(token): Params<String>) -> laravel::Result<Response> {
    let ws = actions::accept_invitation(&user, &token).await?;
    json(ws, StatusCode::OK)
}

pub async fn destroy_invitation(
    user: Authenticated<User>,
    Params(path): Params<WorkspaceInvitationPath>,
) -> laravel::Result<Response> {
    actions::revoke_invitation(&user, parse_id(&path.id)?, parse_id(&path.invitation_id)?).await?;
    json(serde_json::json!({ "revoked": true }), StatusCode::OK)
}

pub async fn update_member(
    user: Authenticated<User>,
    Params(path): Params<WorkspaceMemberPath>,
    Valid(input): Valid<UpdateMemberRolePayload>,
) -> laravel::Result<Response> {
    actions::update_member_role(&user, parse_id(&path.id)?, parse_id(&path.member_id)?, &input.role).await?;
    json(serde_json::json!({ "updated": true }), StatusCode::OK)
}

pub async fn destroy_member(
    user: Authenticated<User>,
    Params(path): Params<WorkspaceMemberPath>,
) -> laravel::Result<Response> {
    actions::remove_member(&user, parse_id(&path.id)?, parse_id(&path.member_id)?).await?;
    json(serde_json::json!({ "removed": true }), StatusCode::OK)
}

pub async fn attach_file(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AttachFilePayload>,
) -> laravel::Result<Response> {
    let item = actions::attach_workspace_file(&user, parse_id(&id)?, input.file_id).await?;
    json(item, StatusCode::CREATED)
}

pub async fn edit_file(
    user: Authenticated<User>,
    Params(path): Params<WorkspaceFilePath>,
    Valid(input): Valid<EditFilePayload>,
) -> laravel::Result<Response> {
    let item = actions::edit_workspace_file(
        &user,
        parse_id(&path.id)?,
        parse_id(&path.file_id)?,
        &input.display_name,
    )
    .await?;
    json(item, StatusCode::OK)
}

pub async fn store_comment(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<CommentPayload>,
) -> laravel::Result<Response> {
    let comment = actions::post_comment(&user, parse_id(&id)?, input.file_id, &input.body).await?;
    json(comment, StatusCode::CREATED)
}

pub async fn mark_read(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let latest = actions::mark_workspace_read(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "last_read_activity_id": latest }), StatusCode::OK)
}

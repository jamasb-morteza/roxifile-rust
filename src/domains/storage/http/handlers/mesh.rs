use super::super::super::actions::mesh as actions;
use super::super::super::dto::mesh::{CreateSharedRootDto, DeviceHeartbeatDto, MeshRootCapacityReport};
use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePairingInput {
    #[validate(required, max_length(100))]
    label: String,
    #[validate(required, max_length(32))]
    platform: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct AgentPairInput {
    #[validate(required, max_length(128))]
    pairing_code: String,
    #[validate(max_length(100))]
    device_name: Option<String>,
    #[validate(max_length(32))]
    agent_version: Option<String>,
    #[validate(max_length(128))]
    iroh_node_id: Option<String>,
    #[validate(max_length(4096))]
    public_key_spki: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AgentHeartbeatInput {
    #[validate(required, max_length(24))]
    connection_type: String,
    #[validate(max_length(32))]
    agent_version: Option<String>,
    #[validate(max_length(128))]
    iroh_node_id: Option<String>,
    #[validate(max_length(255))]
    relay_url: Option<String>,
    #[serde(default)]
    roots: Vec<MeshRootCapacityReport>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateSharedRootInput {
    #[validate(required, max_length(100))]
    label: String,
    #[validate(required, max_length(24))]
    root_kind: String,
    #[validate(required, max_length(255))]
    relative_label_path: String,
    #[validate(max_length(255))]
    mount_identity: Option<String>,
    #[serde(default = "default_true")]
    allow_read: bool,
    #[serde(default)]
    allow_write: bool,
    #[serde(default)]
    allow_delete: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateRootGrantsInput {
    allow_read: bool,
    allow_write: bool,
    allow_delete: bool,
}

fn default_true() -> bool {
    true
}

pub async fn page(user: Authenticated<User>) -> laravel::Result<Page> {
    let network = actions::list_storage_network(&user).await?;
    Ok(inertia::render("StorageNetwork/Index", props! { "network" => network }))
}

pub async fn overview(user: Authenticated<User>) -> laravel::Result<Response> {
    let network = actions::list_storage_network(&user).await?;
    json_response(network, StatusCode::OK)
}

pub async fn create_pairing(
    user: Authenticated<User>,
    Valid(form): Valid<CreatePairingInput>,
) -> laravel::Result<Response> {
    let created = actions::create_pairing_code(&user, &form.label, &form.platform).await?;
    json_response(created, StatusCode::CREATED)
}

pub async fn rotate_device(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    let rotated = actions::rotate_device_token(&user, device_id).await?;
    json_response(rotated, StatusCode::OK)
}

pub async fn revoke_device(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    actions::revoke_device(&user, device_id).await?;
    json_response(serde_json::json!({ "revoked": true }), StatusCode::OK)
}

pub async fn create_root(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CreateSharedRootInput>,
) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    let root = actions::create_shared_root(
        &user,
        device_id,
        CreateSharedRootDto {
            label: form.label,
            root_kind: form.root_kind,
            relative_label_path: form.relative_label_path,
            mount_identity: form.mount_identity,
            allow_read: form.allow_read,
            allow_write: form.allow_write,
            allow_delete: form.allow_delete,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": root }), StatusCode::CREATED)
}

pub async fn update_root(
    user: Authenticated<User>,
    Params((id, root_id)): Params<(String, String)>,
    Valid(form): Valid<UpdateRootGrantsInput>,
) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    let parsed_root = parse_id(&root_id)?;
    let root = actions::update_shared_root_grants(
        &user,
        device_id,
        parsed_root,
        form.allow_read,
        form.allow_write,
        form.allow_delete,
    )
    .await?;
    json_response(serde_json::json!({ "data": root }), StatusCode::OK)
}

pub async fn delete_root(
    user: Authenticated<User>,
    Params((id, root_id)): Params<(String, String)>,
) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    let parsed_root = parse_id(&root_id)?;
    actions::delete_shared_root(&user, device_id, parsed_root).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn agent_pair(Valid(form): Valid<AgentPairInput>) -> laravel::Result<Response> {
    let paired = actions::complete_pairing(
        &form.pairing_code,
        form.device_name.as_deref(),
        form.agent_version.as_deref(),
        form.iroh_node_id.as_deref(),
        form.public_key_spki.as_deref(),
    )
    .await?;
    json_response(paired, StatusCode::CREATED)
}

pub async fn agent_heartbeat(form: ValidRequest<AgentHeartbeatInput>) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(form.request().header("authorization")).await?;
    let updated = actions::record_heartbeat(
        device,
        DeviceHeartbeatDto {
            connection_type: form.connection_type.clone(),
            agent_version: form.agent_version.clone(),
            iroh_node_id: form.iroh_node_id.clone(),
            relay_url: form.relay_url.clone(),
            roots: form.roots.clone(),
        },
    )
    .await?;
    json_response(serde_json::json!({ "device": updated }), StatusCode::OK)
}

pub async fn agent_manifest(request: Request) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(request.header("authorization")).await?;
    let manifest = actions::get_device_manifest(device).await?;
    json_response(serde_json::json!({ "device": manifest }), StatusCode::OK)
}

use super::super::super::actions::mesh as actions;
use super::super::super::dto::mesh::{
    CreateMeshClipboardDto, CreateMeshSignalDto, CreateMeshTransferDto, CreateSharedRootDto, DeviceHeartbeatDto,
    MeshRootCapacityReport, UpdateMeshTransferProgressDto, parse_http_byte_range,
};
use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

pub(super) fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

pub(super) fn parse_id(raw: &str) -> laravel::Result<i64> {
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
    pub control_session_proof: Option<String>,
    pub control_session_timestamp: Option<i64>,
    pub lan_public_key: Option<String>,
    pub lan_key_proof: Option<String>,
    pub lan_protocol_version: Option<i32>,
    qos_session: Option<String>,
    qos_sample: Option<crate::domains::storage::dto::mesh_qos::AgentQosSample>,
    quic_protocol_version: Option<i32>,
    #[validate(required, max_length(24))]
    connection_type: String,
    #[validate(max_length(32))]
    agent_version: Option<String>,
    #[validate(max_length(128))]
    iroh_node_id: Option<String>,
    #[validate(max_length(255))]
    relay_url: Option<String>,
    #[serde(default)]
    lan_addrs: Vec<String>,
    #[serde(default)]
    roots: Vec<MeshRootCapacityReport>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateMeshTransferInput {
    priority: Option<String>,
    source_device_id: i64,
    source_root_id: i64,
    #[validate(required, max_length(512))]
    source_path: String,
    dest_device_id: i64,
    dest_root_id: i64,
    #[validate(required, max_length(512))]
    dest_path: String,
    size_bytes: Option<i64>,
    #[validate(max_length(64))]
    expected_sha256: Option<String>,
    #[validate(max_length(24))]
    transport_mode: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateMeshTransferProgressInput {
    #[validate(required, max_length(24))]
    status: String,
    #[validate(max_length(24))]
    transport_mode: Option<String>,
    #[serde(default)]
    transferred_bytes: i64,
    size_bytes: Option<i64>,
    #[validate(max_length(64))]
    verified_sha256: Option<String>,
    #[validate(max_length(500))]
    error_message: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct CreateMeshSignalInput {
    to_device_id: Option<i64>,
    transfer_id: Option<i64>,
    #[validate(required, max_length(24))]
    signal_kind: String,
    payload: serde_json::Value,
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
#[validate(anyone)]
pub struct AgentCreateRootInput {
    #[validate(required, max_length(100))]
    label: String,
    #[validate(max_length(24))]
    root_kind: Option<String>,
    #[validate(required, max_length(255))]
    relative_label_path: String,
    #[validate(max_length(255))]
    mount_identity: Option<String>,
    #[serde(default = "default_true")]
    allow_read: bool,
    #[serde(default = "default_true")]
    allow_write: bool,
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

pub async fn page(user: Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let network = actions::list_storage_network(&user).await?;
    let origin = super::super::super::actions::clients::resolve_public_origin(&request.origin())
        .unwrap_or_else(|_| request.origin());
    let clients = super::super::super::actions::clients::build_client_catalog(&origin);
    Ok(inertia::render(
        "StorageNetwork/Index",
        props! { "network" => network, "clients" => clients },
    ))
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

pub async fn rotate_device(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<DeviceCredentialInput>,
) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    let rotated =
        crate::domains::storage::actions::mesh_device_lifecycle::rotate_device_token(&user, device_id, &form.password)
            .await?;
    json_response(rotated, StatusCode::OK)
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeviceCredentialInput {
    #[validate(required)]
    password: laravel::hash::Password,
}

pub async fn reenroll_device(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<DeviceCredentialInput>,
) -> laravel::Result<Response> {
    let pairing =
        crate::domains::storage::actions::mesh_device_lifecycle::reenroll_device(&user, parse_id(&id)?, &form.password)
            .await?;
    json_response(pairing, StatusCode::CREATED)
}

pub async fn revoke_device(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    crate::domains::storage::actions::mesh_device_lifecycle::revoke_device(&user, device_id).await?;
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

pub async fn agent_create_root(form: ValidRequest<AgentCreateRootInput>) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        false,
    )
    .await?;
    let root_kind = form
        .root_kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("directory")
        .to_owned();
    let root = actions::agent_create_shared_root(
        device,
        CreateSharedRootDto {
            label: form.label.clone(),
            root_kind,
            relative_label_path: form.relative_label_path.clone(),
            mount_identity: form.mount_identity.clone(),
            allow_read: form.allow_read,
            allow_write: form.allow_write,
            allow_delete: false,
        },
    )
    .await?;
    json_response(root, StatusCode::CREATED)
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
    let device = actions::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        true,
    )
    .await?;
    let updated = actions::record_heartbeat(
        device,
        DeviceHeartbeatDto {
            control_session_proof: form.control_session_proof.clone(),
            control_session_timestamp: form.control_session_timestamp,
            lan_protocol_version: form.lan_protocol_version,
            lan_public_key: form.lan_public_key.clone(),
            lan_key_proof: form.lan_key_proof.clone(),
            qos_session: form.qos_session.clone(),
            qos_sample: form.qos_sample.clone(),
            quic_protocol_version: form.quic_protocol_version,
            connection_type: form.connection_type.clone(),
            agent_version: form.agent_version.clone(),
            iroh_node_id: form.iroh_node_id.clone(),
            relay_url: form.relay_url.clone(),
            lan_addrs: form.lan_addrs.clone(),
            roots: form.roots.clone(),
        },
    )
    .await?;
    let mut response = serde_json::to_value(updated)?;
    if form.quic_protocol_version == Some(3) {
        let (policy, runtime) =
            crate::domains::storage::actions::mesh_qos::runtime(device, form.qos_session.as_deref()).await?;
        response["qos_policy"] = serde_json::json!({
            "revision": policy.revision, "upload_mib": policy.upload_mib,
            "download_mib": policy.download_mib, "free_reserve_mib": policy.free_reserve_mib, "adaptive_enabled": policy.adaptive_enabled, "fleet_mib": policy.fleet_mib
        });
        response["qos_runtime"] = runtime;
    }
    json_response(serde_json::json!({ "device": response }), StatusCode::OK)
}

pub async fn agent_identity(request: Request) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(request.header("authorization"), None, true).await?;
    json_response(
        serde_json::json!({"device_id":device.device_id.to_string()}),
        StatusCode::OK,
    )
}

pub async fn agent_manifest(request: Request) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        request.header("authorization"),
        request.header("x-roxifile-session"),
        false,
    )
    .await?;
    let manifest = actions::get_device_manifest(device).await?;
    json_response(serde_json::json!({ "device": manifest }), StatusCode::OK)
}

pub async fn list_transfers(user: Authenticated<User>) -> laravel::Result<Response> {
    let transfers = actions::list_mesh_transfers(&user).await?;
    json_response(serde_json::json!({ "data": transfers }), StatusCode::OK)
}

pub async fn create_transfer(
    user: Authenticated<User>,
    Valid(form): Valid<CreateMeshTransferInput>,
) -> laravel::Result<Response> {
    let created = actions::create_mesh_transfer(
        &user,
        CreateMeshTransferDto {
            priority: form.priority,
            source_device_id: form.source_device_id,
            source_root_id: form.source_root_id,
            source_path: form.source_path,
            dest_device_id: form.dest_device_id,
            dest_root_id: form.dest_root_id,
            dest_path: form.dest_path,
            size_bytes: form.size_bytes,
            expected_sha256: form.expected_sha256,
            transport_mode: form.transport_mode,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": created }), StatusCode::CREATED)
}

pub async fn cancel_transfer(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let transfer_id = parse_id(&id)?;
    let cancelled = actions::cancel_mesh_transfer(&user, transfer_id).await?;
    json_response(serde_json::json!({ "data": cancelled }), StatusCode::OK)
}

pub async fn agent_pending_transfers(request: Request) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        request.header("authorization"),
        request.header("x-roxifile-session"),
        false,
    )
    .await?;
    let transfers = actions::list_agent_pending_transfers(device).await?;
    json_response(serde_json::json!({ "data": transfers }), StatusCode::OK)
}

#[laravel::input]
#[validate(anyone)]
pub struct PublicationReceiptInput {
    root_id: i64,
    #[validate(required, max_length(255))]
    root_identity: String,
    #[validate(required, max_length(64))]
    ticket_fingerprint: String,
    size_bytes: i64,
    #[validate(required, max_length(64))]
    sha256: String,
}

pub async fn agent_publication_receipt(
    Params(id): Params<String>,
    form: ValidRequest<PublicationReceiptInput>,
) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        false,
    )
    .await?;
    crate::domains::storage::actions::mesh_receipts::reconcile(
        device,
        parse_id(&id)?,
        form.root_id,
        &form.root_identity,
        &form.ticket_fingerprint,
        form.size_bytes,
        &form.sha256,
    )
    .await?;
    json_response(serde_json::json!({"acknowledged": true}), StatusCode::OK)
}

pub async fn agent_transfer_progress(
    Params(id): Params<String>,
    form: ValidRequest<UpdateMeshTransferProgressInput>,
) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        false,
    )
    .await?;
    let transfer_id = parse_id(&id)?;
    let updated = actions::update_agent_transfer_progress(
        device,
        transfer_id,
        UpdateMeshTransferProgressDto {
            status: form.status.clone(),
            transport_mode: form.transport_mode.clone(),
            transferred_bytes: form.transferred_bytes,
            size_bytes: form.size_bytes,
            verified_sha256: form.verified_sha256.clone(),
            error_message: form.error_message.clone(),
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": updated }), StatusCode::OK)
}

pub async fn send_web_signal(
    user: Authenticated<User>,
    Valid(form): Valid<CreateMeshSignalInput>,
) -> laravel::Result<Response> {
    let signal = actions::create_web_signal(
        &user,
        CreateMeshSignalDto {
            to_device_id: form.to_device_id,
            transfer_id: form.transfer_id,
            signal_kind: form.signal_kind,
            payload: form.payload,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": signal }), StatusCode::CREATED)
}

pub async fn poll_web_signals(user: Authenticated<User>) -> laravel::Result<Response> {
    let signals = actions::poll_web_signals(&user).await?;
    json_response(serde_json::json!({ "data": signals }), StatusCode::OK)
}

pub async fn agent_send_signal(form: ValidRequest<CreateMeshSignalInput>) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        false,
    )
    .await?;
    let signal = actions::create_agent_signal(
        device,
        CreateMeshSignalDto {
            to_device_id: form.to_device_id,
            transfer_id: form.transfer_id,
            signal_kind: form.signal_kind.clone(),
            payload: form.payload.clone(),
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": signal }), StatusCode::CREATED)
}

pub async fn agent_poll_signals(request: Request) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        request.header("authorization"),
        request.header("x-roxifile-session"),
        false,
    )
    .await?;
    let signals = actions::poll_agent_signals(device).await?;
    json_response(serde_json::json!({ "data": signals }), StatusCode::OK)
}

#[laravel::input]
#[validate(anyone)]
pub struct CreateMeshClipboardInput {
    target_device_id: Option<i64>,
    #[validate(required, max_length(24))]
    content_kind: String,
    #[validate(required, max_length(65536))]
    body: String,
    ttl_seconds: Option<i64>,
}

#[laravel::query]
pub struct MeshStreamQuery {
    path: Option<String>,
}

/// Authorized browser HTTP Range gateway endpoint. Checks owner, device, root read grant,
/// confined relative path, and HTTP `Range` syntax; guides browsers to WebRTC/LAN P2P or
/// surfaces an actionable offline response instead of silently proxying arbitrary data.
pub async fn stream_root_file(
    user: Authenticated<User>,
    Params((id, root_id)): Params<(String, String)>,
    Query(query): Query<MeshStreamQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let device_id = parse_id(&id)?;
    let parsed_root = parse_id(&root_id)?;
    let target =
        actions::resolve_mesh_stream_target(&user, device_id, parsed_root, query.path.as_deref().unwrap_or("")).await?;
    let range = parse_http_byte_range(request.header("range"))?;

    json_response(
        serde_json::json!({
            "error": if target.online {
                "Direct WebRTC DataChannel or LAN agent stream recommended for zero-server-bandwidth playback."
            } else {
                "Target storage device or mounted root is currently offline."
            },
            "offline": !target.online,
            "requested_range": range.map(|(start, end)| serde_json::json!({ "start": start, "end": end })),
            "target": target,
        }),
        StatusCode::SERVICE_UNAVAILABLE,
    )
}

pub async fn list_clipboard(user: Authenticated<User>) -> laravel::Result<Response> {
    let items = actions::list_web_clipboard_items(&user).await?;
    json_response(serde_json::json!({ "data": items }), StatusCode::OK)
}

pub async fn create_clipboard(
    user: Authenticated<User>,
    Valid(form): Valid<CreateMeshClipboardInput>,
) -> laravel::Result<Response> {
    let item = actions::create_web_clipboard_item(
        &user,
        CreateMeshClipboardDto {
            target_device_id: form.target_device_id,
            content_kind: form.content_kind,
            body: form.body,
            ttl_seconds: form.ttl_seconds,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": item }), StatusCode::CREATED)
}

pub async fn delete_clipboard(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let item_id = parse_id(&id)?;
    actions::delete_web_clipboard_item(&user, item_id).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn agent_list_clipboard(request: Request) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        request.header("authorization"),
        request.header("x-roxifile-session"),
        false,
    )
    .await?;
    let items = actions::list_agent_clipboard_items(device).await?;
    json_response(serde_json::json!({ "data": items }), StatusCode::OK)
}

pub async fn agent_create_clipboard(form: ValidRequest<CreateMeshClipboardInput>) -> laravel::Result<Response> {
    let device = actions::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        false,
    )
    .await?;
    let item = actions::create_agent_clipboard_item(
        device,
        CreateMeshClipboardDto {
            target_device_id: form.target_device_id,
            content_kind: form.content_kind.clone(),
            body: form.body.clone(),
            ttl_seconds: form.ttl_seconds,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": item }), StatusCode::CREATED)
}

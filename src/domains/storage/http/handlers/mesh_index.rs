use crate::domains::storage::{
    actions::{mesh, mesh_index as actions},
    dto::mesh_index::{MeshIndexEntryInput, MeshIndexSearchQuery, SyncMeshIndexDto, UpsertMobileBackupPolicyDto},
};
use crate::models::User;
use laravel::{prelude::*, validation::ValidRequest};
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

#[laravel::query]
pub struct SearchMeshIndexQuery {
    #[validate(max_length(128))]
    q: Option<String>,
    device_id: Option<i64>,
    root_id: Option<i64>,
    #[validate(max_length(64))]
    mime_prefix: Option<String>,
    only_online: Option<bool>,
    limit: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AgentSyncIndexInput {
    root_id: i64,
    #[serde(default)]
    upserts: Vec<MeshIndexEntryInput>,
    #[serde(default)]
    deletes: Vec<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpsertMobileBackupInput {
    device_id: i64,
    source_root_id: i64,
    #[serde(default = "default_true")]
    enabled: bool,
    #[validate(required, max_length(16))]
    destination_kind: String,
    destination_telegram_session_id: Option<i64>,
    destination_s3_connection_id: Option<i64>,
    destination_mesh_device_id: Option<i64>,
    destination_mesh_root_id: Option<i64>,
    #[serde(default = "default_true")]
    wifi_only: bool,
    #[serde(default)]
    charging_only: bool,
    #[serde(default = "default_battery")]
    min_battery_percent: i16,
    #[serde(default)]
    include_videos: bool,
}

fn default_true() -> bool {
    true
}

fn default_battery() -> i16 {
    25
}

pub async fn search(user: Authenticated<User>, Query(q): Query<SearchMeshIndexQuery>) -> laravel::Result<Response> {
    let entries = actions::search_indexed_entries(
        &user,
        MeshIndexSearchQuery {
            q: q.q,
            device_id: q.device_id,
            root_id: q.root_id,
            mime_prefix: q.mime_prefix,
            only_online: q.only_online.unwrap_or(false),
            limit: q.limit.unwrap_or(50),
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": entries }), StatusCode::OK)
}

pub async fn list_mobile_backups(user: Authenticated<User>) -> laravel::Result<Response> {
    let items = actions::list_mobile_backup_policies(&user).await?;
    json_response(serde_json::json!({ "data": items }), StatusCode::OK)
}

pub async fn upsert_mobile_backup(
    user: Authenticated<User>,
    Valid(input): Valid<UpsertMobileBackupInput>,
) -> laravel::Result<Response> {
    let saved = actions::upsert_mobile_backup_policy(
        &user,
        UpsertMobileBackupPolicyDto {
            device_id: input.device_id,
            source_root_id: input.source_root_id,
            enabled: input.enabled,
            destination_kind: input.destination_kind,
            destination_telegram_session_id: input.destination_telegram_session_id,
            destination_s3_connection_id: input.destination_s3_connection_id,
            destination_mesh_device_id: input.destination_mesh_device_id,
            destination_mesh_root_id: input.destination_mesh_root_id,
            wifi_only: input.wifi_only,
            charging_only: input.charging_only,
            min_battery_percent: input.min_battery_percent,
            include_videos: input.include_videos,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": saved }), StatusCode::OK)
}

pub async fn delete_mobile_backup(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::delete_mobile_backup_policy(&user, parse_id(&id)?).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn agent_sync_index(form: ValidRequest<AgentSyncIndexInput>) -> laravel::Result<Response> {
    let device = mesh::authenticate_mesh_device(
        form.request().header("authorization"),
        form.request().header("x-roxifile-session"),
        false,
    )
    .await?;
    let report = actions::sync_agent_index(
        device,
        SyncMeshIndexDto {
            root_id: form.root_id,
            upserts: form.upserts.clone(),
            deletes: form.deletes.clone(),
        },
    )
    .await?;
    json_response(report, StatusCode::OK)
}

pub async fn agent_photo_backup_policy(req: Request) -> laravel::Result<Response> {
    let device =
        mesh::authenticate_mesh_device(req.header("authorization"), req.header("x-roxifile-session"), false).await?;
    let manifest = actions::agent_photo_backup_manifest(device).await?;
    json_response(manifest, StatusCode::OK)
}

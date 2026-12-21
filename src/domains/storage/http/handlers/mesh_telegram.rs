use super::mesh::{json_response, parse_id};
use crate::{
    config::SpoolStorage,
    domains::storage::{
        actions::{mesh::authenticate_mesh_device, mesh_telegram},
        dto::{cross_provider::DeviceChunk, mesh::AuthenticatedMeshDevice},
    },
};
use laravel::{config::Section, prelude::*, validation::ValidRequest};

#[laravel::input]
#[validate(anyone)]
pub struct TransferChunkInput {
    #[validate(required, max_length(36))]
    request_id: String,
    #[validate(required, max_length(255))]
    root_identity: String,
    #[validate(required, max_length(12))]
    action: String,
    offset: i64,
    size_bytes: Option<i64>,
    #[validate(max_length(64))]
    sha256: Option<String>,
    #[validate(max_length(699052))]
    data: Option<String>,
}

pub async fn index(request: Request) -> laravel::Result<Response> {
    let device = authenticate_mesh_device(
        request.header("authorization"),
        request.header("x-roxifile-session"),
        false,
    )
    .await?;
    let work = mesh_telegram::pending(device).await?;
    json_response(serde_json::json!({"data":work}), StatusCode::OK)
}

pub async fn store(
    Params(id): Params<String>,
    spool: Section<SpoolStorage>,
    form: ValidRequest<TransferChunkInput>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let device = *request
        .extension::<AuthenticatedMeshDevice>()
        .ok_or_else(|| laravel::abort(401))?;
    let ack = Box::pin(mesh_telegram::exchange(
        device,
        parse_id(&id)?,
        &spool,
        DeviceChunk {
            request_id: input.request_id,
            root_identity: input.root_identity,
            action: input.action,
            offset: input.offset,
            size_bytes: input.size_bytes,
            sha256: input.sha256,
            data: input.data,
        },
    ))
    .await?;
    json_response(ack, StatusCode::OK)
}

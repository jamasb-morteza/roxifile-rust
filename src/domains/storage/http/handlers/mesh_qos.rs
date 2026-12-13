use crate::domains::storage::{actions::mesh_qos, dto::mesh_qos::MeshQosPolicy};
use crate::models::User;
use laravel::{hash::Password, prelude::*};
use serde::Serialize;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMeshQos {
    revision: i64,
    global_limit: i64,
    account_limit: i64,
    direction_limit: i64,
    peer_limit: i64,
    free_reserve_mib: i64,
    upload_mib: Option<i64>,
    download_mib: Option<i64>,
    adaptive_enabled: Option<bool>,
    fleet_mib: Option<i64>,
    #[validate(required)]
    password: Password,
}

fn json_response(value: impl Serialize) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

pub async fn show(actor: Authenticated<User>) -> laravel::Result<Response> {
    json_response(mesh_qos::snapshot(&actor).await?)
}

pub async fn update(actor: Authenticated<User>, Valid(form): Valid<UpdateMeshQos>) -> laravel::Result<Response> {
    let requested = MeshQosPolicy {
        revision: form.revision,
        global_limit: form.global_limit,
        account_limit: form.account_limit,
        direction_limit: form.direction_limit,
        peer_limit: form.peer_limit,
        free_reserve_mib: form.free_reserve_mib,
        upload_mib: 0,
        download_mib: 0,
        adaptive_enabled: false,
        fleet_mib: 0,
    };
    json_response(
        mesh_qos::update(
            &actor,
            requested,
            &form.password,
            (form.upload_mib, form.download_mib),
            form.adaptive_enabled,
            form.fleet_mib,
        )
        .await?,
    )
}

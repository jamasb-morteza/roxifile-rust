use crate::domains::{identity, storage::dto::mesh::AuthenticatedMeshDevice};
use laravel::db;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::json;
use sha2::{Digest, Sha256};

pub(super) fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

pub(super) fn session_digest(header: Option<&str>) -> laravel::Result<Option<[u8; 32]>> {
    match header {
        None => Ok(None),
        Some(value) if super::mesh_lan_identity::decode::<32>(value).is_some() => Ok(Some(digest(value))),
        _ => Err(laravel::abort_with(401, "Invalid Mesh session credential.")),
    }
}

pub(super) fn validate_proof(
    device: &AuthenticatedMeshDevice,
    key: Option<&str>,
    proof: Option<&str>,
    timestamp: Option<i64>,
) -> laravel::Result<()> {
    let bad = || laravel::abort_with(422, "Invalid or expired Mesh session possession proof.");
    match (device.control_session_hash(), proof, timestamp) {
        (None, None, None) => Ok(()),
        (Some(session), Some(proof), Some(timestamp)) => {
            let now = laravel::now().timestamp().as_second();
            if now.abs_diff(timestamp) > 60 {
                return Err(bad());
            }
            let public = super::mesh_lan_identity::decode::<32>(key.ok_or_else(bad)?).ok_or_else(bad)?;
            let signature = super::mesh_lan_identity::decode::<64>(proof).ok_or_else(bad)?;
            let message = format!("roxifile/control-session/1:{}:{session}:{timestamp}", device.device_id);
            UnparsedPublicKey::new(&ED25519, public)
                .verify(message.as_bytes(), &signature)
                .map_err(|_| bad())
        }
        _ => Err(bad()),
    }
}

/// Called in the heartbeat transaction; row lock serializes two claiming processes.
pub(super) async fn claim(device: &AuthenticatedMeshDevice, lan_key: Option<&str>) -> laravel::Result<()> {
    let token = device.credential_hash();
    let id = device.device_id;
    let owner = device.user_id;
    let session = device.control_session_hash();
    let row=db::query!("SELECT d.control_session_required,d.control_session_hash,d.lan_public_key,
        COALESCE(d.control_session_expires_at>clock_timestamp(),false) AS active
        FROM mesh_devices d JOIN users u ON u.id=d.user_id
        WHERE d.id={id} AND d.user_id={owner} AND d.auth_token_hash={token} AND d.revoked_at IS NULL AND u.suspended_at IS NULL
        FOR UPDATE OF d").select_one().await?.ok_or_else(||laravel::abort_with(401,"Mesh credential retired."))?;
    let required = row.try_get::<bool>("control_session_required")?;
    let old_key: Option<String> = row.try_get("lan_public_key")?;
    let previous: Option<String> = row.try_get("control_session_hash")?;
    let active = row.try_get::<bool>("active")?;
    let production = !matches!(laravel::config().app.env.as_str(), "testing" | "local");
    if old_key.is_none() && lan_key.is_some() {
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "mesh_device_identity_enrolled",
            "Mesh device identity enrolled",
            json!({"device_id":id}),
        )
        .await?;
    }
    if session.is_none() {
        if required || (production && (lan_key.is_some() || old_key.is_some())) {
            return Err(laravel::abort_with(
                401,
                "Mesh session proof required; upgrade the agent.",
            ));
        }
        return Ok(());
    }
    if lan_key.is_none() || old_key.as_deref().is_some_and(|key| Some(key) != lan_key) {
        return Err(laravel::abort_with(409, "Mesh identity changed or unavailable."));
    }
    if active && previous != session {
        return Err(laravel::abort_with(409, "Another Mesh agent session is active."));
    }
    db::query!(
        "UPDATE mesh_devices SET control_session_required=true,control_session_hash={session},
        control_session_expires_at=clock_timestamp()+interval '120 seconds' WHERE id={id} AND user_id={owner}"
    )
    .update()
    .await?;
    if previous != session || !active {
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "mesh_device_session_claimed",
            "Mesh agent session claimed",
            json!({"device_id":id}),
        )
        .await?;
    }
    Ok(())
}

/// Only the holder of a live process credential may use normal agent endpoints.
pub(super) async fn authorize(device: &AuthenticatedMeshDevice, required: bool, pinned: bool) -> laravel::Result<()> {
    let token = device.credential_hash();
    let id = device.device_id;
    let owner = device.user_id;
    let session = device.control_session_hash();
    let production = !matches!(laravel::config().app.env.as_str(), "testing" | "local");
    if !required && !(pinned && production) && session.is_none() {
        return Ok(());
    }
    if session.is_none() {
        return Err(laravel::abort_with(401, "Mesh session required."));
    }
    let updated=db::query!("UPDATE mesh_devices d SET control_session_expires_at=clock_timestamp()+interval '120 seconds'
        WHERE d.id={id} AND d.user_id={owner} AND d.auth_token_hash={token} AND d.revoked_at IS NULL
        AND d.control_session_required AND d.control_session_hash={session} AND d.control_session_expires_at>clock_timestamp()
        AND EXISTS(SELECT 1 FROM users u WHERE u.id=d.user_id AND u.suspended_at IS NULL)").update().await?;
    if updated != 1 {
        return Err(laravel::abort_with(401, "Mesh session expired or replaced."));
    }
    Ok(())
}

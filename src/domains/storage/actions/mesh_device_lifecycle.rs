use super::mesh::{create_pairing_code, random_prefixed_hex};
use crate::domains::{
    identity,
    storage::dto::mesh::{CreatedMeshPairing, RotatedMeshDeviceToken, sha256_hex},
};
use crate::models::User;
use laravel::{db, hash::Password};
use serde_json::json;

async fn retire_transfers(owner: i64, device: i64) -> laravel::Result<()> {
    db::query!("UPDATE mesh_transfers SET status=CASE WHEN publication_authorized_at IS NULL THEN 'cancelled' ELSE 'failed' END,
        ticket_secret=NULL,completed_at=clock_timestamp(),updated_at=clock_timestamp(),
        error_message=CASE WHEN publication_authorized_at IS NULL THEN 'Device credentials retired.' ELSE 'Publication outcome unknown: reconciliation required.' END
        WHERE user_id={owner} AND (source_device_id={device} OR dest_device_id={device}) AND status IN ('pending','in_progress')").update().await?;
    // In-flight peer sessions cannot receive new signaling from this enrollment.
    db::query!("UPDATE mesh_signals SET consumed_at=clock_timestamp() WHERE user_id={owner} AND (from_device_id={device} OR to_device_id={device}) AND consumed_at IS NULL").update().await?;
    Ok(())
}

async fn confirm_password(user: &User, owner: i64, password: &Password) -> laravel::Result<()> {
    if !laravel::hash::check(password, &user.password).await {
        return Err(laravel::abort_with(403, "Current password required."));
    }
    let account = db::query!("SELECT password FROM users WHERE id={owner} AND suspended_at IS NULL FOR SHARE")
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(403, "Account unavailable."))?;
    if account.try_get::<String>("password")? != user.password.as_str() {
        return Err(laravel::abort_with(403, "Password changed; try again."));
    }
    Ok(())
}

pub(crate) async fn rotate_device_token(
    user: &User,
    device_id: i64,
    password: &Password,
) -> laravel::Result<RotatedMeshDeviceToken> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let token = random_prefixed_hex("rxm_", 32)?;
    let digest = sha256_hex(&token);
    db::transaction(async |_|{
        confirm_password(user,owner,password).await?;
        super::mesh_admission::lock_admission().await?;
        let row=db::query!("SELECT revoked_at IS NOT NULL AS revoked FROM mesh_devices WHERE id={device_id} AND user_id={owner} FOR UPDATE").select_one().await?
            .ok_or_else(||laravel::abort_with(404,"Mesh device unavailable."))?;
        if row.try_get::<bool>("revoked")? {return Err(laravel::abort_with(409,"Cannot rotate token for a revoked device."));}
        db::query!("UPDATE mesh_devices SET auth_token_hash={digest}, connection_type='offline', lan_addrs='[]'::jsonb,
            quic_protocol_version=0,lan_protocol_version=0,iroh_node_id=NULL,relay_url=NULL,qos_session=NULL,qos_sample=NULL,qos_sampled_at=NULL,control_session_hash=NULL,control_session_expires_at=NULL,updated_at=clock_timestamp()
            WHERE id={device_id} AND user_id={owner}").update().await?;
        retire_transfers(owner,device_id).await?;
        identity::record_audit_event(Some(owner),Some(owner),"mesh_device_token_rotated","Mesh device credential rotated",json!({"device_id":device_id})).await?;
        Ok(())
    }).await?;
    Ok(RotatedMeshDeviceToken {
        device_id: device_id.to_string(),
        auth_token: token,
    })
}

async fn retire(owner: i64, device_id: i64) -> laravel::Result<bool> {
    let changed=db::query!("UPDATE mesh_devices SET revoked_at=clock_timestamp(),connection_type='offline',lan_addrs='[]'::jsonb,
        quic_protocol_version=0,lan_protocol_version=0,iroh_node_id=NULL,relay_url=NULL,qos_session=NULL,qos_sample=NULL,qos_sampled_at=NULL,control_session_hash=NULL,control_session_expires_at=NULL,updated_at=clock_timestamp()
        WHERE id={device_id} AND user_id={owner} AND revoked_at IS NULL").update().await?;
    if changed == 0 {
        let exists = db::query!("SELECT EXISTS(SELECT 1 FROM mesh_devices WHERE id={device_id} AND user_id={owner})")
            .scalar::<bool>()
            .await?
            == Some(true);
        if !exists {
            return Err(laravel::abort_with(404, "Mesh device unavailable."));
        }
        return Ok(false);
    }
    retire_transfers(owner, device_id).await?;
    identity::record_audit_event(
        Some(owner),
        Some(owner),
        "mesh_device_revoked",
        "Mesh device revoked",
        json!({"device_id":device_id}),
    )
    .await?;
    Ok(true)
}

pub(crate) async fn revoke_device(user: &User, device_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    db::transaction(async |_| {
        super::mesh_admission::lock_admission().await?;
        retire(owner, device_id).await?;
        Ok(())
    })
    .await?;
    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(())
}

/// A lost/compromised key is never replaced in the old enrollment. Issue a new
/// one-time pairing code; the new device must receive its own explicit root grants.
pub(crate) async fn reenroll_device(
    user: &User,
    device_id: i64,
    password: &Password,
) -> laravel::Result<CreatedMeshPairing> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let pairing = db::transaction(async |_|{
        confirm_password(user,owner,password).await?;
        super::mesh_admission::lock_admission().await?;
        let row=db::query!("SELECT name,platform,revoked_at IS NOT NULL AS revoked FROM mesh_devices WHERE id={device_id} AND user_id={owner} FOR UPDATE")
            .select_one().await?.ok_or_else(||laravel::abort_with(404,"Mesh device unavailable."))?;
        if row.try_get::<bool>("revoked")? {return Err(laravel::abort_with(409,"Device already retired; create a new pairing."));}
        let label:String=row.try_get("name")?;
        let platform:String=row.try_get("platform")?;
        retire(owner,device_id).await?;
        let pairing=create_pairing_code(user,&label,&platform).await?;
        identity::record_audit_event(Some(owner),Some(owner),"mesh_device_reenrollment_issued","Mesh device replacement pairing issued",
            json!({"retired_device_id":device_id,"pairing_id":pairing.token.id})).await?;
        Ok(pairing)
    }).await?;
    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(pairing)
}

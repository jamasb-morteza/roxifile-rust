use crate::domains::storage::dto::mesh::{AuthenticatedMeshDevice, validate_optional_sha256};
use laravel::db;

pub(crate) async fn reconcile(
    device: AuthenticatedMeshDevice,
    transfer_id: i64,
    root_id: i64,
    root_identity: &str,
    ticket_fingerprint: &str,
    size: i64,
    sha256: &str,
) -> laravel::Result<()> {
    if transfer_id <= 0 || root_id <= 0 || size < 0 {
        return Err(laravel::abort_with(422, "Invalid publication receipt."));
    }
    let digest = validate_optional_sha256(Some(sha256))?
        .ok_or_else(|| laravel::abort_with(422, "Missing publication digest."))?;
    let fingerprint = validate_optional_sha256(Some(ticket_fingerprint))?
        .ok_or_else(|| laravel::abort_with(422, "Missing ticket fingerprint."))?;
    let owner = device.user_id;
    let dest = device.device_id;
    let credential = device.credential_hash();
    let session = device.control_session_hash();
    // This acknowledges a historical write, not a new transfer authorization.
    // The original fence, exact immutable reservation and destination credential
    // are required even after ticket retirement or source permission withdrawal.
    let changed = db::query!(
        "UPDATE mesh_transfers t
         SET status = 'completed', ticket_secret = NULL, error_message = NULL,
             completed_at = clock_timestamp(), updated_at = clock_timestamp()
         WHERE t.id = {transfer_id} AND t.user_id = {owner} AND t.dest_device_id = {dest}
           AND t.dest_root_id = {root_id} AND t.reserved_root_identity = {root_identity}
           AND (t.transport_mode = 'iroh_p2p' OR t.lan_scoped) AND t.publication_authorized_at IS NOT NULL
           AND t.status IN ('in_progress','failed')
           AND trim(t.ticket_hash) = {fingerprint}
           AND t.reserved_bytes = {size} AND t.size_bytes = {size} AND t.transferred_bytes = {size}
           AND trim(t.verified_sha256) = {digest}
           AND (t.expected_sha256 IS NULL OR trim(t.expected_sha256) = {digest})
           AND EXISTS(SELECT 1 FROM mesh_devices d JOIN users u ON u.id=d.user_id
               WHERE d.id={dest} AND d.user_id={owner} AND d.revoked_at IS NULL AND u.suspended_at IS NULL
               AND d.auth_token_hash={credential}
               AND ((NOT d.control_session_required AND {session}::text IS NULL) OR
                    (d.control_session_required AND d.control_session_hash={session} AND d.control_session_expires_at>clock_timestamp())))"
    )
    .update()
    .await?;
    if changed == 1 {
        return Ok(());
    }
    let replay = db::query!(
        "SELECT EXISTS(SELECT 1 FROM mesh_transfers t
         WHERE t.id = {transfer_id} AND t.user_id = {owner} AND t.dest_device_id = {dest}
           AND t.dest_root_id = {root_id} AND t.reserved_root_identity = {root_identity}
           AND (t.transport_mode = 'iroh_p2p' OR t.lan_scoped) AND t.publication_authorized_at IS NOT NULL
           AND t.status = 'completed' AND trim(t.ticket_hash) = {fingerprint}
           AND t.reserved_bytes = {size} AND t.size_bytes = {size} AND t.transferred_bytes = {size}
           AND trim(t.verified_sha256) = {digest}
           AND EXISTS(SELECT 1 FROM mesh_devices d JOIN users u ON u.id=d.user_id
               WHERE d.id={dest} AND d.user_id={owner} AND d.revoked_at IS NULL AND u.suspended_at IS NULL
               AND d.auth_token_hash={credential}
               AND ((NOT d.control_session_required AND {session}::text IS NULL) OR
                    (d.control_session_required AND d.control_session_hash={session} AND d.control_session_expires_at>clock_timestamp()))))"
    )
    .scalar::<bool>()
    .await?
        == Some(true);
    if !replay {
        return Err(laravel::abort_with(
            404,
            "Publication receipt unavailable for this device.",
        ));
    }
    Ok(())
}

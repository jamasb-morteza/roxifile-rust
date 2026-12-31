use crate::domains::identity;
use crate::domains::storage::dto::mesh::{
    AgentPendingTransfer, AuthenticatedMeshDevice, CompletedMeshPairing, CreateMeshClipboardDto, CreateMeshSignalDto,
    CreateMeshTransferDto, CreateSharedRootDto, CreatedMeshPairing, DeviceHeartbeatDto, MeshClipboardItemSummary,
    MeshDeviceSummary, MeshPairingTokenSummary, MeshSharedRootSummary, MeshSignalSummary, MeshStreamTarget,
    MeshTransferSummary, StorageNetworkOverview, StorageProviderDescriptor, UpdateMeshTransferProgressDto,
    parse_lan_addrs_json, sha256_hex, validate_clipboard_body, validate_clipboard_kind,
    validate_confined_relative_path, validate_confined_transfer_path, validate_connection_type, validate_label,
    validate_lan_addrs, validate_optional_sha256, validate_platform, validate_root_kind, validate_signal_kind,
    validate_transfer_status, validate_transport_mode,
};
use crate::domains::storage::quota;
use crate::models::User;
use laravel::db;

const PAIRING_TTL_SECONDS: i64 = 600;
pub(crate) const DEVICE_ONLINE_THRESHOLD_SECONDS: i64 = 120;
const TRANSFER_TICKET_TTL_SECONDS: i64 = 1800;
const TRANSFER_MAX_LIFETIME_SECONDS: i64 = 86400;
const SIGNAL_TTL_SECONDS: i64 = 180;

pub(super) fn random_prefixed_hex(prefix: &str, byte_len: usize) -> laravel::Result<String> {
    let mut bytes = vec![0u8; byte_len];
    getrandom::fill(&mut bytes).map_err(|_| laravel::abort_with(500, "Randomness unavailable."))?;
    let mut out = String::with_capacity(prefix.len() + byte_len * 2);
    out.push_str(prefix);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

fn clean_opt(raw: Option<&str>, max_len: usize) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .map(|s| s.chars().take(max_len).collect())
}

fn map_root(row: &laravel::db::Row) -> laravel::Result<MeshSharedRootSummary> {
    Ok(MeshSharedRootSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        device_id: row.try_get::<i64>("device_id")?.to_string(),
        label: row.try_get("label")?,
        root_kind: row.try_get("root_kind")?,
        mount_identity: row.try_get("mount_identity")?,
        relative_label_path: row.try_get("relative_label_path")?,
        allow_read: row.try_get("allow_read")?,
        allow_write: row.try_get("allow_write")?,
        allow_delete: row.try_get("allow_delete")?,
        total_bytes: row.try_get::<Option<i64>>("total_bytes")?.map(|v| v.to_string()),
        free_bytes: row.try_get::<Option<i64>>("free_bytes")?.map(|v| v.to_string()),
        available: row.try_get("available")?,
    })
}

async fn load_device_summary(device_id: i64, user_id: i64) -> laravel::Result<MeshDeviceSummary> {
    let row = db::query!(
        "SELECT id, name, platform, agent_version, iroh_node_id, relay_url, lan_addrs::text AS lan_addrs_json, connection_type,
                revoked_at IS NOT NULL AS revoked,
                floor(extract(epoch FROM last_seen_at))::bigint AS last_seen_unix,
                (revoked_at IS NULL
                 AND last_seen_at IS NOT NULL
                 AND last_seen_at >= clock_timestamp() - make_interval(secs => {DEVICE_ONLINE_THRESHOLD_SECONDS}::double precision)
                 AND connection_type <> 'offline') AS online
         FROM mesh_devices
         WHERE id = {device_id} AND user_id = {user_id}
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Mesh device unavailable."))?;

    let root_rows = db::query!(
        "SELECT id, device_id, label, root_kind, mount_identity, relative_label_path,
                allow_read, allow_write, allow_delete, total_bytes, free_bytes, available
         FROM mesh_shared_roots
         WHERE device_id = {device_id} AND user_id = {user_id}
         ORDER BY id ASC"
    )
    .select()
    .await?;

    let roots = root_rows.iter().map(map_root).collect::<laravel::Result<Vec<_>>>()?;
    let lan_addrs_json: String = row.try_get("lan_addrs_json")?;
    Ok(MeshDeviceSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        name: row.try_get("name")?,
        platform: row.try_get("platform")?,
        agent_version: row.try_get("agent_version")?,
        iroh_node_id: row.try_get("iroh_node_id")?,
        relay_url: row.try_get("relay_url")?,
        lan_addrs: parse_lan_addrs_json(&lan_addrs_json),
        connection_type: row.try_get("connection_type")?,
        online: row.try_get("online")?,
        revoked: row.try_get("revoked")?,
        last_seen_unix: row.try_get::<Option<i64>>("last_seen_unix")?.map(|ts| ts.to_string()),
        roots,
    })
}

pub(crate) async fn create_pairing_code(
    user: &User,
    label: &str,
    platform: &str,
) -> laravel::Result<CreatedMeshPairing> {
    let owner = identity::owner(user)?;
    let valid_label = validate_label(label, "device label")?;
    let valid_platform = validate_platform(platform)?;

    let pairing_code = random_prefixed_hex("rxp_", 16)?;
    let code_hash = sha256_hex(&pairing_code);

    let row = db::query!(
        "INSERT INTO mesh_pairing_tokens (user_id, label, platform, code_hash, expires_at)
         VALUES ({owner}, {valid_label}, {valid_platform}, {code_hash}, clock_timestamp() + make_interval(secs => {PAIRING_TTL_SECONDS}::double precision))
         RETURNING id, label, platform, floor(extract(epoch FROM expires_at))::bigint AS expires_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to create mesh pairing code."))?;

    Ok(CreatedMeshPairing {
        token: MeshPairingTokenSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            label: row.try_get("label")?,
            platform: row.try_get("platform")?,
            expires_at_unix: row.try_get::<i64>("expires_at_unix")?.to_string(),
        },
        pairing_code,
    })
}

pub(crate) async fn complete_pairing(
    pairing_code: &str,
    device_name: Option<&str>,
    agent_version: Option<&str>,
    iroh_node_id: Option<&str>,
    public_key_spki: Option<&str>,
) -> laravel::Result<CompletedMeshPairing> {
    let trimmed = pairing_code.trim();
    if !trimmed.starts_with("rxp_") || trimmed.len() > 128 {
        return Err(laravel::abort_with(403, "Invalid or expired pairing code."));
    }
    let code_hash = sha256_hex(trimmed);
    let clean_version = clean_opt(agent_version, 32);
    let clean_iroh = clean_opt(iroh_node_id, 128);
    let clean_spki = clean_opt(public_key_spki, 4096);
    let initial_connection = if clean_iroh.is_some() { "direct" } else { "offline" };

    let auth_token = random_prefixed_hex("rxm_", 32)?;
    let auth_token_hash = sha256_hex(&auth_token);

    let (device_id, owner_id) = db::transaction(async |_| {
        let Some(token_row) = db::query!(
            "SELECT t.id, t.user_id, t.label, t.platform, u.suspended_at IS NOT NULL AS suspended
             FROM mesh_pairing_tokens t
             JOIN users u ON u.id = t.user_id
             WHERE t.code_hash = {code_hash}
               AND t.consumed_at IS NULL
               AND t.expires_at > clock_timestamp()
             LIMIT 1
             FOR UPDATE OF t"
        )
        .select()
        .await?
        .into_iter()
        .next() else {
            return Err(laravel::abort_with(403, "Invalid or expired pairing code."));
        };

        if token_row.try_get::<bool>("suspended")? {
            return Err(laravel::abort_with(403, "Account is suspended."));
        }

        let token_id: i64 = token_row.try_get("id")?;
        let user_id: i64 = token_row.try_get("user_id")?;
        let default_label: String = token_row.try_get("label")?;
        let platform: String = token_row.try_get("platform")?;

        let final_name = match device_name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit) => validate_label(explicit, "device name")?,
            None => default_label,
        };

        db::query!("UPDATE mesh_pairing_tokens SET consumed_at = clock_timestamp() WHERE id = {token_id}")
            .update()
            .await?;

        let dev_id = db::query!(
            "INSERT INTO mesh_devices
             (user_id, name, platform, agent_version, iroh_node_id, connection_type, auth_token_hash, public_key_spki, last_seen_at)
             VALUES ({user_id}, {final_name}, {platform}, {clean_version}, {clean_iroh}, {initial_connection}, {auth_token_hash}, {clean_spki}, clock_timestamp())
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to register mesh device."))?;

        identity::record_audit_event(Some(user_id),Some(user_id),"mesh_device_paired","Mesh device paired",serde_json::json!({"device_id":dev_id})).await?;
        Ok((dev_id, user_id))
    })
    .await?;

    let device = load_device_summary(device_id, owner_id).await?;
    crate::observability::cache::invalidate_storage_capabilities(owner_id).await;
    Ok(CompletedMeshPairing { device, auth_token })
}

pub(crate) async fn authenticate_mesh_device(
    raw_auth_header: Option<&str>,
    session_header: Option<&str>,
    bootstrap: bool,
) -> laravel::Result<AuthenticatedMeshDevice> {
    let raw = raw_auth_header.unwrap_or("").trim();
    let Some(token) = raw.strip_prefix("Bearer ").map(str::trim) else {
        return Err(laravel::abort_with(401, "Missing mesh device bearer token."));
    };
    if !token.starts_with("rxm_") || token.len() > 128 {
        return Err(laravel::abort_with(401, "Invalid mesh device bearer token."));
    }
    let token_hash = sha256_hex(token);
    let Some(row) = db::query!(
        "SELECT d.id, d.user_id, u.suspended_at IS NOT NULL AS suspended, d.control_session_required, d.lan_public_key IS NOT NULL AS pinned
         FROM mesh_devices d
         JOIN users u ON u.id = d.user_id
         WHERE d.auth_token_hash = {token_hash}
           AND d.revoked_at IS NULL
         LIMIT 1"
    )
    .select()
    .await?
    .into_iter()
    .next() else {
        return Err(laravel::abort_with(401, "Revoked or unknown mesh device token."));
    };

    if row.try_get::<bool>("suspended")? {
        return Err(laravel::abort_with(403, "Account is suspended."));
    }

    let device = AuthenticatedMeshDevice {
        device_id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        credential_digest: super::mesh_control_session::digest(token),
        control_session_digest: super::mesh_control_session::session_digest(session_header)?,
    };
    if !bootstrap {
        super::mesh_control_session::authorize(
            &device,
            row.try_get("control_session_required")?,
            row.try_get("pinned")?,
        )
        .await?;
    }
    Ok(device)
}

pub(crate) async fn record_heartbeat(
    device: AuthenticatedMeshDevice,
    dto: DeviceHeartbeatDto,
) -> laravel::Result<MeshDeviceSummary> {
    let conn_type = validate_connection_type(&dto.connection_type)?;
    let clean_version = clean_opt(dto.agent_version.as_deref(), 32);
    let clean_iroh = clean_opt(dto.iroh_node_id.as_deref(), 128);
    let protocol = match dto.quic_protocol_version {
        None | Some(0) => 0,
        Some(3)
            if clean_iroh.as_ref().is_some_and(|id| {
                id.len() == 64 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }) =>
        {
            3
        }
        _ => return Err(laravel::abort_with(422, "Unsupported QUIC protocol capability.")),
    };
    let clean_relay = crate::domains::storage::dto::mesh::validate_relay_url(dto.relay_url.as_deref())?;
    if clean_relay.is_some()
        && clean_iroh
            .as_ref()
            .is_none_or(|key| key.len() != 64 || !key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    {
        return Err(laravel::abort_with(
            422,
            "A relay requires a valid QUIC endpoint identity.",
        ));
    }
    if clean_relay.is_some() {
        identity::require_feature_gate(
            device.user_id,
            roxifile_core::billing::GatedFeature::ManagedWanMeshRelay,
        )
        .await?;
    }
    let qos_session = match dto.qos_session.as_deref() {
        Some(s)
            if protocol == 3
                && s.len() == 64
                && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            Some(s)
        }
        Some(_) => return Err(laravel::abort_with(422, "Invalid Mesh QoS session.")),
        None => None,
    };
    let qos_sample = match dto.qos_sample.as_ref() {
        Some(sample) if protocol == 3 && sample.valid() => Some(serde_json::to_string(sample)?),
        Some(_) => return Err(laravel::abort_with(422, "Invalid Mesh QoS telemetry.")),
        None => None,
    };
    let (lan_protocol, lan_public_key) = super::mesh_lan_identity::validate(
        device.device_id,
        dto.lan_protocol_version,
        dto.lan_public_key.as_deref(),
        dto.lan_key_proof.as_deref(),
    )?;
    super::mesh_control_session::validate_proof(
        &device,
        lan_public_key.as_deref(),
        dto.control_session_proof.as_deref(),
        dto.control_session_timestamp,
    )?;
    let lan_addrs = validate_lan_addrs(&dto.lan_addrs)?;
    let lan_addrs_json = serde_json::to_string(&lan_addrs)?;

    db::transaction(async |_| {
        super::mesh_control_session::claim(&device,lan_public_key.as_deref()).await?;
        let updated = db::query!(
            "UPDATE mesh_devices
             SET connection_type = {conn_type},
                 agent_version = COALESCE({clean_version}, agent_version),
                 iroh_node_id = {clean_iroh},
                 quic_protocol_version = {protocol},
                 lan_protocol_version = {lan_protocol},
                 lan_public_key = COALESCE(lan_public_key,{lan_public_key}),
                 qos_session = {qos_session},
                 qos_sample = CASE WHEN {protocol} = 3 THEN COALESCE(CAST({qos_sample} AS jsonb), qos_sample) ELSE NULL END,
                 qos_sampled_at = CASE WHEN {protocol} <> 3 THEN NULL WHEN CAST({qos_sample} AS text) IS NOT NULL THEN clock_timestamp() ELSE qos_sampled_at END,
                 relay_url = {clean_relay},
                 lan_addrs = {lan_addrs_json}::jsonb,
                 last_seen_at = clock_timestamp(),
                 updated_at = clock_timestamp()
             WHERE id = {device.device_id} AND user_id = {device.user_id} AND revoked_at IS NULL
               AND ({lan_public_key}::text IS NULL OR lan_public_key IS NULL OR lan_public_key = {lan_public_key})
               AND ({lan_public_key}::text IS NULL OR NOT EXISTS(SELECT 1 FROM mesh_devices other WHERE other.lan_public_key={lan_public_key} AND other.id<>mesh_devices.id))"
        )
        .update()
        .await?;
        if updated == 0 {
            return Err(laravel::abort_with(409, "Mesh device identity changed or device unavailable; re-enrollment required."));
        }

        for report in dto.roots.iter().take(64) {
            if report.root_id <= 0 {
                continue;
            }
            let total_bytes = report.total_bytes.filter(|v| *v >= 0);
            let free_bytes = report.free_bytes.filter(|v| *v >= 0);
            let mount_id = clean_opt(report.mount_identity.as_deref(), 255);
            let fresh_capacity = report.available
                && mount_id.is_some()
                && total_bytes
                    .zip(free_bytes)
                    .is_some_and(|(total, free)| total > 0 && free <= total);
            db::query!(
                "UPDATE mesh_shared_roots
                 SET mount_identity = COALESCE({mount_id}, mount_identity),
                     total_bytes = COALESCE({total_bytes}, total_bytes),
                     free_bytes = COALESCE({free_bytes}, free_bytes),
                     available = {report.available},
                     capacity_reported_at = CASE WHEN {fresh_capacity} THEN clock_timestamp() ELSE NULL END,
                     last_synced_at = clock_timestamp(),
                     updated_at = clock_timestamp()
                 WHERE id = {report.root_id} AND device_id = {device.device_id} AND user_id = {device.user_id}"
            )
            .update()
            .await?;
        }
        Ok(())
    })
    .await?;

    load_device_summary(device.device_id, device.user_id).await
}

pub(crate) async fn get_device_manifest(device: AuthenticatedMeshDevice) -> laravel::Result<MeshDeviceSummary> {
    load_device_summary(device.device_id, device.user_id).await
}

pub(crate) async fn create_shared_root(
    user: &User,
    device_id: i64,
    dto: CreateSharedRootDto,
) -> laravel::Result<MeshSharedRootSummary> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let label = validate_label(&dto.label, "root label")?;
    let root_kind = validate_root_kind(&dto.root_kind)?;
    let rel_path = validate_confined_relative_path(&dto.relative_label_path)?;
    let mount_identity = clean_opt(dto.mount_identity.as_deref(), 255);

    let exists = db::query!(
        "SELECT EXISTS(SELECT 1 FROM mesh_devices WHERE id = {device_id} AND user_id = {owner} AND revoked_at IS NULL)"
    )
    .scalar::<bool>()
    .await?;
    if exists != Some(true) {
        return Err(laravel::abort_with(404, "Active mesh device unavailable."));
    }

    let row = db::query!(
        "INSERT INTO mesh_shared_roots
         (device_id, user_id, label, root_kind, mount_identity, relative_label_path, allow_read, allow_write, allow_delete)
         VALUES ({device_id}, {owner}, {label}, {root_kind}, {mount_identity}, {rel_path}, {dto.allow_read}, {dto.allow_write}, {dto.allow_delete})
         RETURNING id, device_id, label, root_kind, mount_identity, relative_label_path,
                   allow_read, allow_write, allow_delete, total_bytes, free_bytes, available"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to register shared root."))?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    map_root(&row)
}

const MAX_AGENT_ROOTS_PER_DEVICE: i64 = 16;

pub(crate) async fn agent_create_shared_root(
    device: AuthenticatedMeshDevice,
    dto: CreateSharedRootDto,
) -> laravel::Result<MeshSharedRootSummary> {
    let label = validate_label(&dto.label, "root label")?;
    let root_kind = validate_root_kind(&dto.root_kind)?;
    let rel_path = validate_confined_relative_path(&dto.relative_label_path)?;
    let mount_identity = clean_opt(dto.mount_identity.as_deref(), 255);
    if !dto.allow_read && !dto.allow_write {
        return Err(laravel::abort_with(
            422,
            "At least one of read or write access must be enabled.",
        ));
    }
    let allow_delete = false;
    let owner = device.user_id;
    let device_id = device.device_id;

    let (summary, created_now) = db::transaction(async |_| {
        let locked = db::query!(
            "SELECT id FROM mesh_devices WHERE id = {device_id} AND user_id = {owner} AND revoked_at IS NULL FOR UPDATE"
        )
        .scalar::<i64>()
        .await?;
        if locked.is_none() {
            return Err(laravel::abort_with(401, "Revoked or unknown mesh device."));
        }

        if let Some(existing) = db::query!(
            "SELECT id, device_id, label, root_kind, mount_identity, relative_label_path,
                    allow_read, allow_write, allow_delete, total_bytes, free_bytes, available
             FROM mesh_shared_roots
             WHERE device_id = {device_id} AND user_id = {owner} AND relative_label_path = {rel_path}
             ORDER BY id ASC
             LIMIT 1"
        )
        .select_one()
        .await?
        {
            return Ok((map_root(&existing)?, false));
        }

        let count = db::query!(
            "SELECT count(*) FROM mesh_shared_roots WHERE device_id = {device_id} AND user_id = {owner}"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if count >= MAX_AGENT_ROOTS_PER_DEVICE {
            return Err(laravel::abort_with(
                409,
                "Maximum number of shared roots reached for this device.",
            ));
        }

        let row = db::query!(
            "INSERT INTO mesh_shared_roots
             (device_id, user_id, label, root_kind, mount_identity, relative_label_path, allow_read, allow_write, allow_delete)
             VALUES ({device_id}, {owner}, {label}, {root_kind}, {mount_identity}, {rel_path}, {dto.allow_read}, {dto.allow_write}, {allow_delete})
             RETURNING id, device_id, label, root_kind, mount_identity, relative_label_path,
                       allow_read, allow_write, allow_delete, total_bytes, free_bytes, available"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to register shared root."))?;
        let root_id: i64 = row.try_get("id")?;
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "mesh_root_registered_by_agent",
            "Mesh shared root registered by agent",
            serde_json::json!({ "device_id": device_id, "root_id": root_id }),
        )
        .await?;
        Ok((map_root(&row)?, true))
    })
    .await?;

    if created_now {
        crate::observability::cache::invalidate_storage_capabilities(owner).await;
    }
    Ok(summary)
}

pub(crate) async fn update_shared_root_grants(
    user: &User,
    device_id: i64,
    root_id: i64,
    allow_read: bool,
    allow_write: bool,
    allow_delete: bool,
) -> laravel::Result<MeshSharedRootSummary> {
    let owner = identity::owner(user)?;
    if device_id <= 0 || root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let row = db::query!(
        "UPDATE mesh_shared_roots
         SET allow_read = {allow_read},
             allow_write = {allow_write},
             allow_delete = {allow_delete},
             updated_at = clock_timestamp()
         WHERE id = {root_id} AND device_id = {device_id} AND user_id = {owner}
         RETURNING id, device_id, label, root_kind, mount_identity, relative_label_path,
                   allow_read, allow_write, allow_delete, total_bytes, free_bytes, available"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Shared root unavailable."))?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    map_root(&row)
}

pub(crate) async fn delete_shared_root(user: &User, device_id: i64, root_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if device_id <= 0 || root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    db::transaction(async |_| {
        super::mesh_admission::lock_admission().await?;
        super::mesh_admission::ensure_root_not_reserved(owner, root_id).await?;
        let deleted = db::query!(
            "DELETE FROM mesh_shared_roots WHERE id = {root_id} AND device_id = {device_id} AND user_id = {owner}"
        )
        .delete()
        .await?;
        if deleted == 0 {
            return Err(laravel::abort_with(404, "Shared root unavailable."));
        }
        Ok(())
    })
    .await?;
    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(())
}

pub(crate) async fn list_storage_network(user: &User) -> laravel::Result<StorageNetworkOverview> {
    let owner = identity::owner(user)?;

    let device_ids: Vec<i64> = db::query!(
        "SELECT id FROM mesh_devices WHERE user_id = {owner} ORDER BY revoked_at IS NOT NULL ASC, id DESC LIMIT 50"
    )
    .select()
    .await?
    .into_iter()
    .map(|row| row.try_get("id"))
    .collect::<Result<Vec<_>, _>>()?;

    let mut devices = Vec::with_capacity(device_ids.len());
    for dev_id in device_ids {
        devices.push(load_device_summary(dev_id, owner).await?);
    }

    let pairing_rows = db::query!(
        "SELECT id, label, platform, floor(extract(epoch FROM expires_at))::bigint AS expires_at_unix
         FROM mesh_pairing_tokens
         WHERE user_id = {owner}
           AND consumed_at IS NULL
           AND expires_at > clock_timestamp()
         ORDER BY id DESC
         LIMIT 20"
    )
    .select()
    .await?;

    let active_pairings = pairing_rows
        .into_iter()
        .map(|row| {
            Ok(MeshPairingTokenSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                label: row.try_get("label")?,
                platform: row.try_get("platform")?,
                expires_at_unix: row.try_get::<i64>("expires_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let tg_drive_rows = db::query!(
        "SELECT d.id, d.label, d.destination_kind, d.destination_title, d.quota_bytes,
                (s.state = 'authorized' AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL) AS online,
                COALESCE((
                    SELECT SUM(t.total_bytes)::bigint
                    FROM telegram_upload_bindings b
                    JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
                    WHERE b.user_id = d.user_id
                      AND b.session_id = d.session_id
                      AND (
                          b.drive_id = d.id
                          OR (
                              b.drive_id IS NULL
                              AND b.destination = d.destination_kind
                              AND b.destination_chat_id IS NOT DISTINCT FROM d.destination_chat_id
                          )
                      )
                ), 0)::bigint AS used_bytes
         FROM telegram_drives d
         JOIN telegram_sessions s ON s.id = d.session_id AND s.user_id = d.user_id
         WHERE d.user_id = {owner}
           AND s.state <> 'invalidated'
           AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id)
         ORDER BY d.is_default DESC, d.id ASC
         LIMIT 200"
    )
    .select()
    .await?;

    let tg_usage = quota::usage(user).await?;

    let mut providers = if tg_drive_rows.is_empty() {
        let tg_authorized = db::query!(
            "SELECT EXISTS(SELECT 1 FROM telegram_sessions s WHERE user_id = {owner} AND state = 'authorized'
                AND invalid_session_at IS NULL AND authentication_required_at IS NULL AND dc_migration_required_at IS NULL
                AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id))"
        )
        .scalar::<bool>()
        .await?
            == Some(true);
        vec![StorageProviderDescriptor {
            id: "telegram:default".to_owned(),
            provider_kind: "telegram".to_owned(),
            name: "Telegram Cloud Storage".to_owned(),
            platform: "telegram".to_owned(),
            online: tg_authorized,
            connection_type: if tg_authorized {
                "mtproto".to_owned()
            } else {
                "offline".to_owned()
            },
            can_read: true,
            can_write: tg_authorized,
            can_delete: true,
            supports_range_read: true,
            supports_resumable_write: true,
            supports_direct_p2p: false,
            total_bytes: Some(tg_usage.limit_bytes),
            free_bytes: Some(tg_usage.remaining_bytes),
        }]
    } else {
        tg_drive_rows
            .iter()
            .map(|row| {
                let drive_id: i64 = row.try_get("id")?;
                let label: String = row.try_get("label")?;
                let dest_kind: String = row.try_get("destination_kind")?;
                let dest_title: Option<String> = row.try_get("destination_title")?;
                let drive_quota: Option<i64> = row.try_get("quota_bytes")?;
                let used_bytes: i64 = row.try_get("used_bytes")?;
                let online: bool = row.try_get("online")?;
                let display_name = match (label.trim(), dest_title.as_deref().map(str::trim)) {
                    ("", Some(title)) if !title.is_empty() => title.to_owned(),
                    ("", _) => match dest_kind.as_str() {
                        "channel" => format!("Telegram Channel #{drive_id}"),
                        "group" => format!("Telegram Group #{drive_id}"),
                        _ => "Saved Messages".to_owned(),
                    },
                    (name, Some(title)) if !title.is_empty() && name != title => format!("{name} · {title}"),
                    (name, _) => name.to_owned(),
                };
                let (total_bytes, free_bytes) = if let Some(limit) = drive_quota {
                    (
                        Some(limit.to_string()),
                        Some(limit.saturating_sub(used_bytes).to_string()),
                    )
                } else {
                    (
                        Some(tg_usage.limit_bytes.clone()),
                        Some(tg_usage.remaining_bytes.clone()),
                    )
                };
                Ok(StorageProviderDescriptor {
                    id: format!("telegram:drive:{drive_id}"),
                    provider_kind: "telegram".to_owned(),
                    name: display_name,
                    platform: "telegram".to_owned(),
                    online,
                    connection_type: if online {
                        "mtproto".to_owned()
                    } else {
                        "offline".to_owned()
                    },
                    can_read: true,
                    can_write: online,
                    can_delete: true,
                    supports_range_read: true,
                    supports_resumable_write: true,
                    supports_direct_p2p: false,
                    total_bytes,
                    free_bytes,
                })
            })
            .collect::<laravel::Result<Vec<_>>>()?
    };

    let managed_drive_rows = db::query!(
        "SELECT d.id, d.label, d.destination_kind, d.destination_title, d.state,
                (d.user_id = {owner}) AS is_owner,
                (d.user_id = {owner} OR g.role IN ('uploader', 'manager')) AS can_write_role,
                LEAST(d.quota_bytes, a.quota_mib * 1048576)::bigint AS limit_bytes,
                COALESCE((
                    SELECT SUM(q.total_bytes)::bigint
                    FROM storage_quota_charges q
                    JOIN managed_telegram_uploads u ON u.transfer_id = q.transfer_id
                    WHERE u.drive_id = d.id
                ), 0)::bigint AS used_bytes,
                (a.state = 'pairing' AND d.state = 'active' AND p.state = 'paired'
                 AND (
                     d.destination_kind = 'direct_user'
                     OR (d.destination_kind = 'channel' AND a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL)
                     OR (d.destination_kind = 'group' AND a.allow_group_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL)
                 )
                 AND adm.user_id IS NOT NULL AND adm_user.email_verified_at IS NOT NULL AND adm_user.suspended_at IS NULL
                 AND drive_owner.email_verified_at IS NOT NULL AND drive_owner.suspended_at IS NULL
                 AND s.kind = 'personal' AND NOT s.shared_enabled AND s.state = 'authorized' AND s.verified_home_dc IS NOT NULL
                 AND s.invalid_session_at IS NULL AND s.dc_migration_required_at IS NULL AND s.authentication_required_at IS NULL
                 AND EXISTS(SELECT 1 FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id)) AS online
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id = d.managed_account_id AND a.session_id = d.service_session_id
         JOIN managed_telegram_pairings p ON p.id = d.pairing_id
         JOIN telegram_sessions s ON s.id = a.session_id AND s.user_id = a.owner_user_id AND s.telegram_account_id = a.telegram_account_id
         JOIN users drive_owner ON drive_owner.id = d.user_id
         LEFT JOIN account_administrators adm ON adm.user_id = a.owner_user_id
         LEFT JOIN users adm_user ON adm_user.id = adm.user_id
         LEFT JOIN managed_telegram_group_grants g ON g.drive_id = d.id
              AND g.owner_user_id = d.user_id AND g.grantee_user_id = {owner} AND g.state = 'active'
         WHERE d.state IN ('active', 'permission_lost')
           AND (
               d.user_id = {owner}
               OR (
                   d.destination_kind = 'group' AND g.id IS NOT NULL
                   AND (g.scope = 'family' OR EXISTS(
                       SELECT 1 FROM sharing_workspace_members wm
                       WHERE wm.workspace_id = g.workspace_id AND wm.user_id = {owner}
                   ))
               )
           )
         ORDER BY is_owner DESC, (d.destination_kind = 'direct_user') DESC, d.id ASC
         LIMIT 50"
    )
    .select()
    .await?;

    let managed_uploads_enabled = crate::domains::telegram::actions::managed_uploads::enabled();
    for row in managed_drive_rows {
        let drive_id: i64 = row.try_get("id")?;
        let label: String = row.try_get("label")?;
        let dest_kind: String = row.try_get("destination_kind")?;
        let dest_title: Option<String> = row.try_get("destination_title")?;
        let is_owner: bool = row.try_get("is_owner")?;
        let can_write_role: bool = row.try_get("can_write_role")?;
        let limit_bytes: i64 = row.try_get("limit_bytes")?;
        let used_bytes: i64 = row.try_get("used_bytes")?;
        let online: bool = row.try_get("online")?;
        let display_name = match (dest_kind.as_str(), dest_title.as_deref().map(str::trim)) {
            ("channel" | "group", Some(title)) if !title.is_empty() && label.trim() != title => {
                format!("{label} · {title}")
            }
            _ => label,
        };
        providers.push(StorageProviderDescriptor {
            id: format!("telegram:managed:{drive_id}"),
            provider_kind: "telegram_managed".to_owned(),
            name: display_name,
            platform: "telegram".to_owned(),
            online,
            connection_type: if online {
                "managed_mtproto".to_owned()
            } else {
                "offline".to_owned()
            },
            can_read: online,
            can_write: online && managed_uploads_enabled && can_write_role,
            can_delete: is_owner,
            supports_range_read: true,
            supports_resumable_write: true,
            supports_direct_p2p: false,
            total_bytes: Some(limit_bytes.to_string()),
            free_bytes: Some(limit_bytes.saturating_sub(used_bytes).to_string()),
        });
    }

    for dev in devices.iter().filter(|d| !d.revoked) {
        for root in &dev.roots {
            providers.push(StorageProviderDescriptor {
                id: format!("mesh:{}:{}", dev.id, root.id),
                provider_kind: "mesh_device".to_owned(),
                name: format!("{} · {}", dev.name, root.label),
                platform: dev.platform.clone(),
                online: dev.online && root.available,
                connection_type: dev.connection_type.clone(),
                can_read: root.allow_read,
                can_write: root.allow_write,
                can_delete: root.allow_delete,
                supports_range_read: root.allow_read,
                supports_resumable_write: root.allow_write,
                supports_direct_p2p: dev.iroh_node_id.is_some() || !dev.lan_addrs.is_empty(),
                total_bytes: root.total_bytes.clone(),
                free_bytes: root.free_bytes.clone(),
            });
        }
    }

    let transfers = list_mesh_transfers_for_owner(owner).await?;
    let clipboard_items = list_clipboard_for(owner, None).await?;
    let s3_connections = super::s3::list_s3_for_owner(owner).await?;
    for s3 in s3_connections.iter().filter(|c| c.enabled) {
        providers.push(StorageProviderDescriptor {
            id: format!("s3:{}", s3.id),
            provider_kind: "s3_compatible".to_owned(),
            name: format!("{} ({})", s3.label, s3.bucket),
            platform: "s3".to_owned(),
            online: s3.last_probe_ok.unwrap_or(false),
            connection_type: "https_wss".to_owned(),
            can_read: true,
            can_write: true,
            can_delete: true,
            supports_range_read: true,
            supports_resumable_write: true,
            supports_direct_p2p: false,
            total_bytes: None,
            free_bytes: None,
        });
    }

    Ok(StorageNetworkOverview {
        providers,
        devices,
        active_pairings,
        transfers,
        clipboard_items,
        s3_connections,
    })
}

fn map_transfer_summary(row: &laravel::db::Row) -> laravel::Result<MeshTransferSummary> {
    Ok(MeshTransferSummary {
        priority: row.try_get("priority")?,
        id: row.try_get::<i64>("id")?.to_string(),
        source_device_id: row.try_get::<i64>("source_device_id")?.to_string(),
        source_device_name: row.try_get("source_device_name")?,
        source_root_id: row.try_get::<i64>("source_root_id")?.to_string(),
        source_path: row.try_get("source_path")?,
        dest_device_id: row.try_get::<i64>("dest_device_id")?.to_string(),
        dest_device_name: row.try_get("dest_device_name")?,
        dest_root_id: row.try_get::<i64>("dest_root_id")?.to_string(),
        dest_path: row.try_get("dest_path")?,
        size_bytes: row.try_get::<Option<i64>>("size_bytes")?.map(|v| v.to_string()),
        transferred_bytes: row.try_get::<i64>("transferred_bytes")?.to_string(),
        expected_sha256: row
            .try_get::<Option<String>>("expected_sha256")?
            .map(|s| s.trim().to_owned()),
        verified_sha256: row
            .try_get::<Option<String>>("verified_sha256")?
            .map(|s| s.trim().to_owned()),
        transport_mode: row.try_get("transport_mode")?,
        status: row.try_get("status")?,
        publication_authorized: row.try_get("publication_authorized")?,
        lan_scoped: row.try_get("lan_scoped")?,
        error_message: row.try_get("error_message")?,
        expires_at_unix: row.try_get::<i64>("expires_at_unix")?.to_string(),
        created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
        completed_at_unix: row
            .try_get::<Option<i64>>("completed_at_unix")?
            .map(|ts| ts.to_string()),
    })
}

async fn load_transfer_summary(transfer_id: i64, owner_id: i64) -> laravel::Result<MeshTransferSummary> {
    let row = db::query!(
        "SELECT t.id, t.source_device_id, sd.name AS source_device_name, t.source_root_id, t.source_path,
                t.dest_device_id, dd.name AS dest_device_name, t.dest_root_id, t.dest_path,
                t.size_bytes, t.transferred_bytes, t.expected_sha256, t.verified_sha256,
                t.transport_mode, t.lan_scoped, t.status, t.priority, t.error_message, t.publication_authorized_at IS NOT NULL AS publication_authorized,
                floor(extract(epoch FROM t.expires_at))::bigint AS expires_at_unix,
                floor(extract(epoch FROM t.created_at))::bigint AS created_at_unix,
                floor(extract(epoch FROM t.completed_at))::bigint AS completed_at_unix
         FROM mesh_transfers t
         JOIN mesh_devices sd ON sd.id = t.source_device_id
         JOIN mesh_devices dd ON dd.id = t.dest_device_id
         WHERE t.id = {transfer_id} AND t.user_id = {owner_id}
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Mesh transfer not found."))?;
    map_transfer_summary(&row)
}

/// Expired tickets are terminal even when neither device reconnects.
pub(crate) async fn expire_due_mesh_transfers(owner_id: Option<i64>) -> laravel::Result<()> {
    db::query!(
        "UPDATE mesh_transfers
         SET status = 'failed', ticket_secret = NULL,
             error_message = CASE WHEN publication_authorized_at IS NOT NULL THEN 'Publication outcome unknown: reconciliation required.' ELSE 'Transfer ticket expired.' END,
             completed_at = clock_timestamp(), updated_at = clock_timestamp()
         WHERE id IN (
             SELECT id FROM mesh_transfers
             WHERE status IN ('pending', 'in_progress') AND expires_at <= clock_timestamp()
               AND ({owner_id}::bigint IS NULL OR user_id = {owner_id})
             ORDER BY expires_at, id
             LIMIT 250 FOR UPDATE SKIP LOCKED
         ) AND status IN ('pending', 'in_progress')"
    )
    .update()
    .await?;
    Ok(())
}

async fn list_mesh_transfers_for_owner(owner_id: i64) -> laravel::Result<Vec<MeshTransferSummary>> {
    expire_due_mesh_transfers(Some(owner_id)).await?;
    let rows = db::query!(
        "SELECT t.id, t.source_device_id, sd.name AS source_device_name, t.source_root_id, t.source_path,
                t.dest_device_id, dd.name AS dest_device_name, t.dest_root_id, t.dest_path,
                t.size_bytes, t.transferred_bytes, t.expected_sha256, t.verified_sha256,
                t.transport_mode, t.lan_scoped, t.status, t.priority, t.error_message, t.publication_authorized_at IS NOT NULL AS publication_authorized,
                floor(extract(epoch FROM t.expires_at))::bigint AS expires_at_unix,
                floor(extract(epoch FROM t.created_at))::bigint AS created_at_unix,
                floor(extract(epoch FROM t.completed_at))::bigint AS completed_at_unix
         FROM mesh_transfers t
         JOIN mesh_devices sd ON sd.id = t.source_device_id
         JOIN mesh_devices dd ON dd.id = t.dest_device_id
         WHERE t.user_id = {owner_id}
         ORDER BY t.created_at DESC, t.id DESC
         LIMIT 30"
    )
    .select()
    .await?;

    rows.iter().map(map_transfer_summary).collect()
}

pub(crate) async fn list_mesh_transfers(user: &User) -> laravel::Result<Vec<MeshTransferSummary>> {
    let owner = identity::owner(user)?;
    list_mesh_transfers_for_owner(owner).await
}

pub(crate) async fn create_mesh_transfer(
    user: &User,
    dto: CreateMeshTransferDto,
) -> laravel::Result<MeshTransferSummary> {
    let owner = identity::owner(user)?;
    if dto.source_device_id <= 0 || dto.source_root_id <= 0 || dto.dest_device_id <= 0 || dto.dest_root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device or root identifier."));
    }
    if dto.source_device_id == dto.dest_device_id && dto.source_root_id == dto.dest_root_id {
        let s = validate_confined_transfer_path(&dto.source_path)?;
        let d = validate_confined_transfer_path(&dto.dest_path)?;
        if s == d {
            return Err(laravel::abort_with(
                422,
                "Source and destination path cannot be identical on the same root.",
            ));
        }
    }

    let source_path = validate_confined_transfer_path(&dto.source_path)?;
    let dest_path = validate_confined_transfer_path(&dto.dest_path)?;
    let size_bytes = match dto.size_bytes {
        Some(v) if v < 0 => return Err(laravel::abort_with(422, "Invalid transfer size.")),
        other => other,
    };
    let expected_sha256 = validate_optional_sha256(dto.expected_sha256.as_deref())?;
    let priority = dto.priority.as_deref().unwrap_or("normal");
    if !matches!(priority, "low" | "normal" | "high") {
        return Err(laravel::abort_with(422, "Invalid Mesh transfer priority."));
    }
    let requested_mode = dto.transport_mode.as_deref().map(str::trim).unwrap_or("lan_direct");
    let explicit_mode = if requested_mode.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(validate_transport_mode(requested_mode)?)
    };

    let src_row = db::query!(
        "SELECT r.allow_read, d.lan_protocol_version, d.lan_public_key,
                COALESCE(d.quic_protocol_version = 3 AND length(d.iroh_node_id) = 64 AND d.iroh_node_id ~ '^[0-9a-f]+$'
                    AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {DEVICE_ONLINE_THRESHOLD_SECONDS}::double precision)
                    AND d.connection_type <> 'offline'
                    AND jsonb_array_length(d.lan_addrs) > 0, false) AS direct_quic
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id
         WHERE r.id = {dto.source_root_id}
           AND r.device_id = {dto.source_device_id}
           AND r.user_id = {owner}
           AND d.user_id = {owner}
           AND d.revoked_at IS NULL
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Source device or shared root unavailable."))?;

    if !src_row.try_get::<bool>("allow_read")? {
        return Err(laravel::abort_with(
            403,
            "Source shared root does not grant read access.",
        ));
    }

    let dst_row = db::query!(
        "SELECT r.allow_write, d.platform, d.lan_protocol_version, d.lan_public_key,
                COALESCE(d.quic_protocol_version = 3 AND length(d.iroh_node_id) = 64 AND d.iroh_node_id ~ '^[0-9a-f]+$'
                    AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {DEVICE_ONLINE_THRESHOLD_SECONDS}::double precision)
                    AND d.connection_type <> 'offline'
                    AND jsonb_array_length(d.lan_addrs) > 0, false) AS direct_quic
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id
         WHERE r.id = {dto.dest_root_id}
           AND r.device_id = {dto.dest_device_id}
           AND r.user_id = {owner}
           AND d.user_id = {owner}
           AND d.revoked_at IS NULL
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Destination device or shared root unavailable."))?;

    if !dst_row.try_get::<bool>("allow_write")? {
        return Err(laravel::abort_with(
            403,
            "Destination shared root does not grant write access.",
        ));
    }

    // Resolve automatic mode exactly once, before issuing the ticket. An admitted
    // QUIC transfer cannot be downgraded by a progress request or failure.
    let both_quic = dto.source_device_id != dto.dest_device_id
        && src_row.try_get::<bool>("direct_quic")?
        && dst_row.try_get::<bool>("direct_quic")?;
    let transport_mode = match explicit_mode.as_deref() {
        Some("iroh_p2p") if !both_quic => {
            return Err(laravel::abort_with(
                409,
                "Both devices must be online with direct QUIC enabled.",
            ));
        }
        Some("webrtc" | "relay") => {
            return Err(laravel::abort_with(
                422,
                "This device-to-device transport is not available yet.",
            ));
        }
        Some(mode) => mode.to_owned(),
        None if both_quic => "iroh_p2p".to_owned(),
        None => "lan_direct".to_owned(),
    };
    if transport_mode == "iroh_p2p" {
        identity::require_feature_gate(owner, roxifile_core::billing::GatedFeature::ManagedWanMeshRelay).await?;
    }
    let dst_version = dst_row.try_get::<i32>("lan_protocol_version")?;
    let dst_platform = dst_row.try_get::<String>("platform")?;
    let dst_key = dst_row.try_get::<Option<String>>("lan_public_key")?;
    let src_key = src_row.try_get::<Option<String>>("lan_public_key")?;
    let lan_scoped = transport_mode == "lan_direct" && dst_platform == "linux" && matches!(dst_version, 1 | 2);
    let (lan_source_key, lan_dest_key) = if transport_mode == "lan_direct" && dst_platform == "linux" {
        if dst_version == 2 {
            match (src_row.try_get::<i32>("lan_protocol_version")?, src_key, dst_key) {
                (2, Some(src), Some(dst)) if src != dst => (Some(src), Some(dst)),
                _ => return Err(laravel::abort_with(409, "Both endpoints need enrolled LAN identities.")),
            }
        } else if dst_version == 1 && dst_key.is_none() && src_key.is_none() {
            (None, None)
        } else {
            return Err(laravel::abort_with(
                409,
                "Linux destination requires the enrolled LAN protocol; downgrade refused.",
            ));
        }
    } else {
        (None, None)
    };
    let ticket_secret = random_prefixed_hex("rxt_", 24)?;
    let ticket_hash = sha256_hex(&ticket_secret);

    let transfer_id = db::query!(
        "INSERT INTO mesh_transfers
         (user_id, source_device_id, source_root_id, source_path, dest_device_id, dest_root_id, dest_path,
          size_bytes, expected_sha256, ticket_secret, ticket_hash, transport_mode, lan_scoped, lan_source_key, lan_dest_key, priority, status, expires_at)
         VALUES ({owner}, {dto.source_device_id}, {dto.source_root_id}, {source_path},
                 {dto.dest_device_id}, {dto.dest_root_id}, {dest_path},
                 {size_bytes}, {expected_sha256}, {ticket_secret}, {ticket_hash}, {transport_mode}, {lan_scoped}, {lan_source_key}, {lan_dest_key}, {priority},
                 'pending', clock_timestamp() + make_interval(secs => {TRANSFER_TICKET_TTL_SECONDS}::double precision))
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to create mesh transfer."))?;

    load_transfer_summary(transfer_id, owner).await
}

pub(crate) async fn cancel_mesh_transfer(user: &User, transfer_id: i64) -> laravel::Result<MeshTransferSummary> {
    let owner = identity::owner(user)?;
    if transfer_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid transfer identifier."));
    }
    let updated = db::query!(
        "UPDATE mesh_transfers
         SET status = 'cancelled',
             ticket_secret = NULL,
             completed_at = clock_timestamp(),
             updated_at = clock_timestamp()
         WHERE id = {transfer_id}
           AND user_id = {owner}
           AND status IN ('pending', 'in_progress') AND expires_at > clock_timestamp() AND publication_authorized_at IS NULL"
    )
    .update()
    .await?;

    if updated == 0 {
        let existing = load_transfer_summary(transfer_id, owner).await?;
        if existing.publication_authorized {
            return Err(laravel::abort_with(
                409,
                "Publication has already been authorized; cancellation is no longer safe.",
            ));
        }
        if existing.status == "cancelled" {
            return Ok(existing);
        }
        return Err(laravel::abort_with(404, "Active mesh transfer not found."));
    }
    load_transfer_summary(transfer_id, owner).await
}

pub(crate) async fn list_agent_pending_transfers(
    device: AuthenticatedMeshDevice,
) -> laravel::Result<Vec<AgentPendingTransfer>> {
    let dev_id = device.device_id;
    let owner_id = device.user_id;
    let credential = device.credential_hash();
    let session = device.control_session_hash();
    expire_due_mesh_transfers(Some(owner_id)).await?;
    // Only the active source can extend its own live scoped transfer, never a cancelled/expired ticket.
    db::query!(
        "UPDATE mesh_transfers t
         SET expires_at = LEAST(t.created_at + make_interval(secs => {TRANSFER_MAX_LIFETIME_SECONDS}::double precision),
                               clock_timestamp() + make_interval(secs => {TRANSFER_TICKET_TTL_SECONDS}::double precision))
         WHERE t.user_id = {owner_id} AND t.source_device_id = {dev_id}
           AND EXISTS(SELECT 1 FROM mesh_devices caller JOIN users u ON u.id=caller.user_id
                 WHERE caller.id={dev_id} AND caller.user_id={owner_id} AND caller.revoked_at IS NULL AND u.suspended_at IS NULL
                 AND caller.auth_token_hash={credential}
                 AND ((NOT caller.control_session_required AND {session}::text IS NULL) OR
                    (caller.control_session_required AND caller.control_session_hash={session} AND caller.control_session_expires_at>clock_timestamp())))
           AND t.status = 'in_progress'
           AND t.reserved_bytes IS NOT NULL
           AND ((t.transport_mode = 'iroh_p2p'
                AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = t.source_device_id AND d.quic_protocol_version = 3)
                AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = t.dest_device_id AND d.quic_protocol_version = 3))
             OR (t.lan_scoped AND EXISTS (SELECT 1 FROM mesh_devices dd JOIN mesh_devices sd ON sd.id=t.source_device_id
                    WHERE dd.id=t.dest_device_id AND (
                    (t.lan_source_key IS NULL AND dd.lan_protocol_version=1 AND dd.lan_public_key IS NULL AND sd.lan_public_key IS NULL)
                    OR (t.lan_source_key IS NOT NULL AND dd.lan_protocol_version=2 AND sd.lan_protocol_version=2
                        AND dd.lan_public_key=t.lan_dest_key AND sd.lan_public_key=t.lan_source_key)))
                AND (SELECT fleet_mib FROM mesh_qos_policy WHERE id=1)=0))
           AND t.ticket_secret IS NOT NULL AND t.expires_at > clock_timestamp()
           AND t.expires_at < clock_timestamp() + interval '5 minutes'
           AND t.expires_at < t.created_at + make_interval(secs => {TRANSFER_MAX_LIFETIME_SECONDS}::double precision)
           AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = t.dest_device_id AND d.user_id = t.user_id AND d.revoked_at IS NULL AND d.last_seen_at > clock_timestamp() - interval '120 seconds'
              AND (NOT d.control_session_required OR d.control_session_expires_at>clock_timestamp()))
           AND EXISTS (SELECT 1 FROM mesh_shared_roots r WHERE r.id = t.source_root_id AND r.user_id = t.user_id AND r.device_id = t.source_device_id AND r.allow_read AND r.available)
           AND EXISTS (SELECT 1 FROM mesh_shared_roots r WHERE r.id = t.dest_root_id AND r.user_id = t.user_id AND r.device_id = t.dest_device_id AND r.allow_write AND r.available AND r.mount_identity = t.reserved_root_identity)"
    ).update().await?;
    let rows = db::query!(
        "WITH eligible AS (SELECT t.id, t.source_device_id, t.source_root_id, t.source_path,
                t.dest_device_id, t.dest_root_id, t.dest_path,
                t.size_bytes, t.transferred_bytes, t.expected_sha256,
                t.transport_mode, t.lan_scoped, t.lan_source_key, t.lan_dest_key, t.status, t.ticket_secret, t.priority,
                LEAST(2, CASE t.priority WHEN 'high' THEN 2 WHEN 'normal' THEN 1 ELSE 0 END + floor(GREATEST(0,extract(epoch FROM statement_timestamp() - t.created_at))/120)) AS effective_priority,
                floor(extract(epoch FROM t.expires_at))::bigint AS expires_at_unix,
                sd.lan_addrs::text AS source_lan_addrs, sd.iroh_node_id AS source_iroh_node_id, sd.relay_url AS source_relay_url,
                dd.lan_addrs::text AS dest_lan_addrs, dd.iroh_node_id AS dest_iroh_node_id, dd.relay_url AS dest_relay_url,
                t.created_at, t.reserved_bytes IS NOT NULL AS admitted,
                row_number() OVER (PARTITION BY (t.source_device_id = {dev_id})
                    ORDER BY CASE WHEN t.status = 'in_progress' OR t.reserved_bytes IS NOT NULL THEN 0 ELSE 1 END, LEAST(2, CASE t.priority WHEN 'high' THEN 2 WHEN 'normal' THEN 1 ELSE 0 END + floor(GREATEST(0,extract(epoch FROM statement_timestamp() - t.created_at))/120)) DESC, t.created_at, t.id) AS role_rank
         FROM mesh_transfers t
         JOIN mesh_devices sd ON sd.id = t.source_device_id
         JOIN mesh_devices dd ON dd.id = t.dest_device_id
         WHERE t.user_id = {owner_id}
           AND EXISTS(SELECT 1 FROM mesh_devices caller JOIN users u ON u.id=caller.user_id
                 WHERE caller.id={dev_id} AND caller.user_id={owner_id} AND caller.revoked_at IS NULL AND u.suspended_at IS NULL
                 AND caller.auth_token_hash={credential}
                 AND ((NOT caller.control_session_required AND {session}::text IS NULL) OR
                    (caller.control_session_required AND caller.control_session_hash={session} AND caller.control_session_expires_at>clock_timestamp())))
           AND t.status IN ('pending', 'in_progress')
           AND t.expires_at > clock_timestamp()
           AND t.ticket_secret IS NOT NULL
           AND sd.revoked_at IS NULL
           AND dd.revoked_at IS NULL
           AND (NOT sd.control_session_required OR sd.control_session_expires_at>clock_timestamp())
           AND (NOT dd.control_session_required OR dd.control_session_expires_at>clock_timestamp())
           AND (t.transport_mode <> 'lan_direct' OR t.lan_scoped OR dd.platform <> 'linux')
           AND (NOT t.lan_scoped OR (((t.lan_source_key IS NULL AND dd.lan_protocol_version=1 AND dd.lan_public_key IS NULL AND sd.lan_public_key IS NULL)
                     OR (t.lan_source_key IS NOT NULL AND dd.lan_protocol_version=2 AND sd.lan_protocol_version=2
                        AND dd.lan_public_key=t.lan_dest_key AND sd.lan_public_key=t.lan_source_key))
               AND (SELECT fleet_mib FROM mesh_qos_policy WHERE id=1)=0
               AND (t.source_device_id = {dev_id} OR (t.reserved_bytes IS NOT NULL AND EXISTS (
                   SELECT 1 FROM mesh_shared_roots r WHERE r.id=t.dest_root_id AND r.available
                     AND r.mount_identity=t.reserved_root_identity)))))
           AND (t.transport_mode <> 'iroh_p2p' OR (sd.quic_protocol_version = 3 AND dd.quic_protocol_version = 3
                AND ((SELECT fleet_mib FROM mesh_qos_policy WHERE id=1)=0 OR (
                    EXISTS(SELECT 1 FROM mesh_bandwidth_leases l WHERE l.device_id=sd.id AND l.outgoing AND l.session_id=sd.qos_session AND l.expires_at>clock_timestamp())
                    AND EXISTS(SELECT 1 FROM mesh_bandwidth_leases l WHERE l.device_id=dd.id AND NOT l.outgoing AND l.session_id=dd.qos_session AND l.expires_at>clock_timestamp())))

                AND (t.source_device_id = {dev_id} OR (t.reserved_bytes IS NOT NULL AND EXISTS (
                    SELECT 1 FROM mesh_shared_roots r WHERE r.id = t.dest_root_id AND r.available
                        AND r.mount_identity = t.reserved_root_identity)))))
           AND EXISTS (
               SELECT 1 FROM mesh_shared_roots sr
               WHERE sr.id = t.source_root_id AND sr.device_id = t.source_device_id
                 AND sr.user_id = t.user_id AND sr.allow_read
           )
           AND EXISTS (
               SELECT 1 FROM mesh_shared_roots dr
               WHERE dr.id = t.dest_root_id AND dr.device_id = t.dest_device_id
                 AND dr.user_id = t.user_id AND dr.allow_write
           )
           AND (t.source_device_id = {dev_id} OR t.dest_device_id = {dev_id})
         ) SELECT * FROM eligible WHERE role_rank <= 20
         ORDER BY CASE WHEN status = 'in_progress' OR admitted THEN 0 ELSE 1 END, effective_priority DESC, created_at, id"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let src_dev: i64 = row.try_get("source_device_id")?;
        let dst_dev: i64 = row.try_get("dest_device_id")?;
        let is_source = src_dev == dev_id;
        let peer_device_id = if is_source { dst_dev } else { src_dev };
        let peer_lan_json: String = if is_source {
            row.try_get("dest_lan_addrs")?
        } else {
            row.try_get("source_lan_addrs")?
        };
        let peer_iroh: Option<String> = if is_source {
            row.try_get("dest_iroh_node_id")?
        } else {
            row.try_get("source_iroh_node_id")?
        };
        let ticket: Option<String> = row.try_get("ticket_secret")?;
        let Some(transfer_ticket) = ticket else {
            continue;
        };

        let source_key: Option<String> = row.try_get("lan_source_key")?;
        let dest_key: Option<String> = row.try_get("lan_dest_key")?;
        out.push(AgentPendingTransfer {
            lan_authenticated: source_key.is_some() && dest_key.is_some(),
            local_lan_public_key: if is_source {
                source_key.clone()
            } else {
                dest_key.clone()
            },
            peer_lan_public_key: if is_source { dest_key } else { source_key },
            lan_scoped: row.try_get("lan_scoped")?,
            priority: row.try_get("priority")?,
            id: row.try_get::<i64>("id")?.to_string(),
            role: if is_source { "source" } else { "dest" }.to_owned(),
            source_device_id: src_dev.to_string(),
            source_root_id: row.try_get::<i64>("source_root_id")?.to_string(),
            source_path: row.try_get("source_path")?,
            dest_device_id: dst_dev.to_string(),
            dest_root_id: row.try_get::<i64>("dest_root_id")?.to_string(),
            dest_path: row.try_get("dest_path")?,
            peer_device_id: peer_device_id.to_string(),
            peer_lan_addrs: parse_lan_addrs_json(&peer_lan_json),
            peer_iroh_node_id: peer_iroh,
            peer_relay_url: if is_source {
                row.try_get("dest_relay_url")?
            } else {
                row.try_get("source_relay_url")?
            },
            size_bytes: row.try_get::<Option<i64>>("size_bytes")?.map(|v| v.to_string()),
            transferred_bytes: row.try_get::<i64>("transferred_bytes")?.to_string(),
            expected_sha256: row
                .try_get::<Option<String>>("expected_sha256")?
                .map(|s| s.trim().to_owned()),
            transport_mode: row.try_get("transport_mode")?,
            status: row.try_get("status")?,
            transfer_ticket,
            expires_at_unix: row.try_get::<i64>("expires_at_unix")?.to_string(),
        });
    }
    Ok(out)
}

pub(crate) async fn update_agent_transfer_progress(
    device: AuthenticatedMeshDevice,
    transfer_id: i64,
    dto: UpdateMeshTransferProgressDto,
) -> laravel::Result<MeshTransferSummary> {
    if transfer_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid transfer identifier."));
    }
    let publication_request = dto.status == "publishing";
    let next_status = if publication_request {
        "in_progress".to_owned()
    } else {
        validate_transfer_status(&dto.status)?
    };
    if dto.transferred_bytes < 0 {
        return Err(laravel::abort_with(422, "Transferred byte count cannot be negative."));
    }
    let size_bytes = match dto.size_bytes {
        Some(v) if v < 0 => return Err(laravel::abort_with(422, "Invalid file size.")),
        other => other,
    };
    let next_mode = match dto.transport_mode.as_deref() {
        Some(m) => Some(validate_transport_mode(m)?),
        None => None,
    };
    let verified_sha256 = validate_optional_sha256(dto.verified_sha256.as_deref())?;
    let error_message = clean_opt(dto.error_message.as_deref(), 500);
    let is_terminal = matches!(next_status.as_str(), "completed" | "failed" | "cancelled");

    let dev_id = device.device_id;
    let owner_id = device.user_id;
    let credential = device.credential_hash();
    let session = device.control_session_hash();

    let scoped_lan = db::query!("SELECT lan_scoped FROM mesh_transfers WHERE id={transfer_id} AND user_id={owner_id} AND (source_device_id={dev_id} OR dest_device_id={dev_id})").scalar::<bool>().await?.unwrap_or(false);
    let scoped_request =
        next_mode.as_deref() == Some("iroh_p2p") || (scoped_lan && next_mode.as_deref() == Some("lan_direct"));
    if next_status == "in_progress" && !publication_request && scoped_request {
        if dto.transferred_bytes != 0 || verified_sha256.is_some() {
            return Err(laravel::abort_with(
                422,
                "Scoped Mesh admission requires a source size, not a completion receipt.",
            ));
        }
        super::mesh_admission::admit(&device, transfer_id, size_bytes, next_mode.as_deref().unwrap()).await?;
        return load_transfer_summary(transfer_id, owner_id).await;
    }

    if publication_request {
        let Some(digest) = verified_sha256.as_deref() else {
            return Err(laravel::abort_with(422, "Publication requires a verified digest."));
        };
        let bytes = dto.transferred_bytes;
        if size_bytes != Some(bytes) || !scoped_request {
            return Err(laravel::abort_with(
                422,
                "Publication requires exact scoped Mesh file size.",
            ));
        }
        let updated = db::query!(
            "UPDATE mesh_transfers t
             SET publication_authorized_at = COALESCE(t.publication_authorized_at, clock_timestamp()),
                 status = 'in_progress', size_bytes = {bytes}, transferred_bytes = {bytes},
                 verified_sha256 = {digest}, error_message = NULL, updated_at = clock_timestamp()
             WHERE t.id = {transfer_id} AND t.user_id = {owner_id} AND t.dest_device_id = {dev_id}
               AND EXISTS(SELECT 1 FROM mesh_devices caller JOIN users u ON u.id=caller.user_id
                 WHERE caller.id={dev_id} AND caller.user_id={owner_id} AND caller.revoked_at IS NULL AND u.suspended_at IS NULL
                 AND caller.auth_token_hash={credential}
                 AND ((NOT caller.control_session_required AND {session}::text IS NULL) OR
                    (caller.control_session_required AND caller.control_session_hash={session} AND caller.control_session_expires_at>clock_timestamp())))
               AND t.transport_mode = {next_mode} AND t.status = 'in_progress'
               AND ((t.transport_mode = 'iroh_p2p'
                   AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = t.source_device_id AND d.quic_protocol_version = 3)
                   AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = t.dest_device_id AND d.quic_protocol_version = 3))
                 OR (t.lan_scoped AND EXISTS (SELECT 1 FROM mesh_devices dd JOIN mesh_devices sd ON sd.id=t.source_device_id
                    WHERE dd.id=t.dest_device_id AND (
                    (t.lan_source_key IS NULL AND dd.lan_protocol_version=1 AND dd.lan_public_key IS NULL AND sd.lan_public_key IS NULL)
                    OR (t.lan_source_key IS NOT NULL AND dd.lan_protocol_version=2 AND sd.lan_protocol_version=2
                        AND dd.lan_public_key=t.lan_dest_key AND sd.lan_public_key=t.lan_source_key)))
                   AND (SELECT fleet_mib FROM mesh_qos_policy WHERE id=1)=0))
               AND t.ticket_secret IS NOT NULL AND t.expires_at > clock_timestamp() + interval '30 seconds'
               AND t.reserved_bytes = {bytes}
               AND EXISTS (SELECT 1 FROM mesh_shared_roots r WHERE r.id = t.dest_root_id AND r.mount_identity = t.reserved_root_identity)
               AND (t.size_bytes IS NULL OR t.size_bytes = {bytes}) AND t.transferred_bytes <= {bytes}
               AND (t.expected_sha256 IS NULL OR trim(t.expected_sha256) = {digest})
               AND (t.publication_authorized_at IS NULL OR trim(t.verified_sha256) = {digest})
               AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = t.source_device_id AND d.user_id = t.user_id AND d.revoked_at IS NULL
                   AND (NOT d.control_session_required OR d.control_session_expires_at>clock_timestamp()))
               AND EXISTS (SELECT 1 FROM mesh_shared_roots r WHERE r.id = t.source_root_id AND r.user_id = t.user_id AND r.device_id = t.source_device_id AND r.allow_read AND r.available)
               AND EXISTS (SELECT 1 FROM mesh_shared_roots r WHERE r.id = t.dest_root_id AND r.user_id = t.user_id AND r.device_id = t.dest_device_id AND r.allow_write AND r.available)"
        ).update().await?;
        if updated == 0 {
            return Err(laravel::abort_with(409, "Publication authorization unavailable."));
        }
        return load_transfer_summary(transfer_id, owner_id).await;
    }

    // Only the destination can confirm a fenced, durably published QUIC file.
    // Retry of an identical completed receipt from either endpoint is harmless.
    let updated = db::query!(
            "UPDATE mesh_transfers
             SET status = {next_status},
                 transport_mode = COALESCE({next_mode}, transport_mode),
                 transferred_bytes = GREATEST(transferred_bytes, {dto.transferred_bytes}),
                 size_bytes = COALESCE({size_bytes}, size_bytes),
                 verified_sha256 = COALESCE({verified_sha256}, verified_sha256),
                 error_message = {error_message},
                 ticket_secret = CASE WHEN {is_terminal} THEN NULL ELSE ticket_secret END,
                 completed_at = CASE WHEN {is_terminal} THEN COALESCE(completed_at, clock_timestamp()) ELSE completed_at END,
                 updated_at = clock_timestamp()
             WHERE id = {transfer_id}
               AND user_id = {owner_id}
               AND status IN ('pending', 'in_progress') AND expires_at > clock_timestamp()
               AND (source_device_id = {dev_id} OR dest_device_id = {dev_id})
               AND EXISTS(SELECT 1 FROM mesh_devices caller JOIN users u ON u.id=caller.user_id
                 WHERE caller.id={dev_id} AND caller.user_id={owner_id} AND caller.revoked_at IS NULL AND u.suspended_at IS NULL
                 AND caller.auth_token_hash={credential}
                 AND ((NOT caller.control_session_required AND {session}::text IS NULL) OR
                    (caller.control_session_required AND caller.control_session_hash={session} AND caller.control_session_expires_at>clock_timestamp())))
               AND transport_mode = COALESCE({next_mode}, transport_mode)
               AND ((transport_mode <> 'iroh_p2p' AND NOT lan_scoped
                    AND (transport_mode <> 'lan_direct' OR (
                        source_device_id={dev_id}
                        AND EXISTS(SELECT 1 FROM mesh_devices d WHERE d.id=mesh_transfers.dest_device_id AND d.revoked_at IS NULL AND d.platform <> 'linux')
                        AND EXISTS(SELECT 1 FROM mesh_shared_roots r WHERE r.id=mesh_transfers.source_root_id AND r.allow_read)
                        AND EXISTS(SELECT 1 FROM mesh_shared_roots r WHERE r.id=mesh_transfers.dest_root_id AND r.allow_write)
                        AND ({size_bytes}::bigint IS NULL OR size_bytes IS NULL OR {size_bytes}=size_bytes)
                        AND (size_bytes IS NULL OR {dto.transferred_bytes}<=size_bytes)
                        AND ({next_status}<>'completed' OR ({verified_sha256}::text IS NOT NULL
                            AND (expected_sha256 IS NULL OR trim(expected_sha256)={verified_sha256})
                            AND (size_bytes IS NULL OR size_bytes={dto.transferred_bytes})
                            AND ({size_bytes}::bigint IS NULL OR {size_bytes}={dto.transferred_bytes})))
                    ))) OR (
                    reserved_bytes IS NOT NULL
                    AND (({next_status} = 'completed' AND dest_device_id = {dev_id} AND publication_authorized_at IS NOT NULL)
                     OR ({next_status} <> 'completed' AND source_device_id = {dev_id}
                         AND (publication_authorized_at IS NULL OR {next_status} = 'in_progress')))
                    AND expires_at > clock_timestamp()
                    AND ((transport_mode='iroh_p2p'
                        AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = mesh_transfers.source_device_id AND d.quic_protocol_version = 3)
                        AND EXISTS (SELECT 1 FROM mesh_devices d WHERE d.id = mesh_transfers.dest_device_id AND d.quic_protocol_version = 3))
                      OR (lan_scoped AND EXISTS (SELECT 1 FROM mesh_devices dd JOIN mesh_devices sd ON sd.id=mesh_transfers.source_device_id
                         WHERE dd.id=mesh_transfers.dest_device_id AND (
                            (mesh_transfers.lan_source_key IS NULL AND dd.lan_protocol_version=1 AND dd.lan_public_key IS NULL AND sd.lan_public_key IS NULL)
                            OR (mesh_transfers.lan_source_key IS NOT NULL AND dd.lan_protocol_version=2 AND sd.lan_protocol_version=2
                            AND dd.lan_public_key=mesh_transfers.lan_dest_key AND sd.lan_public_key=mesh_transfers.lan_source_key)))))
                    AND (publication_authorized_at IS NULL OR {verified_sha256}::text IS NULL OR trim(verified_sha256) = {verified_sha256})
                    AND ({size_bytes}::bigint IS NULL OR size_bytes IS NULL OR {size_bytes} = size_bytes)
                    AND (size_bytes IS NULL OR {dto.transferred_bytes} <= size_bytes)
                    AND ({size_bytes}::bigint IS NULL OR {dto.transferred_bytes} <= {size_bytes})
                    AND ({next_status} <> 'completed' OR transferred_bytes <= {dto.transferred_bytes})
                    AND EXISTS (
                        SELECT 1 FROM mesh_devices d
                        WHERE d.id = mesh_transfers.dest_device_id AND d.user_id = {owner_id}
                          AND d.revoked_at IS NULL
                    )
                    AND EXISTS (
                        SELECT 1 FROM mesh_shared_roots r
                        WHERE r.id = mesh_transfers.source_root_id AND r.user_id = {owner_id}
                          AND r.device_id = mesh_transfers.source_device_id AND r.allow_read
                    )
                    AND EXISTS (
                        SELECT 1 FROM mesh_shared_roots r
                        WHERE r.id = mesh_transfers.dest_root_id AND r.user_id = {owner_id}
                          AND r.device_id = mesh_transfers.dest_device_id AND r.allow_write
                    )
                    AND ({next_status} <> 'completed' OR (
                        {verified_sha256}::text IS NOT NULL
                        AND (expected_sha256 IS NULL OR trim(expected_sha256) = {verified_sha256})
                        AND (size_bytes IS NULL OR size_bytes = {dto.transferred_bytes})
                        AND ({size_bytes}::bigint IS NULL OR {size_bytes} = {dto.transferred_bytes})
                    ))
               ))"
        )
        .update()
        .await?;

    if updated == 0 {
        if next_status == "completed" && scoped_request {
            let bytes = dto.transferred_bytes;
            let same = db::query!(
                "SELECT EXISTS(SELECT 1 FROM mesh_transfers WHERE id = {transfer_id} AND user_id = {owner_id}
                   AND (source_device_id = {dev_id} OR dest_device_id = {dev_id})
                   AND EXISTS(SELECT 1 FROM mesh_devices caller JOIN users u ON u.id=caller.user_id
                 WHERE caller.id={dev_id} AND caller.user_id={owner_id} AND caller.revoked_at IS NULL AND u.suspended_at IS NULL
                 AND caller.auth_token_hash={credential}
                 AND ((NOT caller.control_session_required AND {session}::text IS NULL) OR
                    (caller.control_session_required AND caller.control_session_hash={session} AND caller.control_session_expires_at>clock_timestamp())))
                   AND transport_mode = {next_mode} AND (transport_mode = 'iroh_p2p' OR lan_scoped) AND status = 'completed'
                   AND publication_authorized_at IS NOT NULL AND size_bytes = {bytes}
                   AND transferred_bytes = {bytes} AND trim(verified_sha256) = {verified_sha256})"
            )
            .scalar::<bool>()
            .await?
                == Some(true);
            if same {
                return load_transfer_summary(transfer_id, owner_id).await;
            }
        }
        return Err(laravel::abort_with(
            404,
            "Active mesh transfer unavailable for this device.",
        ));
    }

    load_transfer_summary(transfer_id, owner_id).await
}

fn map_signal_summary(row: &laravel::db::Row) -> laravel::Result<MeshSignalSummary> {
    let payload_text: String = row.try_get("payload_text")?;
    let payload = serde_json::from_str(&payload_text).unwrap_or(serde_json::Value::Null);
    Ok(MeshSignalSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        from_device_id: row.try_get::<Option<i64>>("from_device_id")?.map(|v| v.to_string()),
        to_device_id: row.try_get::<Option<i64>>("to_device_id")?.map(|v| v.to_string()),
        transfer_id: row.try_get::<Option<i64>>("transfer_id")?.map(|v| v.to_string()),
        signal_kind: row.try_get("signal_kind")?,
        payload,
        expires_at_unix: row.try_get::<i64>("expires_at_unix")?.to_string(),
        created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
    })
}

async fn insert_mesh_signal_internal(
    owner_id: i64,
    from_device_id: Option<i64>,
    dto: CreateMeshSignalDto,
) -> laravel::Result<MeshSignalSummary> {
    let signal_kind = validate_signal_kind(&dto.signal_kind)?;
    if let Some(target_id) = dto.to_device_id {
        if target_id <= 0 {
            return Err(laravel::abort_with(422, "Invalid target device identifier."));
        }
        let target_ok = db::query!(
            "SELECT EXISTS(SELECT 1 FROM mesh_devices WHERE id = {target_id} AND user_id = {owner_id} AND revoked_at IS NULL)"
        )
        .scalar::<bool>()
        .await?
            == Some(true);
        if !target_ok {
            return Err(laravel::abort_with(404, "Target mesh device unavailable."));
        }
    }
    if let Some(tid) = dto.transfer_id {
        if tid <= 0 {
            return Err(laravel::abort_with(422, "Invalid transfer identifier."));
        }
        let transfer_ok =
            db::query!("SELECT EXISTS(SELECT 1 FROM mesh_transfers WHERE id = {tid} AND user_id = {owner_id})")
                .scalar::<bool>()
                .await?
                == Some(true);
        if !transfer_ok {
            return Err(laravel::abort_with(404, "Mesh transfer not found."));
        }
    }

    let payload_json = serde_json::to_string(&dto.payload)?;
    if payload_json.len() > 16384 {
        return Err(laravel::abort_with(422, "Signal payload exceeds 16 KiB limit."));
    }

    let row = db::query!(
        "INSERT INTO mesh_signals
         (user_id, from_device_id, to_device_id, transfer_id, signal_kind, payload, expires_at)
         VALUES ({owner_id}, {from_device_id}, {dto.to_device_id}, {dto.transfer_id}, {signal_kind},
                 {payload_json}::jsonb, clock_timestamp() + make_interval(secs => {SIGNAL_TTL_SECONDS}::double precision))
         RETURNING id, from_device_id, to_device_id, transfer_id, signal_kind, payload::text AS payload_text,
                   floor(extract(epoch FROM expires_at))::bigint AS expires_at_unix,
                   floor(extract(epoch FROM created_at))::bigint AS created_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to persist mesh signal."))?;

    map_signal_summary(&row)
}

pub(crate) async fn create_web_signal(user: &User, dto: CreateMeshSignalDto) -> laravel::Result<MeshSignalSummary> {
    let owner = identity::owner(user)?;
    insert_mesh_signal_internal(owner, None, dto).await
}

pub(crate) async fn create_agent_signal(
    device: AuthenticatedMeshDevice,
    dto: CreateMeshSignalDto,
) -> laravel::Result<MeshSignalSummary> {
    insert_mesh_signal_internal(device.user_id, Some(device.device_id), dto).await
}

async fn poll_signals_for(owner_id: i64, target_device_id: Option<i64>) -> laravel::Result<Vec<MeshSignalSummary>> {
    db::transaction(async |_| {
        let rows = db::query!(
            "SELECT id, from_device_id, to_device_id, transfer_id, signal_kind, payload::text AS payload_text,
                    floor(extract(epoch FROM expires_at))::bigint AS expires_at_unix,
                    floor(extract(epoch FROM created_at))::bigint AS created_at_unix
             FROM mesh_signals
             WHERE user_id = {owner_id}
               AND to_device_id IS NOT DISTINCT FROM {target_device_id}
               AND consumed_at IS NULL
               AND expires_at > clock_timestamp()
             ORDER BY id ASC
             LIMIT 32
             FOR UPDATE"
        )
        .select()
        .await?;

        for row in &rows {
            let sid: i64 = row.try_get("id")?;
            db::query!("UPDATE mesh_signals SET consumed_at = clock_timestamp() WHERE id = {sid}")
                .update()
                .await?;
        }
        rows.iter().map(map_signal_summary).collect()
    })
    .await
}

pub(crate) async fn poll_web_signals(user: &User) -> laravel::Result<Vec<MeshSignalSummary>> {
    let owner = identity::owner(user)?;
    poll_signals_for(owner, None).await
}

pub(crate) async fn poll_agent_signals(device: AuthenticatedMeshDevice) -> laravel::Result<Vec<MeshSignalSummary>> {
    poll_signals_for(device.user_id, Some(device.device_id)).await
}

pub(crate) async fn resolve_mesh_stream_target(
    user: &User,
    device_id: i64,
    root_id: i64,
    raw_path: &str,
) -> laravel::Result<MeshStreamTarget> {
    let owner = identity::owner(user)?;
    if device_id <= 0 || root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let confined_path = validate_confined_transfer_path(raw_path)?;

    let row = db::query!(
        "SELECT d.iroh_node_id, d.lan_addrs::text AS lan_addrs_json,
                r.allow_read, r.available,
                (d.revoked_at IS NULL
                 AND d.last_seen_at IS NOT NULL
                 AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {DEVICE_ONLINE_THRESHOLD_SECONDS}::double precision)
                 AND d.connection_type <> 'offline') AS online
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id
         WHERE r.id = {root_id}
           AND r.device_id = {device_id}
           AND r.user_id = {owner}
           AND d.user_id = {owner}
           AND d.revoked_at IS NULL
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Shared root unavailable."))?;

    if !row.try_get::<bool>("allow_read")? {
        return Err(laravel::abort_with(403, "Shared root does not allow read access."));
    }
    let online: bool = row.try_get("online")?;
    let available: bool = row.try_get("available")?;
    let lan_addrs = parse_lan_addrs_json(&row.try_get::<String>("lan_addrs_json")?);
    let iroh_node_id: Option<String> = row.try_get("iroh_node_id")?;

    Ok(MeshStreamTarget {
        device_id: device_id.to_string(),
        root_id: root_id.to_string(),
        confined_path,
        online: online && available,
        supports_webrtc: online && available,
        lan_addrs,
        iroh_node_id,
    })
}

async fn list_clipboard_for(
    owner_id: i64,
    agent_device_id: Option<i64>,
) -> laravel::Result<Vec<MeshClipboardItemSummary>> {
    let rows = db::query!(
        "SELECT c.id, c.source_device_id, sd.name AS source_device_name, c.target_device_id,
                c.content_kind, c.body,
                floor(extract(epoch FROM c.expires_at))::bigint AS expires_at_unix,
                floor(extract(epoch FROM c.created_at))::bigint AS created_at_unix
         FROM mesh_clipboard_items c
         LEFT JOIN mesh_devices sd ON sd.id = c.source_device_id
         WHERE c.user_id = {owner_id}
           AND c.expires_at > clock_timestamp()
           AND ({agent_device_id}::bigint IS NULL OR c.target_device_id IS NULL OR c.target_device_id = {agent_device_id}::bigint)
         ORDER BY c.id DESC
         LIMIT 20"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(MeshClipboardItemSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            source_device_id: row.try_get::<Option<i64>>("source_device_id")?.map(|v| v.to_string()),
            source_device_name: row.try_get("source_device_name")?,
            target_device_id: row.try_get::<Option<i64>>("target_device_id")?.map(|v| v.to_string()),
            content_kind: row.try_get("content_kind")?,
            body: row.try_get("body")?,
            expires_at_unix: row.try_get::<i64>("expires_at_unix")?.to_string(),
            created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
        });
    }
    Ok(out)
}

async fn create_clipboard_internal(
    owner_id: i64,
    source_device_id: Option<i64>,
    dto: CreateMeshClipboardDto,
) -> laravel::Result<MeshClipboardItemSummary> {
    let content_kind = validate_clipboard_kind(&dto.content_kind)?;
    let body = validate_clipboard_body(&dto.body)?;
    let ttl_secs = dto.ttl_seconds.unwrap_or(900).clamp(60, 86400);

    if let Some(target_id) = dto.target_device_id {
        if target_id <= 0 {
            return Err(laravel::abort_with(422, "Invalid target device identifier."));
        }
        let target_ok = db::query!(
            "SELECT EXISTS(SELECT 1 FROM mesh_devices WHERE id = {target_id} AND user_id = {owner_id} AND revoked_at IS NULL)"
        )
        .scalar::<bool>()
        .await?
            == Some(true);
        if !target_ok {
            return Err(laravel::abort_with(404, "Target mesh device unavailable."));
        }
    }

    let inserted_id = db::query!(
        "INSERT INTO mesh_clipboard_items (user_id, source_device_id, target_device_id, content_kind, body, expires_at)
         VALUES ({owner_id}, {source_device_id}, {dto.target_device_id}, {content_kind}, {body},
                 clock_timestamp() + make_interval(secs => {ttl_secs}::double precision))
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to save clipboard item."))?;

    let items = list_clipboard_for(owner_id, None).await?;
    items
        .into_iter()
        .find(|item| item.id == inserted_id.to_string())
        .ok_or_else(|| laravel::abort_with(500, "Clipboard item missing after insert."))
}

pub(crate) async fn list_web_clipboard_items(user: &User) -> laravel::Result<Vec<MeshClipboardItemSummary>> {
    let owner = identity::owner(user)?;
    list_clipboard_for(owner, None).await
}

pub(crate) async fn create_web_clipboard_item(
    user: &User,
    dto: CreateMeshClipboardDto,
) -> laravel::Result<MeshClipboardItemSummary> {
    let owner = identity::owner(user)?;
    create_clipboard_internal(owner, None, dto).await
}

pub(crate) async fn delete_web_clipboard_item(user: &User, item_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if item_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let deleted = db::query!("DELETE FROM mesh_clipboard_items WHERE id = {item_id} AND user_id = {owner}")
        .delete()
        .await?;
    if deleted == 0 {
        return Err(laravel::abort_with(404, "Clipboard item not found."));
    }
    Ok(())
}

pub(crate) async fn list_agent_clipboard_items(
    device: AuthenticatedMeshDevice,
) -> laravel::Result<Vec<MeshClipboardItemSummary>> {
    list_clipboard_for(device.user_id, Some(device.device_id)).await
}

pub(crate) async fn create_agent_clipboard_item(
    device: AuthenticatedMeshDevice,
    dto: CreateMeshClipboardDto,
) -> laravel::Result<MeshClipboardItemSummary> {
    create_clipboard_internal(device.user_id, Some(device.device_id), dto).await
}

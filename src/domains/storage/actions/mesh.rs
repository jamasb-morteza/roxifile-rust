use crate::domains::identity;
use crate::domains::storage::dto::mesh::{
    AgentPendingTransfer, AuthenticatedMeshDevice, CompletedMeshPairing, CreateMeshClipboardDto, CreateMeshSignalDto,
    CreateMeshTransferDto, CreateSharedRootDto, CreatedMeshPairing, DeviceHeartbeatDto, MeshClipboardItemSummary,
    MeshDeviceSummary, MeshPairingTokenSummary, MeshSharedRootSummary, MeshSignalSummary, MeshStreamTarget,
    MeshTransferSummary, RotatedMeshDeviceToken, StorageNetworkOverview, StorageProviderDescriptor,
    UpdateMeshTransferProgressDto, parse_lan_addrs_json, sha256_hex, validate_clipboard_body, validate_clipboard_kind,
    validate_confined_relative_path, validate_confined_transfer_path, validate_connection_type, validate_label,
    validate_lan_addrs, validate_optional_sha256, validate_platform, validate_root_kind, validate_signal_kind,
    validate_transfer_status, validate_transport_mode,
};
use crate::domains::storage::quota;
use crate::models::User;
use laravel::db;

const PAIRING_TTL_SECONDS: i64 = 600;
const DEVICE_ONLINE_THRESHOLD_SECONDS: i64 = 120;
const TRANSFER_TICKET_TTL_SECONDS: i64 = 1800;
const SIGNAL_TTL_SECONDS: i64 = 180;

fn random_prefixed_hex(prefix: &str, byte_len: usize) -> laravel::Result<String> {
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

fn map_root(row: &laravel::db::AnyRow) -> laravel::Result<MeshSharedRootSummary> {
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

        Ok((dev_id, user_id))
    })
    .await?;

    let device = load_device_summary(device_id, owner_id).await?;
    Ok(CompletedMeshPairing { device, auth_token })
}

pub(crate) async fn authenticate_mesh_device(
    raw_auth_header: Option<&str>,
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
        "SELECT d.id, d.user_id, u.suspended_at IS NOT NULL AS suspended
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

    Ok(AuthenticatedMeshDevice {
        device_id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
    })
}

pub(crate) async fn record_heartbeat(
    device: AuthenticatedMeshDevice,
    dto: DeviceHeartbeatDto,
) -> laravel::Result<MeshDeviceSummary> {
    let conn_type = validate_connection_type(&dto.connection_type)?;
    let clean_version = clean_opt(dto.agent_version.as_deref(), 32);
    let clean_iroh = clean_opt(dto.iroh_node_id.as_deref(), 128);
    let clean_relay = clean_opt(dto.relay_url.as_deref(), 255);
    let lan_addrs = validate_lan_addrs(&dto.lan_addrs)?;
    let lan_addrs_json = serde_json::to_string(&lan_addrs)?;

    db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE mesh_devices
             SET connection_type = {conn_type},
                 agent_version = COALESCE({clean_version}, agent_version),
                 iroh_node_id = COALESCE({clean_iroh}, iroh_node_id),
                 relay_url = COALESCE({clean_relay}, relay_url),
                 lan_addrs = {lan_addrs_json}::jsonb,
                 last_seen_at = clock_timestamp(),
                 updated_at = clock_timestamp()
             WHERE id = {device.device_id} AND user_id = {device.user_id} AND revoked_at IS NULL"
        )
        .update()
        .await?;
        if updated == 0 {
            return Err(laravel::abort_with(401, "Mesh device is revoked or unavailable."));
        }

        for report in dto.roots.iter().take(64) {
            if report.root_id <= 0 {
                continue;
            }
            let total_bytes = report.total_bytes.filter(|v| *v >= 0);
            let free_bytes = report.free_bytes.filter(|v| *v >= 0);
            let mount_id = clean_opt(report.mount_identity.as_deref(), 255);
            db::query!(
                "UPDATE mesh_shared_roots
                 SET mount_identity = COALESCE({mount_id}, mount_identity),
                     total_bytes = COALESCE({total_bytes}, total_bytes),
                     free_bytes = COALESCE({free_bytes}, free_bytes),
                     available = {report.available},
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

pub(crate) async fn rotate_device_token(user: &User, device_id: i64) -> laravel::Result<RotatedMeshDeviceToken> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let new_token = random_prefixed_hex("rxm_", 32)?;
    let new_hash = sha256_hex(&new_token);

    let row = db::query!(
        "SELECT revoked_at IS NOT NULL AS revoked
         FROM mesh_devices
         WHERE id = {device_id} AND user_id = {owner}
         LIMIT 1"
    )
    .select()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort_with(404, "Mesh device unavailable."))?;

    if row.try_get::<bool>("revoked")? {
        return Err(laravel::abort_with(409, "Cannot rotate token for a revoked device."));
    }

    db::query!(
        "UPDATE mesh_devices
         SET auth_token_hash = {new_hash}, updated_at = clock_timestamp()
         WHERE id = {device_id} AND user_id = {owner} AND revoked_at IS NULL"
    )
    .update()
    .await?;

    Ok(RotatedMeshDeviceToken {
        device_id: device_id.to_string(),
        auth_token: new_token,
    })
}

pub(crate) async fn revoke_device(user: &User, device_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let updated = db::query!(
        "UPDATE mesh_devices
         SET revoked_at = COALESCE(revoked_at, clock_timestamp()),
             connection_type = 'offline',
             updated_at = clock_timestamp()
         WHERE id = {device_id} AND user_id = {owner}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort_with(404, "Mesh device unavailable."));
    }
    Ok(())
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

    map_root(&row)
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

    map_root(&row)
}

pub(crate) async fn delete_shared_root(user: &User, device_id: i64, root_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if device_id <= 0 || root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let deleted = db::query!(
        "DELETE FROM mesh_shared_roots WHERE id = {root_id} AND device_id = {device_id} AND user_id = {owner}"
    )
    .delete()
    .await?;
    if deleted == 0 {
        return Err(laravel::abort_with(404, "Shared root unavailable."));
    }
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

    let tg_authorized = db::query!(
        "SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE user_id = {owner} AND state = 'authorized' AND invalid_session_at IS NULL)"
    )
    .scalar::<bool>()
    .await?
        == Some(true);
    let tg_usage = quota::usage(user).await?;

    let mut providers = vec![StorageProviderDescriptor {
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
    }];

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

fn map_transfer_summary(row: &laravel::db::AnyRow) -> laravel::Result<MeshTransferSummary> {
    Ok(MeshTransferSummary {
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
                t.transport_mode, t.status, t.error_message,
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

async fn list_mesh_transfers_for_owner(owner_id: i64) -> laravel::Result<Vec<MeshTransferSummary>> {
    let rows = db::query!(
        "SELECT t.id, t.source_device_id, sd.name AS source_device_name, t.source_root_id, t.source_path,
                t.dest_device_id, dd.name AS dest_device_name, t.dest_root_id, t.dest_path,
                t.size_bytes, t.transferred_bytes, t.expected_sha256, t.verified_sha256,
                t.transport_mode, t.status, t.error_message,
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
    let transport_mode = match dto.transport_mode.as_deref() {
        Some(mode) => validate_transport_mode(mode)?,
        None => "lan_direct".to_owned(),
    };

    let src_row = db::query!(
        "SELECT r.allow_read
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
        "SELECT r.allow_write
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

    let ticket_secret = random_prefixed_hex("rxt_", 24)?;
    let ticket_hash = sha256_hex(&ticket_secret);

    let transfer_id = db::query!(
        "INSERT INTO mesh_transfers
         (user_id, source_device_id, source_root_id, source_path, dest_device_id, dest_root_id, dest_path,
          size_bytes, expected_sha256, ticket_secret, ticket_hash, transport_mode, status, expires_at)
         VALUES ({owner}, {dto.source_device_id}, {dto.source_root_id}, {source_path},
                 {dto.dest_device_id}, {dto.dest_root_id}, {dest_path},
                 {size_bytes}, {expected_sha256}, {ticket_secret}, {ticket_hash}, {transport_mode},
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
           AND status IN ('pending', 'in_progress')"
    )
    .update()
    .await?;

    if updated == 0 {
        return Err(laravel::abort_with(404, "Active mesh transfer not found."));
    }
    load_transfer_summary(transfer_id, owner).await
}

pub(crate) async fn list_agent_pending_transfers(
    device: AuthenticatedMeshDevice,
) -> laravel::Result<Vec<AgentPendingTransfer>> {
    let dev_id = device.device_id;
    let owner_id = device.user_id;
    let rows = db::query!(
        "SELECT t.id, t.source_device_id, t.source_root_id, t.source_path,
                t.dest_device_id, t.dest_root_id, t.dest_path,
                t.size_bytes, t.transferred_bytes, t.expected_sha256,
                t.transport_mode, t.status, t.ticket_secret,
                floor(extract(epoch FROM t.expires_at))::bigint AS expires_at_unix,
                sd.lan_addrs::text AS source_lan_addrs, sd.iroh_node_id AS source_iroh_node_id,
                dd.lan_addrs::text AS dest_lan_addrs, dd.iroh_node_id AS dest_iroh_node_id
         FROM mesh_transfers t
         JOIN mesh_devices sd ON sd.id = t.source_device_id
         JOIN mesh_devices dd ON dd.id = t.dest_device_id
         WHERE t.user_id = {owner_id}
           AND t.status IN ('pending', 'in_progress')
           AND t.expires_at > clock_timestamp()
           AND t.ticket_secret IS NOT NULL
           AND sd.revoked_at IS NULL
           AND dd.revoked_at IS NULL
           AND (t.source_device_id = {dev_id} OR t.dest_device_id = {dev_id})
         ORDER BY t.created_at ASC, t.id ASC
         LIMIT 20"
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

        out.push(AgentPendingTransfer {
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
    let next_status = validate_transfer_status(&dto.status)?;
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

    let updated = if is_terminal {
        db::query!(
            "UPDATE mesh_transfers
             SET status = {next_status},
                 transport_mode = COALESCE({next_mode}, transport_mode),
                 transferred_bytes = GREATEST(transferred_bytes, {dto.transferred_bytes}),
                 size_bytes = COALESCE({size_bytes}, size_bytes),
                 verified_sha256 = COALESCE({verified_sha256}, verified_sha256),
                 error_message = COALESCE({error_message}, error_message),
                 ticket_secret = NULL,
                 completed_at = COALESCE(completed_at, clock_timestamp()),
                 updated_at = clock_timestamp()
             WHERE id = {transfer_id}
               AND user_id = {owner_id}
               AND status IN ('pending', 'in_progress')
               AND (source_device_id = {dev_id} OR dest_device_id = {dev_id})"
        )
        .update()
        .await?
    } else {
        db::query!(
            "UPDATE mesh_transfers
             SET status = {next_status},
                 transport_mode = COALESCE({next_mode}, transport_mode),
                 transferred_bytes = GREATEST(transferred_bytes, {dto.transferred_bytes}),
                 size_bytes = COALESCE({size_bytes}, size_bytes),
                 verified_sha256 = COALESCE({verified_sha256}, verified_sha256),
                 error_message = COALESCE({error_message}, error_message),
                 updated_at = clock_timestamp()
             WHERE id = {transfer_id}
               AND user_id = {owner_id}
               AND status IN ('pending', 'in_progress')
               AND (source_device_id = {dev_id} OR dest_device_id = {dev_id})"
        )
        .update()
        .await?
    };

    if updated == 0 {
        return Err(laravel::abort_with(
            404,
            "Active mesh transfer unavailable for this device.",
        ));
    }

    load_transfer_summary(transfer_id, owner_id).await
}

fn map_signal_summary(row: &laravel::db::AnyRow) -> laravel::Result<MeshSignalSummary> {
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

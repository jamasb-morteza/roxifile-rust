use crate::domains::identity;
use crate::domains::storage::dto::mesh::{
    AuthenticatedMeshDevice, CompletedMeshPairing, CreateSharedRootDto, CreatedMeshPairing, DeviceHeartbeatDto,
    MeshDeviceSummary, MeshPairingTokenSummary, MeshSharedRootSummary, RotatedMeshDeviceToken, StorageNetworkOverview,
    StorageProviderDescriptor, sha256_hex, validate_confined_relative_path, validate_connection_type, validate_label,
    validate_platform, validate_root_kind,
};
use crate::domains::storage::quota;
use crate::models::User;
use laravel::db;

const PAIRING_TTL_SECONDS: i64 = 600;
const DEVICE_ONLINE_THRESHOLD_SECONDS: i64 = 120;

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
        "SELECT id, name, platform, agent_version, iroh_node_id, relay_url, connection_type,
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
    Ok(MeshDeviceSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        name: row.try_get("name")?,
        platform: row.try_get("platform")?,
        agent_version: row.try_get("agent_version")?,
        iroh_node_id: row.try_get("iroh_node_id")?,
        relay_url: row.try_get("relay_url")?,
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

    db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE mesh_devices
             SET connection_type = {conn_type},
                 agent_version = COALESCE({clean_version}, agent_version),
                 iroh_node_id = COALESCE({clean_iroh}, iroh_node_id),
                 relay_url = COALESCE({clean_relay}, relay_url),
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
                supports_direct_p2p: dev.iroh_node_id.is_some(),
                total_bytes: root.total_bytes.clone(),
                free_bytes: root.free_bytes.clone(),
            });
        }
    }

    Ok(StorageNetworkOverview {
        providers,
        devices,
        active_pairings,
    })
}

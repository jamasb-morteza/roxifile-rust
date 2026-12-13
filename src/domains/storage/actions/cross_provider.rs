use super::super::{
    dto::cross_provider::{
        CreateCrossTransferDto, CrossProviderTransferSummary, ProviderCapabilitiesOverview, S3ReplicaSummary,
        TelegramTargetSummary,
    },
    services::{
        providers::capability_matrix,
        s3::{self as s3_svc, S3ClientConfig},
    },
};
use super::{mesh, s3 as s3_actions};
use crate::config::SpoolStorage;
use crate::domains::{catalog, identity, transfers::qos};
use crate::models::User;
use laravel::db;
use sha2::{Digest, Sha256};

const MAX_SYNC_S3_BYTES: u64 = 64 * 1024 * 1024;
const PART_SIZE: i64 = 512 * 1024;

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn validate_uuid_str(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    let hex_parts: Vec<&str> = trimmed.split('-').collect();
    let valid_shape = hex_parts.len() == 5
        && hex_parts[0].len() == 8
        && hex_parts[1].len() == 4
        && hex_parts[2].len() == 4
        && hex_parts[3].len() == 4
        && hex_parts[4].len() == 12
        && hex_parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()));
    if !valid_shape {
        return Err(laravel::abort_with(422, "Invalid idempotency request_id UUID."));
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn validate_object_key(raw: Option<&str>, fallback: &str) -> laravel::Result<String> {
    let key = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .trim_start_matches('/');
    if key.is_empty()
        || key.chars().count() > 512
        || key.contains('\0')
        || key.contains("..")
        || key.chars().any(char::is_control)
    {
        return Err(laravel::abort_with(422, "Invalid object key."));
    }
    Ok(key.to_owned())
}

fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let base = raw.trim().rsplit(['/', '\\']).next().unwrap_or(fallback).trim();
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || c == '\0' { '_' } else { c })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        fallback.to_owned()
    } else {
        cleaned.chars().take(240).collect()
    }
}

fn map_transfer_row(row: &laravel::db::Row) -> laravel::Result<CrossProviderTransferSummary> {
    Ok(CrossProviderTransferSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        request_id: row.try_get("request_id_text")?,
        operation: row.try_get("operation")?,
        source_kind: row.try_get("source_kind")?,
        source_ref: row.try_get("source_ref")?,
        source_file_id: row.try_get::<Option<i64>>("source_file_id")?.map(|v| v.to_string()),
        destination_kind: row.try_get("destination_kind")?,
        destination_ref: row.try_get("destination_ref")?,
        destination_object_key: row.try_get("destination_object_key")?,
        destination_file_id: row
            .try_get::<Option<i64>>("destination_file_id")?
            .map(|v| v.to_string()),
        bytes_total: row.try_get::<i64>("bytes_total")?.to_string(),
        bytes_transferred: row.try_get::<i64>("bytes_transferred")?.to_string(),
        source_sha256: row.try_get("source_sha256")?,
        destination_sha256: row.try_get("destination_sha256")?,
        verified: row.try_get("verified")?,
        status: row.try_get("status")?,
        error_message: row.try_get("error_message")?,
        created_at_unix: row.try_get("created_at_unix")?,
        completed_at_unix: row.try_get("completed_at_unix")?,
    })
}

async fn load_transfer_for_owner(owner: i64, id: i64) -> laravel::Result<CrossProviderTransferSummary> {
    let row = db::query!(
        "SELECT id, request_id::text AS request_id_text, operation, source_kind, source_ref, source_file_id,
            destination_kind, destination_ref, destination_object_key, destination_file_id,
            bytes_total, bytes_transferred, source_sha256, destination_sha256, verified, status, error_message,
            floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix,
            floor(extract(epoch FROM completed_at))::bigint::text AS completed_at_unix
         FROM storage_provider_transfers
         WHERE id = {id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    map_transfer_row(&row)
}

async fn load_s3_config(owner: i64, conn_id: i64) -> laravel::Result<S3ClientConfig> {
    if conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    let row = db::query!(
        "SELECT endpoint_url, region, bucket, key_prefix, access_key_id, secret_access_key, path_style, enabled
         FROM s3_storage_connections
         WHERE id = {conn_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if !row.try_get::<bool>("enabled")? {
        return Err(laravel::abort_with(409, "Selected S3 connection is disabled."));
    }
    Ok(S3ClientConfig {
        endpoint_url: row.try_get("endpoint_url")?,
        region: row.try_get("region")?,
        bucket: row.try_get("bucket")?,
        key_prefix: row.try_get("key_prefix")?,
        access_key_id: row.try_get("access_key_id")?,
        secret_access_key: row.try_get("secret_access_key")?,
        path_style: row.try_get("path_style")?,
    })
}

async fn enforce_telegram_session_limits(owner: i64, session_id: i64, add_bytes: i64) -> laravel::Result<(i64, i32)> {
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram connection identifier."));
    }
    let row = db::query!(
        "SELECT state, telegram_account_id, verified_home_dc, quota_bytes, max_upload_bytes
         FROM telegram_sessions
         WHERE id = {session_id} AND user_id = {owner}
         FOR SHARE"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let state: String = row.try_get("state")?;
    let account_id: Option<i64> = row.try_get("telegram_account_id")?;
    let home_dc: Option<i32> = row.try_get("verified_home_dc")?;
    if state != "authorized" {
        return Err(laravel::abort_with(
            409,
            "Target Telegram connection is not authorized.",
        ));
    }
    let (Some(account_id), Some(home_dc)) = (account_id.filter(|v| *v > 0), home_dc.filter(|d| (1..=5).contains(d)))
    else {
        return Err(laravel::abort_with(
            409,
            "Target Telegram connection lacks verified identity/DC.",
        ));
    };
    if let Some(max_up) = row.try_get::<Option<i64>>("max_upload_bytes")?
        && add_bytes > max_up
    {
        return Err(laravel::abort_with(
            413,
            "Transfer size exceeds the target Telegram connection upload limit.",
        ));
    }
    if let Some(quota) = row.try_get::<Option<i64>>("quota_bytes")? {
        let used = db::query!(
            "SELECT COALESCE(SUM(t.total_bytes), 0)::bigint
             FROM telegram_upload_bindings b
             JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
             WHERE b.session_id = {session_id}
               AND b.user_id = {owner}
               AND t.tus_terminated_at IS NULL
               AND t.state IN ('queued','uploading','finalizing','completed')"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if used.saturating_add(add_bytes) > quota {
            return Err(laravel::abort_with(
                507,
                "Target Telegram connection quota would be exceeded.",
            ));
        }
    }
    Ok((account_id, home_dc))
}

pub async fn capabilities_overview(user: &User) -> laravel::Result<ProviderCapabilitiesOverview> {
    let owner = identity::owner(user)?;
    let s3_connections = s3_actions::list_s3_for_owner(owner).await?;
    let network = mesh::list_storage_network(user).await?;
    let tg_rows = db::query!(
        "SELECT id, kind, label, telegram_account_id, verified_home_dc, destination_kind, quota_bytes, max_upload_bytes
         FROM telegram_sessions
         WHERE user_id = {owner} AND state = 'authorized' AND invalid_session_at IS NULL
         ORDER BY is_default DESC, id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut telegram_connections = Vec::with_capacity(tg_rows.len());
    for r in &tg_rows {
        telegram_connections.push(TelegramTargetSummary {
            id: r.try_get::<i64>("id")?.to_string(),
            kind: r.try_get("kind")?,
            label: r.try_get("label")?,
            account_id: r.try_get::<Option<i64>>("telegram_account_id")?.map(|v| v.to_string()),
            home_dc: r.try_get("verified_home_dc")?,
            destination_kind: r.try_get("destination_kind")?,
            quota_bytes: r.try_get::<Option<i64>>("quota_bytes")?.map(|v| v.to_string()),
            max_upload_bytes: r.try_get::<Option<i64>>("max_upload_bytes")?.map(|v| v.to_string()),
        });
    }

    Ok(ProviderCapabilitiesOverview {
        capabilities: capability_matrix(),
        telegram_connections,
        s3_connections,
        mesh_devices: network.devices,
    })
}

pub async fn list_cross_transfers(user: &User) -> laravel::Result<Vec<CrossProviderTransferSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, request_id::text AS request_id_text, operation, source_kind, source_ref, source_file_id,
            destination_kind, destination_ref, destination_object_key, destination_file_id,
            bytes_total, bytes_transferred, source_sha256, destination_sha256, verified, status, error_message,
            floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix,
            floor(extract(epoch FROM completed_at))::bigint::text AS completed_at_unix
         FROM storage_provider_transfers
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;
    rows.iter().map(map_transfer_row).collect()
}

pub async fn list_s3_replicas(user: &User) -> laravel::Result<Vec<S3ReplicaSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, s3_connection_id, file_id, object_key, size_bytes, encode(sha256, 'hex') AS sha256_hex,
            floor(extract(epoch FROM verified_at))::bigint::text AS verified_at_unix
         FROM s3_object_replicas
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;
    rows.iter()
        .map(|r| {
            Ok(S3ReplicaSummary {
                id: r.try_get::<i64>("id")?.to_string(),
                s3_connection_id: r.try_get::<i64>("s3_connection_id")?.to_string(),
                file_id: r.try_get::<Option<i64>>("file_id")?.map(|v| v.to_string()),
                object_key: r.try_get("object_key")?,
                size_bytes: r.try_get::<i64>("size_bytes")?.to_string(),
                sha256_hex: r.try_get("sha256_hex")?,
                verified_at_unix: r.try_get("verified_at_unix")?,
            })
        })
        .collect()
}

pub async fn create_cross_transfer(
    user: &User,
    spool: &SpoolStorage,
    dto: CreateCrossTransferDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let owner = identity::owner(user)?;
    let request_id = validate_uuid_str(&dto.request_id)?;
    let op = dto.operation.trim().to_ascii_lowercase();
    let src_kind = dto.source_kind.trim().to_ascii_lowercase();
    let dst_kind = dto.destination_kind.trim().to_ascii_lowercase();

    if !matches!(op.as_str(), "copy" | "move" | "migrate") {
        return Err(laravel::abort_with(
            422,
            "Invalid transfer operation (copy, move, or migrate).",
        ));
    }
    if !matches!(src_kind.as_str(), "telegram" | "s3" | "mesh")
        || !matches!(dst_kind.as_str(), "telegram" | "s3" | "mesh")
    {
        return Err(laravel::abort_with(
            422,
            "Invalid source or destination storage provider.",
        ));
    }

    // Idempotent replay check.
    if let Some(existing) = db::query!(
        "SELECT id, request_id::text AS request_id_text, operation, source_kind, source_ref, source_file_id,
            destination_kind, destination_ref, destination_object_key, destination_file_id,
            bytes_total, bytes_transferred, source_sha256, destination_sha256, verified, status, error_message,
            floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix,
            floor(extract(epoch FROM completed_at))::bigint::text AS completed_at_unix
         FROM storage_provider_transfers
         WHERE user_id = {owner} AND request_id = CAST({request_id} AS uuid)"
    )
    .select_one()
    .await?
    {
        return map_transfer_row(&existing);
    }

    match (src_kind.as_str(), dst_kind.as_str()) {
        ("telegram", "s3") => transfer_telegram_to_s3(user, owner, spool, &request_id, &op, &dto).await,
        ("s3", "telegram") => transfer_s3_to_telegram(owner, &request_id, &op, &dto).await,
        ("telegram", "mesh") => stage_telegram_to_mesh(user, owner, &request_id, &op, &dto).await,
        ("mesh", "telegram") => stage_mesh_to_telegram(owner, &request_id, &op, &dto).await,
        ("telegram", "telegram") => stage_telegram_migration(user, owner, &request_id, &op, &dto).await,
        _ => Err(laravel::abort_with(
            422,
            "Unsupported cross-provider transfer pair (choose a route involving Telegram).",
        )),
    }
}

async fn transfer_telegram_to_s3(
    user: &User,
    owner: i64,
    spool: &SpoolStorage,
    request_id: &str,
    op: &str,
    dto: &CreateCrossTransferDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let file_id = dto
        .source_file_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "source_file_id is required for Telegram source transfers."))?;
    let s3_conn_id = dto
        .destination_connection_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "destination_connection_id is required for S3 destinations."))?;
    let s3_cfg = load_s3_config(owner, s3_conn_id).await?;

    // Lock and load ordinary non-deleted file + verified spool source inside transaction.
    let (file_name, object_id, expected_size, expected_sha256, source) = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let f = catalog::file(user, file_id).await?;
        if f.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        catalog::require_visible(owner, f.directory_id).await?;
        let oid = f.object_id;
        let obj_row = db::query!(
            "SELECT o.size_bytes, o.sha256, (t.protected_header IS NOT NULL) AS is_protected
             FROM storage_objects o
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE o.id = {oid} AND o.user_id = {owner}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        if obj_row.try_get::<bool>("is_protected")? {
            return Err(laravel::abort_with(
                422,
                "Encrypted files cannot be uploaded directly to server-managed S3 buckets.",
            ));
        }
        let size: i64 = obj_row.try_get("size_bytes")?;
        if (size as u64) > MAX_SYNC_S3_BYTES {
            return Err(laravel::abort_with(
                413,
                "Synchronous Telegram -> S3 bridge limit is 64 MiB.",
            ));
        }
        let expected_sha: Vec<u8> = obj_row.try_get("sha256")?;
        let source = spool
            .open()?
            .verified_source_for(owner, oid, qos::ReadClass::Bulk)
            .await
            .map_err(|_| {
                laravel::abort_with(
                    503,
                    "Verified source bytes are not cached locally. Prepare download cache first.",
                )
            })?;
        Ok::<_, laravel::Error>((f.name, oid, size, expected_sha, source))
    })
    .await?;

    let object_key = validate_object_key(dto.destination_object_key.as_deref(), &file_name)?;
    let source_ref = format!("file:{file_id}");
    let dst_ref = format!("s3:{s3_conn_id}");
    let expected_hex = hex_lower(&expected_sha256);

    let transfer_id = db::query!(
        "INSERT INTO storage_provider_transfers (
            user_id, request_id, operation, source_kind, source_ref, source_file_id,
            destination_kind, destination_ref, destination_object_key,
            bytes_total, bytes_transferred, source_sha256, verified, status
         )
         VALUES (
            {owner}, CAST({request_id} AS uuid), {op}, 'telegram', {source_ref}, {file_id},
            's3', {dst_ref}, {object_key},
            {expected_size}, 0, {expected_hex}, false, 'in_progress'
         )
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to record cross-provider transfer."))?;

    // Read verified spool bytes and double-check source SHA-256.
    let mut payload = Vec::with_capacity(source.size as usize);
    while (payload.len() as u64) < source.size {
        payload.extend(source.read_next(payload.len() as u64, source.size).await?);
    }
    let read_digest: [u8; 32] = Sha256::digest(&payload).into();
    if read_digest.as_slice() != expected_sha256.as_slice() {
        let msg = "Local source spool SHA-256 mismatch before S3 upload.";
        db::query!(
            "UPDATE storage_provider_transfers
             SET status = 'failed', error_message = {msg}, updated_at = clock_timestamp()
             WHERE id = {transfer_id} AND user_id = {owner}"
        )
        .update()
        .await?;
        return Err(laravel::abort_with(409, msg));
    }

    // Upload to S3, then read back and independently verify SHA-256 (fail-closed!).
    if let Err(err) = s3_svc::put_object(&s3_cfg, &object_key, payload).await {
        let msg = err.to_string();
        db::query!(
            "UPDATE storage_provider_transfers
             SET status = 'failed', error_message = {msg}, updated_at = clock_timestamp()
             WHERE id = {transfer_id} AND user_id = {owner}"
        )
        .update()
        .await?;
        return Err(err);
    }

    let readback = match s3_svc::get_object(&s3_cfg, &object_key).await {
        Ok(b) => b,
        Err(err) => {
            let msg = format!("S3 readback verification failed: {err}");
            let _ = s3_svc::delete_object(&s3_cfg, &object_key).await;
            db::query!(
                "UPDATE storage_provider_transfers
                 SET status = 'failed', error_message = {msg}, updated_at = clock_timestamp()
                 WHERE id = {transfer_id} AND user_id = {owner}"
            )
            .update()
            .await?;
            return Err(laravel::abort_with(502, msg));
        }
    };

    let dst_digest: [u8; 32] = Sha256::digest(&readback).into();
    let dst_hex = hex_lower(&dst_digest);
    if dst_digest != read_digest {
        let msg = format!("S3 readback SHA-256 mismatch (expected {expected_hex}, got {dst_hex}).");
        let _ = s3_svc::delete_object(&s3_cfg, &object_key).await;
        db::query!(
            "UPDATE storage_provider_transfers
             SET destination_sha256 = {dst_hex}, verified = false, status = 'failed',
                 error_message = {msg}, updated_at = clock_timestamp()
             WHERE id = {transfer_id} AND user_id = {owner}"
        )
        .update()
        .await?;
        return Err(laravel::abort_with(409, msg));
    }

    // Record S3 replica & finalize transfer inside transaction; soft-trash source ONLY on move after verification!
    db::transaction(async |_| {
        let sha_vec = dst_digest.to_vec();
        let _ = object_id;
        db::query!(
            "INSERT INTO s3_object_replicas (user_id, s3_connection_id, file_id, object_key, size_bytes, sha256, verified_at)
             VALUES ({owner}, {s3_conn_id}, {file_id}, {object_key}, {expected_size}, {sha_vec}, clock_timestamp())
             ON CONFLICT (user_id, s3_connection_id, object_key) DO UPDATE
               SET file_id = COALESCE(EXCLUDED.file_id, s3_object_replicas.file_id),
                   size_bytes = EXCLUDED.size_bytes,
                   sha256 = EXCLUDED.sha256,
                   verified_at = clock_timestamp()"
        )
        .insert()
        .await?;

        if op == "move" {
            catalog::lock_owner(owner).await?;
            db::query!(
                "UPDATE files SET deleted_at = clock_timestamp(), updated_at = clock_timestamp()
                 WHERE id = {file_id} AND user_id = {owner} AND deleted_at IS NULL"
            )
            .update()
            .await?;
        }

        db::query!(
            "UPDATE storage_provider_transfers
             SET bytes_transferred = {expected_size}, destination_sha256 = {dst_hex},
                 verified = true, status = 'completed',
                 completed_at = clock_timestamp(), updated_at = clock_timestamp()
             WHERE id = {transfer_id} AND user_id = {owner}"
        )
        .update()
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;

    load_transfer_for_owner(owner, transfer_id).await
}

async fn transfer_s3_to_telegram(
    owner: i64,
    request_id: &str,
    op: &str,
    dto: &CreateCrossTransferDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let s3_conn_id = dto
        .source_connection_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "source_connection_id is required for S3 source transfers."))?;
    let object_key = validate_object_key(dto.source_object_key.as_deref(), "")?;
    let session_id = dto
        .destination_connection_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "destination_connection_id is required for Telegram destinations."))?;

    let s3_cfg = load_s3_config(owner, s3_conn_id).await?;
    let remote_size = s3_svc::head_object(&s3_cfg, &object_key)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Source object not found in S3 bucket."))?;
    if remote_size > MAX_SYNC_S3_BYTES {
        return Err(laravel::abort_with(
            413,
            "Synchronous S3 -> Telegram import limit is 64 MiB.",
        ));
    }

    let bytes = s3_svc::get_object(&s3_cfg, &object_key).await?;
    let actual_size = i64::try_from(bytes.len())?;
    let (account_id, home_dc) = enforce_telegram_session_limits(owner, session_id, actual_size).await?;

    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let digest_hex = hex_lower(&digest);
    let digest_vec = digest.to_vec();
    let detected = catalog::ContentType::detect(&bytes);
    let mime_type = detected.mime().to_owned();
    let mime_source = detected.source();
    let file_name = sanitize_filename(
        dto.destination_name.as_deref().unwrap_or(&object_key),
        &format!("s3-object-{s3_conn_id}.bin"),
    );

    let transfer_id = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if let Some(dir_id) = dto.destination_directory_id {
            catalog::require_visible(owner, Some(dir_id)).await?;
        }
        let dir_id = dto.destination_directory_id;
        let part_size = PART_SIZE;
        let part_count = actual_size / part_size + i64::from(actual_size % part_size != 0);
        let file_identifier = format!("s3:{s3_conn_id}:{object_key}");
        let destination_key = format!("telegram:s3_import:{s3_conn_id}");
        let pub_hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        let req_short: String = request_id.chars().filter(|c| *c != '-').take(12).collect();
        let publication_key = format!("telegram:s3_import:{pub_hex}:{req_short}");

        let ut_id = db::query!(
            "INSERT INTO upload_transfers (
                user_id, target_directory_id, total_bytes, ingress_bytes, confirmed_bytes,
                part_size, part_count, window_width, generation, fence,
                state, file_identifier, publication_key, destination_key,
                source_digest, verified_digest, verified_bytes,
                destination_verified_at, spool_state, cleanup_requested_at, cleaned_at
             )
             VALUES (
                {owner}, {dir_id}, {actual_size}, {actual_size}, {actual_size},
                {part_size}, {part_count}, 1, 1, 0,
                'completed', {file_identifier}, {publication_key}, {destination_key},
                {digest_vec}, {digest_vec}, {actual_size},
                clock_timestamp(), 'cleaned', clock_timestamp(), clock_timestamp()
             )
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to materialize import transfer."))?;

        db::query!(
            "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id, destination)
             VALUES ({ut_id}, {owner}, {session_id}, {account_id}, {home_dc}, 's3_import')"
        )
        .insert()
        .await?;

        db::query!(
            "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, mime_type, mime_source, verified_at)
             SELECT id, user_id, {file_name}, total_bytes, verified_digest, {mime_type}, {mime_source}, destination_verified_at
             FROM upload_transfers
             WHERE id = {ut_id} AND user_id = {owner} AND state = 'completed'"
        )
        .insert()
        .await?;

        let new_file_id = db::query!(
            "INSERT INTO files (user_id, object_id, directory_id, name)
             VALUES ({owner}, {ut_id}, {dir_id}, {file_name})
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to insert imported file."))?;

        if op != "move" {
            db::query!(
                "INSERT INTO s3_object_replicas (user_id, s3_connection_id, file_id, object_key, size_bytes, sha256, verified_at)
                 VALUES ({owner}, {s3_conn_id}, {new_file_id}, {object_key}, {actual_size}, {digest_vec}, clock_timestamp())
                 ON CONFLICT (user_id, s3_connection_id, object_key) DO UPDATE
                   SET file_id = EXCLUDED.file_id, size_bytes = EXCLUDED.size_bytes,
                       sha256 = EXCLUDED.sha256, verified_at = clock_timestamp()"
            )
            .insert()
            .await?;
        }

        let source_ref = format!("s3:{s3_conn_id}:{object_key}");
        let source_ref_bounded: String = source_ref.chars().take(255).collect();
        let dst_ref = format!("telegram:{session_id}");
        let row_id = db::query!(
            "INSERT INTO storage_provider_transfers (
                user_id, request_id, operation, source_kind, source_ref,
                destination_kind, destination_ref, destination_file_id,
                bytes_total, bytes_transferred, source_sha256, destination_sha256,
                verified, status, completed_at
             )
             VALUES (
                {owner}, CAST({request_id} AS uuid), {op}, 's3', {source_ref_bounded},
                'telegram', {dst_ref}, {new_file_id},
                {actual_size}, {actual_size}, {digest_hex}, {digest_hex},
                true, 'completed', clock_timestamp()
             )
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to store cross-provider transfer record."))?;

        Ok::<_, laravel::Error>(row_id)
    })
    .await?;

    if op == "move" {
        let _ = s3_svc::delete_object(&s3_cfg, &object_key).await;
    }

    load_transfer_for_owner(owner, transfer_id).await
}

async fn stage_telegram_to_mesh(
    user: &User,
    owner: i64,
    request_id: &str,
    op: &str,
    dto: &CreateCrossTransferDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let file_id = dto
        .source_file_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "source_file_id is required."))?;
    let device_id = dto
        .destination_device_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "destination_device_id is required."))?;
    let root_id = dto
        .destination_root_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "destination_root_id is required."))?;

    let f = catalog::file(user, file_id).await?;
    if f.deleted_at.is_some() {
        return Err(laravel::abort(404));
    }
    let oid = f.object_id;
    let obj_row = db::query!(
        "SELECT size_bytes, encode(sha256, 'hex') AS sha256_hex
         FROM storage_objects
         WHERE id = {oid} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let size_bytes: i64 = obj_row.try_get("size_bytes")?;
    let sha_hex: String = obj_row.try_get("sha256_hex")?;

    let root_row = db::query!(
        "SELECT d.revoked_at IS NOT NULL AS device_revoked, r.allow_write
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
         WHERE r.id = {root_id} AND r.device_id = {device_id} AND r.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if root_row.try_get::<bool>("device_revoked")? {
        return Err(laravel::abort_with(409, "Destination Mesh device has been revoked."));
    }
    if !root_row.try_get::<bool>("allow_write")? {
        return Err(laravel::abort_with(403, "Destination Mesh root denies write access."));
    }

    let obj_key = validate_object_key(dto.destination_object_key.as_deref(), &f.name)?;
    let source_ref = format!("file:{file_id}");
    let dst_ref = format!("mesh:{device_id}:{root_id}");

    let id = db::query!(
        "INSERT INTO storage_provider_transfers (
            user_id, request_id, operation, source_kind, source_ref, source_file_id,
            destination_kind, destination_ref, destination_object_key,
            bytes_total, source_sha256, verified, status
         )
         VALUES (
            {owner}, CAST({request_id} AS uuid), {op}, 'telegram', {source_ref}, {file_id},
            'mesh', {dst_ref}, {obj_key},
            {size_bytes}, {sha_hex}, false, 'pending'
         )
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to stage Telegram -> Mesh transfer."))?;

    load_transfer_for_owner(owner, id).await
}

async fn stage_mesh_to_telegram(
    owner: i64,
    request_id: &str,
    op: &str,
    dto: &CreateCrossTransferDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let device_id = dto
        .source_device_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "source_device_id is required."))?;
    let root_id = dto
        .source_root_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "source_root_id is required."))?;
    let session_id = dto
        .destination_connection_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "destination_connection_id is required."))?;

    let root_row = db::query!(
        "SELECT d.revoked_at IS NOT NULL AS device_revoked, r.allow_read
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
         WHERE r.id = {root_id} AND r.device_id = {device_id} AND r.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if root_row.try_get::<bool>("device_revoked")? {
        return Err(laravel::abort_with(409, "Source Mesh device has been revoked."));
    }
    if !root_row.try_get::<bool>("allow_read")? {
        return Err(laravel::abort_with(403, "Source Mesh root denies read access."));
    }

    let _ = enforce_telegram_session_limits(owner, session_id, 0).await?;
    let src_path = validate_object_key(dto.source_object_key.as_deref(), "remote-file")?;
    let source_ref = format!("mesh:{device_id}:{root_id}");
    let dst_ref = format!("telegram:{session_id}");

    let id = db::query!(
        "INSERT INTO storage_provider_transfers (
            user_id, request_id, operation, source_kind, source_ref,
            destination_kind, destination_ref, destination_object_key,
            bytes_total, verified, status
         )
         VALUES (
            {owner}, CAST({request_id} AS uuid), {op}, 'mesh', {source_ref},
            'telegram', {dst_ref}, {src_path},
            0, false, 'pending'
         )
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to stage Mesh -> Telegram transfer."))?;

    load_transfer_for_owner(owner, id).await
}

async fn stage_telegram_migration(
    user: &User,
    owner: i64,
    request_id: &str,
    _op: &str,
    dto: &CreateCrossTransferDto,
) -> laravel::Result<CrossProviderTransferSummary> {
    let file_id = dto
        .source_file_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "source_file_id is required for Telegram account migration."))?;
    let target_session_id = dto
        .destination_connection_id
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "destination_connection_id is required."))?;

    let f = catalog::file(user, file_id).await?;
    if f.deleted_at.is_some() {
        return Err(laravel::abort(404));
    }
    let oid = f.object_id;
    let src_row = db::query!(
        "SELECT o.size_bytes, encode(o.sha256, 'hex') AS sha256_hex, b.session_id, b.account_id
         FROM storage_objects o
         JOIN telegram_upload_bindings b ON b.transfer_id = o.id AND b.user_id = o.user_id
         WHERE o.id = {oid} AND o.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let size_bytes: i64 = src_row.try_get("size_bytes")?;
    let sha_hex: String = src_row.try_get("sha256_hex")?;
    let src_session_id: i64 = src_row.try_get("session_id")?;
    let src_account_id: i64 = src_row.try_get("account_id")?;
    let (target_account_id, _) = enforce_telegram_session_limits(owner, target_session_id, size_bytes).await?;

    if target_session_id == src_session_id || target_account_id == src_account_id {
        return Err(laravel::abort_with(
            422,
            "Target Telegram connection must belong to a distinct authorized Telegram account.",
        ));
    }

    let source_ref = format!("file:{file_id}:tg:{src_session_id}");
    let dst_ref = format!("telegram:{target_session_id}");
    let obj_key = sanitize_filename(&f.name, "migrated.bin");

    let id = db::query!(
        "INSERT INTO storage_provider_transfers (
            user_id, request_id, operation, source_kind, source_ref, source_file_id,
            destination_kind, destination_ref, destination_object_key,
            bytes_total, source_sha256, verified, status
         )
         VALUES (
            {owner}, CAST({request_id} AS uuid), 'migrate', 'telegram', {source_ref}, {file_id},
            'telegram', {dst_ref}, {obj_key},
            {size_bytes}, {sha_hex}, false, 'pending'
         )
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to stage Telegram account migration."))?;

    load_transfer_for_owner(owner, id).await
}

pub async fn cancel_cross_transfer(user: &User, transfer_id: i64) -> laravel::Result<CrossProviderTransferSummary> {
    let owner = identity::owner(user)?;
    if transfer_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid cross-provider transfer identifier."));
    }
    let updated = db::query!(
        "UPDATE storage_provider_transfers
         SET status = 'cancelled', completed_at = clock_timestamp(), updated_at = clock_timestamp()
         WHERE id = {transfer_id} AND user_id = {owner} AND status IN ('pending', 'in_progress')"
    )
    .update()
    .await?;
    if updated == 0 {
        let exists = db::query!(
            "SELECT EXISTS(SELECT 1 FROM storage_provider_transfers WHERE id = {transfer_id} AND user_id = {owner})"
        )
        .scalar::<bool>()
        .await?;
        if exists != Some(true) {
            return Err(laravel::abort(404));
        }
        return Err(laravel::abort_with(
            409,
            "Only pending or in-progress cross-provider transfers can be cancelled.",
        ));
    }
    load_transfer_for_owner(owner, transfer_id).await
}

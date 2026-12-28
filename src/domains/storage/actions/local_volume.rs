//! Standalone local filesystem and persistent application volume storage actions (ROXI-04D.01/.02).
use super::super::{
    dto::local_volume::{
        LocalVolumeDownload, LocalVolumeObjectSummary, LocalVolumeOverview, LocalVolumeStatusSummary,
        StoreLocalVolumeObjectInput,
    },
    services::{
        local_volume::LocalVolumeProvider,
        providers::{provider_extension_points, validate_confined_object_key},
    },
};
use crate::config::{LocalVolumeStorage, SpoolStorage};
use crate::domains::{identity, transfers::qos};
use crate::models::{LocalVolumeObject, LocalVolumeObjectPolicy, User};
use laravel::auth::Authorizable;
use laravel::db;
use roxifile_core::range::parse_byte_range;

fn map_object_row(row: &laravel::db::Row) -> laravel::Result<LocalVolumeObjectSummary> {
    let id = row.try_get::<i64>("id")?.to_string();
    Ok(LocalVolumeObjectSummary {
        download_url: format!("/storage-network/local-volume/objects/{id}/download"),
        id,
        volume_key: row.try_get("volume_key")?,
        object_key: row.try_get("object_key")?,
        file_id: row.try_get::<Option<i64>>("file_id")?.map(|v| v.to_string()),
        size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
        sha256_hex: row.try_get("sha256_hex")?,
        mime_type: row.try_get("mime_type")?,
        verified_at_unix: row.try_get("verified_at_unix")?,
        created_at_unix: row.try_get("created_at_unix")?,
    })
}

async fn load_owner_usage(owner: i64, volume_key: Option<&str>) -> laravel::Result<(i64, i64)> {
    let row = db::query!(
        "SELECT COALESCE(sum(size_bytes), 0)::bigint AS used_bytes,
                count(*)::bigint AS object_count
         FROM local_volume_objects
         WHERE user_id = {owner}
           AND ({volume_key}::text IS NULL OR volume_key = {volume_key}::text)"
    )
    .select_one()
    .await?;
    if let Some(r) = row {
        Ok((r.try_get("used_bytes")?, r.try_get("object_count")?))
    } else {
        Ok((0, 0))
    }
}

pub async fn overview(user: &User, config: &LocalVolumeStorage) -> laravel::Result<LocalVolumeOverview> {
    let owner = identity::owner(user)?;
    let (volume_key, healthy, disk_total, disk_free, error) = if !config.enabled {
        (None, false, None, None, None)
    } else {
        match LocalVolumeProvider::open(config).await {
            Ok(provider) => {
                let (total, free) = provider.filesystem_space();
                (Some(provider.volume_key().to_owned()), true, total, free, None)
            }
            Err(err) => (None, false, None, None, Some(err.to_string())),
        }
    };

    let (used_bytes, object_count) = load_owner_usage(owner, volume_key.as_deref()).await?;

    let rows = db::query!(
        "SELECT id, volume_key, object_key, file_id, size_bytes, sha256_hex, mime_type,
                floor(extract(epoch FROM verified_at))::bigint::text AS verified_at_unix,
                floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix
         FROM local_volume_objects
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 100"
    )
    .select()
    .await?;

    let objects = rows.iter().map(map_object_row).collect::<laravel::Result<Vec<_>>>()?;

    Ok(LocalVolumeOverview {
        volume: LocalVolumeStatusSummary {
            enabled: config.enabled,
            healthy,
            readonly: config.readonly,
            require_existing_marker: config.require_existing_marker,
            label: config.label.trim().to_owned(),
            volume_key,
            used_bytes: used_bytes.to_string(),
            max_bytes: config.max_bytes.to_string(),
            disk_total_bytes: disk_total.map(|v| v.to_string()),
            disk_free_bytes: disk_free.map(|v| v.to_string()),
            object_count,
            error,
        },
        objects,
        extension_points: provider_extension_points(),
    })
}

pub async fn store_from_catalog_file(
    user: &User,
    config: &LocalVolumeStorage,
    spool: &SpoolStorage,
    input: StoreLocalVolumeObjectInput,
) -> laravel::Result<LocalVolumeObjectSummary> {
    let owner = identity::owner(user)?;
    if input.file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file identifier."));
    }
    if let Some(ref raw_key) = input.object_key {
        validate_confined_object_key(raw_key).map_err(|msg| laravel::abort_with(422, msg))?;
    }

    let provider = LocalVolumeProvider::open(config).await?;
    if config.readonly {
        return Err(laravel::abort_with(409, "Local volume storage is read-only."));
    }

    let file_id = input.file_id;
    let file_row = db::query!(
        "WITH RECURSIVE visible AS (
            SELECT id, 1 AS depth FROM directories
            WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
            UNION ALL
            SELECT d.id, v.depth + 1 FROM directories d
            JOIN visible v ON d.parent_id = v.id
            WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
         )
         SELECT f.id, f.name, o.id AS object_id, o.size_bytes, o.mime_type,
                encode(o.sha256, 'hex') AS sha256_hex,
                (t.protected_header IS NOT NULL OR t.protected_metadata IS NOT NULL) AS is_protected,
                t.state, t.verified_bytes, t.total_bytes, t.verified_digest = o.sha256 AS digest_ok
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE f.id = {file_id}
           AND f.user_id = {owner}
           AND f.deleted_at IS NULL
           AND o.verified_at IS NOT NULL
           AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
           AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "File unavailable."))?;

    let is_protected: bool = file_row.try_get("is_protected")?;
    let state: String = file_row.try_get("state")?;
    let digest_ok: bool = file_row.try_get("digest_ok")?;
    let verified_bytes: i64 = file_row.try_get("verified_bytes")?;
    let total_bytes: i64 = file_row.try_get("total_bytes")?;
    if is_protected || state != "completed" || !digest_ok || verified_bytes != total_bytes {
        return Err(laravel::abort_with(
            422,
            "Only verified unprotected catalog files can be stored on the local volume.",
        ));
    }

    let object_id: i64 = file_row.try_get("object_id")?;
    let file_name: String = file_row.try_get("name")?;
    let size_bytes: i64 = file_row.try_get("size_bytes")?;
    let mime_type: String = file_row.try_get("mime_type")?;
    let sha256_hex: String = file_row.try_get("sha256_hex")?;

    let object_key = match input.object_key {
        Some(raw) => validate_confined_object_key(&raw).map_err(|msg| laravel::abort_with(422, msg))?,
        None => {
            let safe_name: String = file_name
                .trim()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("file")
                .chars()
                .map(|c| if c.is_control() || c == '\0' { '_' } else { c })
                .take(200)
                .collect();
            let candidate = if safe_name.is_empty() || safe_name == "." || safe_name == ".." {
                format!("file-{file_id}")
            } else {
                format!("catalog/{file_id}/{safe_name}")
            };
            validate_confined_object_key(&candidate).map_err(|msg| laravel::abort_with(422, msg))?
        }
    };

    let volume_key = provider.volume_key().to_owned();
    let (used_bytes, _) = load_owner_usage(owner, Some(&volume_key)).await?;
    let existing_size = db::query!(
        "SELECT size_bytes FROM local_volume_objects
         WHERE user_id = {owner} AND volume_key = {volume_key} AND object_key = {object_key}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let projected = u64::try_from(used_bytes.saturating_sub(existing_size).max(0))
        .unwrap_or(u64::MAX)
        .saturating_add(u64::try_from(size_bytes.max(0)).unwrap_or(u64::MAX));
    if projected > config.max_bytes {
        return Err(laravel::abort_with(507, "Local volume storage quota exceeded."));
    }

    let source = spool
        .open()?
        .verified_source_for(owner, object_id, qos::ReadClass::Bulk)
        .await
        .map_err(|_| {
            laravel::abort_with(
                503,
                "Verified source unavailable. Prepare download and retry when ready.",
            )
        })?;

    let receipt = provider
        .put_verified_source(owner, &object_key, &source, &sha256_hex)
        .await?;
    let stored_size = i64::try_from(receipt.size_bytes).map_err(|_| laravel::abort_with(500, "Invalid file size."))?;

    let saved = db::query!(
        "INSERT INTO local_volume_objects (user_id, volume_key, object_key, file_id, size_bytes, sha256_hex, mime_type, verified_at)
         VALUES ({owner}, {volume_key}, {object_key}, {file_id}, {stored_size}, {sha256_hex}, {mime_type}, clock_timestamp())
         ON CONFLICT (user_id, volume_key, object_key) DO UPDATE
         SET file_id = EXCLUDED.file_id,
             size_bytes = EXCLUDED.size_bytes,
             sha256_hex = EXCLUDED.sha256_hex,
             mime_type = EXCLUDED.mime_type,
             verified_at = clock_timestamp()
         RETURNING id, volume_key, object_key, file_id, size_bytes, sha256_hex, mime_type,
                   floor(extract(epoch FROM verified_at))::bigint::text AS verified_at_unix,
                   floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to persist local volume object."))?;

    let summary = map_object_row(&saved)?;
    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::StorageCapabilities {
        owner,
    })
    .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "local".to_owned(),
        action: "stored".to_owned(),
        resource_id: saved.try_get("id")?,
    }
    .dispatch()
    .await;

    Ok(summary)
}

pub async fn read_object_download(
    user: &User,
    config: &LocalVolumeStorage,
    id: i64,
    range_header: Option<&str>,
) -> laravel::Result<LocalVolumeDownload> {
    let owner = identity::owner(user)?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let Some(obj) = LocalVolumeObject::find(id).await? else {
        return Err(laravel::abort_with(404, "Local volume object not found."));
    };
    if !user.can(LocalVolumeObjectPolicy::view, &obj).await? {
        return Err(laravel::abort_with(404, "Local volume object not found."));
    }

    let provider = LocalVolumeProvider::open(config).await?;
    if obj.volume_key != provider.volume_key() {
        return Err(laravel::abort_with(
            409,
            "Persistent volume marker does not match this object.",
        ));
    }

    let total_size = u64::try_from(obj.size_bytes).map_err(|_| laravel::abort_with(500, "Invalid file size."))?;
    let Some((start, end, is_partial)) = parse_byte_range(range_header, total_size) else {
        return Err(laravel::abort_with(416, "Requested range not satisfiable."));
    };

    let bytes = provider.read_object_range(owner, &obj.object_key, start, end).await?;

    Ok(LocalVolumeDownload {
        object_key: obj.object_key,
        mime_type: obj.mime_type,
        sha256_hex: obj.sha256_hex,
        total_size,
        start,
        end,
        is_partial,
        bytes,
    })
}

pub async fn delete_object(user: &User, config: &LocalVolumeStorage, id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let Some(obj) = LocalVolumeObject::find(id).await? else {
        return Err(laravel::abort_with(404, "Local volume object not found."));
    };
    if !user.can(LocalVolumeObjectPolicy::delete, &obj).await? {
        return Err(laravel::abort_with(404, "Local volume object not found."));
    }

    let provider = LocalVolumeProvider::open(config).await?;
    if obj.volume_key != provider.volume_key() {
        return Err(laravel::abort_with(
            409,
            "Persistent volume marker does not match this object.",
        ));
    }

    provider.delete_object(owner, &obj.object_key).await?;
    db::query!("DELETE FROM local_volume_objects WHERE id = {id} AND user_id = {owner}")
        .delete()
        .await?;

    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::StorageCapabilities {
        owner,
    })
    .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "local".to_owned(),
        action: "deleted".to_owned(),
        resource_id: id,
    }
    .dispatch()
    .await;
    Ok(())
}

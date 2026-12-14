use super::super::dto::{
    mesh::{AuthenticatedMeshDevice, validate_confined_transfer_path, validate_optional_sha256},
    mesh_index::{
        AgentPhotoBackupManifest, MeshIndexSearchQuery, MeshIndexedEntrySummary, MobileBackupPolicySummary,
        SyncMeshIndexDto, SyncMeshIndexReport, UpsertMobileBackupPolicyDto,
    },
};
use super::mesh;
use crate::domains::identity;
use crate::models::User;
use laravel::db;

const MAX_INDEX_BATCH: usize = 200;

fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '!' | '%' | '_' => {
                out.push('!');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn validate_mime(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if val.len() > 128 || val.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid MIME type in index payload."));
    }
    Ok(Some(val.to_ascii_lowercase()))
}

pub(crate) async fn sync_agent_index(
    device: AuthenticatedMeshDevice,
    dto: SyncMeshIndexDto,
) -> laravel::Result<SyncMeshIndexReport> {
    if dto.root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid root_id."));
    }
    if dto.upserts.len() > MAX_INDEX_BATCH || dto.deletes.len() > MAX_INDEX_BATCH {
        return Err(laravel::abort_with(
            422,
            "Index batch exceeds 200 upserts or 200 deletes per request.",
        ));
    }

    let root_row = db::query!(
        "SELECT allow_read
         FROM mesh_shared_roots
         WHERE id = {dto.root_id} AND device_id = {device.device_id} AND user_id = {device.user_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if !root_row.try_get::<bool>("allow_read")? {
        return Err(laravel::abort_with(
            403,
            "Shared root does not permit metadata indexing.",
        ));
    }

    struct NormalizedUpsert {
        relative_path: String,
        file_name: String,
        mime_type: Option<String>,
        size_bytes: i64,
        sha256_hex: Option<String>,
        modified_at_unix: i64,
        is_directory: bool,
    }

    let mut normalized_upserts = Vec::with_capacity(dto.upserts.len());
    for entry in &dto.upserts {
        let relative_path = validate_confined_transfer_path(&entry.relative_path)?;
        let file_name = relative_path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty() && s.chars().count() <= 255)
            .ok_or_else(|| laravel::abort_with(422, "Invalid indexed file name."))?
            .to_owned();
        if entry.size_bytes < 0 || entry.modified_at_unix < 0 {
            return Err(laravel::abort_with(
                422,
                "Indexed size_bytes and modified_at_unix must be non-negative.",
            ));
        }
        let mime_type = validate_mime(entry.mime_type.as_deref())?;
        let sha256_hex = validate_optional_sha256(entry.sha256_hex.as_deref())?;
        normalized_upserts.push(NormalizedUpsert {
            relative_path,
            file_name,
            mime_type,
            size_bytes: entry.size_bytes,
            sha256_hex,
            modified_at_unix: entry.modified_at_unix,
            is_directory: entry.is_directory,
        });
    }

    let mut normalized_deletes = Vec::with_capacity(dto.deletes.len());
    for del in &dto.deletes {
        normalized_deletes.push(validate_confined_transfer_path(del)?);
    }

    let upserted = normalized_upserts.len();
    let deleted = db::transaction(async |_| {
        let mut del_count = 0usize;
        for rel in &normalized_deletes {
            let n = db::query!(
                "DELETE FROM mesh_indexed_entries
                 WHERE user_id = {device.user_id} AND device_id = {device.device_id}
                   AND root_id = {dto.root_id} AND relative_path = {rel}"
            )
            .delete()
            .await?;
            del_count += usize::try_from(n).unwrap_or(0);
        }

        for item in &normalized_upserts {
            db::query!(
                "INSERT INTO mesh_indexed_entries (
                    user_id, device_id, root_id, relative_path, file_name,
                    mime_type, size_bytes, sha256_hex, modified_at_unix, is_directory, indexed_at
                 )
                 VALUES (
                    {device.user_id}, {device.device_id}, {dto.root_id}, {item.relative_path}, {item.file_name},
                    {item.mime_type}, {item.size_bytes}, {item.sha256_hex}, {item.modified_at_unix}, {item.is_directory}, clock_timestamp()
                 )
                 ON CONFLICT (root_id, relative_path) DO UPDATE
                   SET file_name = EXCLUDED.file_name,
                       mime_type = EXCLUDED.mime_type,
                       size_bytes = EXCLUDED.size_bytes,
                       sha256_hex = EXCLUDED.sha256_hex,
                       modified_at_unix = EXCLUDED.modified_at_unix,
                       is_directory = EXCLUDED.is_directory,
                       indexed_at = clock_timestamp()"
            )
            .insert()
            .await?;
        }

        db::query!(
            "UPDATE mesh_shared_roots
             SET last_synced_at = clock_timestamp(), updated_at = clock_timestamp()
             WHERE id = {dto.root_id} AND device_id = {device.device_id} AND user_id = {device.user_id}"
        )
        .update()
        .await?;

        Ok::<_, laravel::Error>(del_count)
    })
    .await?;

    Ok(SyncMeshIndexReport {
        root_id: dto.root_id.to_string(),
        upserted,
        deleted,
    })
}

pub async fn search_indexed_entries(
    user: &User,
    query: MeshIndexSearchQuery,
) -> laravel::Result<Vec<MeshIndexedEntrySummary>> {
    let owner = identity::owner(user)?;
    let online_window = mesh::DEVICE_ONLINE_THRESHOLD_SECONDS;
    let limit = query.limit.clamp(1, 100);
    let q_pattern = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", escape_like(s)));
    let mime_pattern = query
        .mime_prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("{}%", escape_like(s)));
    let device_filter = query.device_id.filter(|v| *v > 0);
    let root_filter = query.root_id.filter(|v| *v > 0);

    // Permission-aware filter: revoked devices and roots with allow_read = false are strictly excluded.
    let rows = db::query!(
        "SELECT e.id, e.device_id, d.name AS device_name, e.root_id, r.label AS root_label,
                e.relative_path, e.file_name, e.mime_type, e.size_bytes, e.sha256_hex,
                e.modified_at_unix, e.is_directory,
                floor(extract(epoch FROM e.indexed_at))::bigint::text AS indexed_at_unix,
                (d.last_seen_at IS NOT NULL
                 AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {online_window}::double precision)
                 AND d.connection_type <> 'offline') AS device_online,
                r.available AS root_available,
                (e.sha256_hex IS NOT NULL AND (
                    EXISTS (
                        SELECT 1 FROM storage_objects o
                        WHERE o.user_id = e.user_id
                          AND encode(o.sha256, 'hex') = e.sha256_hex
                          AND o.size_bytes = e.size_bytes
                    )
                    OR EXISTS (
                        SELECT 1 FROM s3_object_replicas sr
                        JOIN s3_storage_connections sc ON sc.id = sr.s3_connection_id AND sc.user_id = sr.user_id
                        WHERE sr.user_id = e.user_id
                          AND sc.enabled
                          AND encode(sr.sha256, 'hex') = e.sha256_hex
                          AND sr.size_bytes = e.size_bytes
                    )
                )) AS has_verified_backup_copy
         FROM mesh_indexed_entries e
         JOIN mesh_devices d ON d.id = e.device_id AND d.user_id = e.user_id
         JOIN mesh_shared_roots r ON r.id = e.root_id AND r.device_id = e.device_id AND r.user_id = e.user_id
         WHERE e.user_id = {owner}
           AND d.revoked_at IS NULL
           AND r.allow_read = true
           AND (CAST({device_filter} AS bigint) IS NULL OR e.device_id = {device_filter})
           AND (CAST({root_filter} AS bigint) IS NULL OR e.root_id = {root_filter})
           AND (CAST({q_pattern} AS text) IS NULL
                OR e.file_name ILIKE CAST({q_pattern} AS text) ESCAPE '!'
                OR e.relative_path ILIKE CAST({q_pattern} AS text) ESCAPE '!')
           AND (CAST({mime_pattern} AS text) IS NULL
                OR COALESCE(e.mime_type, '') ILIKE CAST({mime_pattern} AS text) ESCAPE '!')
           AND (NOT {query.only_online} OR (
                d.last_seen_at IS NOT NULL
                AND d.last_seen_at >= clock_timestamp() - make_interval(secs => {online_window}::double precision)
                AND d.connection_type <> 'offline'
                AND r.available = true
           ))
         ORDER BY e.modified_at_unix DESC, e.id DESC
         LIMIT {limit}"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let device_online: bool = r.try_get("device_online")?;
        let root_available: bool = r.try_get("root_available")?;
        out.push(MeshIndexedEntrySummary {
            id: r.try_get::<i64>("id")?.to_string(),
            device_id: r.try_get::<i64>("device_id")?.to_string(),
            device_name: r.try_get("device_name")?,
            root_id: r.try_get::<i64>("root_id")?.to_string(),
            root_label: r.try_get("root_label")?,
            relative_path: r.try_get("relative_path")?,
            file_name: r.try_get("file_name")?,
            mime_type: r.try_get("mime_type")?,
            size_bytes: r.try_get::<i64>("size_bytes")?.to_string(),
            sha256_hex: r.try_get("sha256_hex")?,
            modified_at_unix: r.try_get::<i64>("modified_at_unix")?.to_string(),
            is_directory: r.try_get("is_directory")?,
            indexed_at_unix: r.try_get("indexed_at_unix")?,
            device_online,
            root_available,
            content_reachable: device_online && root_available,
            has_verified_backup_copy: r.try_get("has_verified_backup_copy")?,
        });
    }
    Ok(out)
}

async fn load_mobile_policy_by_id(owner: i64, policy_id: i64) -> laravel::Result<MobileBackupPolicySummary> {
    let row = db::query!(
        "SELECT p.id, p.device_id, d.name AS device_name, p.source_root_id, r.label AS source_root_label,
                p.enabled, p.destination_kind,
                p.destination_telegram_session_id, p.destination_s3_connection_id,
                p.destination_mesh_device_id, p.destination_mesh_root_id,
                p.wifi_only, p.charging_only, p.min_battery_percent, p.include_videos,
                floor(extract(epoch FROM p.last_synced_at))::bigint::text AS last_synced_unix,
                (
                    SELECT COUNT(*)::bigint
                    FROM mesh_indexed_entries e
                    WHERE e.user_id = p.user_id
                      AND e.device_id = p.device_id
                      AND e.root_id = p.source_root_id
                      AND e.is_directory = false
                      AND (COALESCE(e.mime_type, '') LIKE 'image/%'
                           OR (p.include_videos AND COALESCE(e.mime_type, '') LIKE 'video/%'))
                      AND NOT (
                          e.sha256_hex IS NOT NULL AND (
                              EXISTS (
                                  SELECT 1 FROM storage_objects o
                                  WHERE o.user_id = e.user_id
                                    AND encode(o.sha256, 'hex') = e.sha256_hex
                                    AND o.size_bytes = e.size_bytes
                              )
                              OR EXISTS (
                                  SELECT 1 FROM s3_object_replicas sr
                                  JOIN s3_storage_connections sc ON sc.id = sr.s3_connection_id AND sc.user_id = sr.user_id
                                  WHERE sr.user_id = e.user_id
                                    AND sc.enabled
                                    AND encode(sr.sha256, 'hex') = e.sha256_hex
                                    AND sr.size_bytes = e.size_bytes
                              )
                          )
                      )
                ) AS pending_media_count
         FROM mesh_mobile_backup_policies p
         JOIN mesh_devices d ON d.id = p.device_id AND d.user_id = p.user_id
         JOIN mesh_shared_roots r ON r.id = p.source_root_id AND r.device_id = p.device_id AND r.user_id = p.user_id
         WHERE p.id = {policy_id} AND p.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    map_mobile_policy_row(&row)
}

fn map_mobile_policy_row(row: &laravel::db::Row) -> laravel::Result<MobileBackupPolicySummary> {
    Ok(MobileBackupPolicySummary {
        id: row.try_get::<i64>("id")?.to_string(),
        device_id: row.try_get::<i64>("device_id")?.to_string(),
        device_name: row.try_get("device_name")?,
        source_root_id: row.try_get::<i64>("source_root_id")?.to_string(),
        source_root_label: row.try_get("source_root_label")?,
        enabled: row.try_get("enabled")?,
        destination_kind: row.try_get("destination_kind")?,
        destination_telegram_session_id: row
            .try_get::<Option<i64>>("destination_telegram_session_id")?
            .map(|v| v.to_string()),
        destination_s3_connection_id: row
            .try_get::<Option<i64>>("destination_s3_connection_id")?
            .map(|v| v.to_string()),
        destination_mesh_device_id: row
            .try_get::<Option<i64>>("destination_mesh_device_id")?
            .map(|v| v.to_string()),
        destination_mesh_root_id: row
            .try_get::<Option<i64>>("destination_mesh_root_id")?
            .map(|v| v.to_string()),
        wifi_only: row.try_get("wifi_only")?,
        charging_only: row.try_get("charging_only")?,
        min_battery_percent: row.try_get("min_battery_percent")?,
        include_videos: row.try_get("include_videos")?,
        pending_media_count: row.try_get::<i64>("pending_media_count")?.to_string(),
        last_synced_unix: row.try_get("last_synced_unix")?,
    })
}

pub async fn upsert_mobile_backup_policy(
    user: &User,
    dto: UpsertMobileBackupPolicyDto,
) -> laravel::Result<MobileBackupPolicySummary> {
    let owner = identity::owner(user)?;
    if dto.device_id <= 0 || dto.source_root_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device_id or source_root_id."));
    }
    if !(5..=100).contains(&dto.min_battery_percent) {
        return Err(laravel::abort_with(
            422,
            "min_battery_percent must be between 5 and 100.",
        ));
    }

    let src_row = db::query!(
        "SELECT d.revoked_at IS NOT NULL AS revoked, r.allow_read
         FROM mesh_shared_roots r
         JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
         WHERE r.id = {dto.source_root_id} AND r.device_id = {dto.device_id} AND r.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if src_row.try_get::<bool>("revoked")? {
        return Err(laravel::abort_with(409, "Source Mesh device is revoked."));
    }
    if !src_row.try_get::<bool>("allow_read")? {
        return Err(laravel::abort_with(403, "Source root does not permit read access."));
    }

    let dest_kind = dto.destination_kind.trim().to_ascii_lowercase();
    let mut dst_tg: Option<i64> = None;
    let mut dst_s3: Option<i64> = None;
    let mut dst_mesh_dev: Option<i64> = None;
    let mut dst_mesh_root: Option<i64> = None;

    match dest_kind.as_str() {
        "telegram" => {
            let sid = dto
                .destination_telegram_session_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "destination_telegram_session_id is required."))?;
            let row = db::query!(
                "SELECT state, invalid_session_at IS NOT NULL AS is_invalid
                 FROM telegram_sessions
                 WHERE id = {sid} AND user_id = {owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
            if row.try_get::<String>("state")? != "authorized" || row.try_get::<bool>("is_invalid")? {
                return Err(laravel::abort_with(
                    409,
                    "Destination Telegram session is not authorized.",
                ));
            }
            dst_tg = Some(sid);
        }
        "s3" => {
            let cid = dto
                .destination_s3_connection_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "destination_s3_connection_id is required."))?;
            let row = db::query!("SELECT enabled FROM s3_storage_connections WHERE id = {cid} AND user_id = {owner}")
                .select_one()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            if !row.try_get::<bool>("enabled")? {
                return Err(laravel::abort_with(409, "Destination S3 connection is disabled."));
            }
            dst_s3 = Some(cid);
        }
        "mesh" => {
            let did = dto
                .destination_mesh_device_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "destination_mesh_device_id is required."))?;
            let rid = dto
                .destination_mesh_root_id
                .filter(|v| *v > 0)
                .ok_or_else(|| laravel::abort_with(422, "destination_mesh_root_id is required."))?;
            if rid == dto.source_root_id {
                return Err(laravel::abort_with(
                    422,
                    "Backup destination root cannot be the same as the source root.",
                ));
            }
            let row = db::query!(
                "SELECT d.revoked_at IS NOT NULL AS revoked, r.available, r.allow_write
                 FROM mesh_shared_roots r
                 JOIN mesh_devices d ON d.id = r.device_id AND d.user_id = r.user_id
                 WHERE r.id = {rid} AND r.device_id = {did} AND r.user_id = {owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
            if row.try_get::<bool>("revoked")? {
                return Err(laravel::abort_with(409, "Destination Mesh device is revoked."));
            }
            if !row.try_get::<bool>("available")? || !row.try_get::<bool>("allow_write")? {
                return Err(laravel::abort_with(
                    409,
                    "Destination Mesh root must be available and writable.",
                ));
            }
            dst_mesh_dev = Some(did);
            dst_mesh_root = Some(rid);
        }
        _ => {
            return Err(laravel::abort_with(
                422,
                "Invalid destination_kind (telegram, s3, or mesh).",
            ));
        }
    }

    let policy_id = db::query!(
        "INSERT INTO mesh_mobile_backup_policies (
            user_id, device_id, source_root_id, enabled, destination_kind,
            destination_telegram_session_id, destination_s3_connection_id,
            destination_mesh_device_id, destination_mesh_root_id,
            wifi_only, charging_only, min_battery_percent, include_videos, updated_at
         )
         VALUES (
            {owner}, {dto.device_id}, {dto.source_root_id}, {dto.enabled}, {dest_kind},
            {dst_tg}, {dst_s3}, {dst_mesh_dev}, {dst_mesh_root},
            {dto.wifi_only}, {dto.charging_only}, {dto.min_battery_percent}, {dto.include_videos}, clock_timestamp()
         )
         ON CONFLICT (user_id, device_id, source_root_id) DO UPDATE
           SET enabled = EXCLUDED.enabled,
               destination_kind = EXCLUDED.destination_kind,
               destination_telegram_session_id = EXCLUDED.destination_telegram_session_id,
               destination_s3_connection_id = EXCLUDED.destination_s3_connection_id,
               destination_mesh_device_id = EXCLUDED.destination_mesh_device_id,
               destination_mesh_root_id = EXCLUDED.destination_mesh_root_id,
               wifi_only = EXCLUDED.wifi_only,
               charging_only = EXCLUDED.charging_only,
               min_battery_percent = EXCLUDED.min_battery_percent,
               include_videos = EXCLUDED.include_videos,
               updated_at = clock_timestamp()
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to save mobile photo backup policy."))?;

    load_mobile_policy_by_id(owner, policy_id).await
}

pub async fn list_mobile_backup_policies(user: &User) -> laravel::Result<Vec<MobileBackupPolicySummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT p.id, p.device_id, d.name AS device_name, p.source_root_id, r.label AS source_root_label,
                p.enabled, p.destination_kind,
                p.destination_telegram_session_id, p.destination_s3_connection_id,
                p.destination_mesh_device_id, p.destination_mesh_root_id,
                p.wifi_only, p.charging_only, p.min_battery_percent, p.include_videos,
                floor(extract(epoch FROM p.last_synced_at))::bigint::text AS last_synced_unix,
                (
                    SELECT COUNT(*)::bigint
                    FROM mesh_indexed_entries e
                    WHERE e.user_id = p.user_id
                      AND e.device_id = p.device_id
                      AND e.root_id = p.source_root_id
                      AND e.is_directory = false
                      AND (COALESCE(e.mime_type, '') LIKE 'image/%'
                           OR (p.include_videos AND COALESCE(e.mime_type, '') LIKE 'video/%'))
                      AND NOT (
                          e.sha256_hex IS NOT NULL AND (
                              EXISTS (
                                  SELECT 1 FROM storage_objects o
                                  WHERE o.user_id = e.user_id
                                    AND encode(o.sha256, 'hex') = e.sha256_hex
                                    AND o.size_bytes = e.size_bytes
                              )
                              OR EXISTS (
                                  SELECT 1 FROM s3_object_replicas sr
                                  JOIN s3_storage_connections sc ON sc.id = sr.s3_connection_id AND sc.user_id = sr.user_id
                                  WHERE sr.user_id = e.user_id
                                    AND sc.enabled
                                    AND encode(sr.sha256, 'hex') = e.sha256_hex
                                    AND sr.size_bytes = e.size_bytes
                              )
                          )
                      )
                ) AS pending_media_count
         FROM mesh_mobile_backup_policies p
         JOIN mesh_devices d ON d.id = p.device_id AND d.user_id = p.user_id
         JOIN mesh_shared_roots r ON r.id = p.source_root_id AND r.device_id = p.device_id AND r.user_id = p.user_id
         WHERE p.user_id = {owner} AND d.revoked_at IS NULL
         ORDER BY p.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    rows.iter().map(map_mobile_policy_row).collect()
}

pub async fn delete_mobile_backup_policy(user: &User, policy_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if policy_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid policy identifier."));
    }
    let deleted = db::query!(
        "DELETE FROM mesh_mobile_backup_policies
         WHERE id = {policy_id} AND user_id = {owner}"
    )
    .delete()
    .await?;
    if deleted == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub(crate) async fn agent_photo_backup_manifest(
    device: AuthenticatedMeshDevice,
) -> laravel::Result<AgentPhotoBackupManifest> {
    let rows = db::query!(
        "SELECT p.id, p.device_id, d.name AS device_name, p.source_root_id, r.label AS source_root_label,
                p.enabled, p.destination_kind,
                p.destination_telegram_session_id, p.destination_s3_connection_id,
                p.destination_mesh_device_id, p.destination_mesh_root_id,
                p.wifi_only, p.charging_only, p.min_battery_percent, p.include_videos,
                floor(extract(epoch FROM p.last_synced_at))::bigint::text AS last_synced_unix,
                (
                    SELECT COUNT(*)::bigint
                    FROM mesh_indexed_entries e
                    WHERE e.user_id = p.user_id
                      AND e.device_id = p.device_id
                      AND e.root_id = p.source_root_id
                      AND e.is_directory = false
                      AND (COALESCE(e.mime_type, '') LIKE 'image/%'
                           OR (p.include_videos AND COALESCE(e.mime_type, '') LIKE 'video/%'))
                      AND NOT (
                          e.sha256_hex IS NOT NULL AND (
                              EXISTS (
                                  SELECT 1 FROM storage_objects o
                                  WHERE o.user_id = e.user_id
                                    AND encode(o.sha256, 'hex') = e.sha256_hex
                                    AND o.size_bytes = e.size_bytes
                              )
                              OR EXISTS (
                                  SELECT 1 FROM s3_object_replicas sr
                                  JOIN s3_storage_connections sc ON sc.id = sr.s3_connection_id AND sc.user_id = sr.user_id
                                  WHERE sr.user_id = e.user_id
                                    AND sc.enabled
                                    AND encode(sr.sha256, 'hex') = e.sha256_hex
                                    AND sr.size_bytes = e.size_bytes
                              )
                          )
                      )
                ) AS pending_media_count
         FROM mesh_mobile_backup_policies p
         JOIN mesh_devices d ON d.id = p.device_id AND d.user_id = p.user_id
         JOIN mesh_shared_roots r ON r.id = p.source_root_id AND r.device_id = p.device_id AND r.user_id = p.user_id
         WHERE p.device_id = {device.device_id}
           AND p.user_id = {device.user_id}
           AND p.enabled = true
           AND r.allow_read = true
         ORDER BY p.id DESC
         LIMIT 20"
    )
    .select()
    .await?;

    let policies: Vec<MobileBackupPolicySummary> =
        rows.iter().map(map_mobile_policy_row).collect::<laravel::Result<_>>()?;

    let sha_rows = db::query!(
        "SELECT DISTINCT digest FROM (
            SELECT encode(sha256, 'hex') AS digest
            FROM storage_objects
            WHERE user_id = {device.user_id}
            UNION
            SELECT encode(sr.sha256, 'hex') AS digest
            FROM s3_object_replicas sr
            JOIN s3_storage_connections sc ON sc.id = sr.s3_connection_id AND sc.user_id = sr.user_id
            WHERE sr.user_id = {device.user_id} AND sc.enabled
         ) t
         LIMIT 500"
    )
    .select()
    .await?;

    let mut backed_up_sha256_hex = Vec::with_capacity(sha_rows.len());
    for r in &sha_rows {
        backed_up_sha256_hex.push(r.try_get("digest")?);
    }

    Ok(AgentPhotoBackupManifest {
        policies,
        backed_up_sha256_hex,
    })
}

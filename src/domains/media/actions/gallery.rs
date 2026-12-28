//! Owner-scoped photo and video gallery queries and EXIF extraction over verified non-protected catalog objects.
use crate::config::SpoolStorage;
use crate::domains::identity;
use crate::domains::media::dto::gallery::{
    ExtractGalleryExifResponse, GalleryExifSummary, GalleryItemSummary, GalleryListQuery, GalleryListResponse,
    validate_gallery_kind, validate_gallery_month,
};
use crate::domains::media::dto::library::normalize_pagination;
use crate::domains::media::services::exif as exif_svc;
use crate::domains::transfers::qos;
use crate::models::{GalleryAlbum, User};
use laravel::db;

fn map_exif(row: &laravel::db::Row) -> laravel::Result<Option<GalleryExifSummary>> {
    let Some(_obj_id) = row.try_get::<Option<i64>>("exif_object_id")? else {
        return Ok(None);
    };
    Ok(Some(GalleryExifSummary {
        width: row.try_get("exif_width")?,
        height: row.try_get("exif_height")?,
        orientation: row.try_get("exif_orientation")?,
        taken_at_unix: row.try_get("taken_at_unix")?,
        camera_make: row.try_get("exif_camera_make")?,
        camera_model: row.try_get("exif_camera_model")?,
        lens_model: row.try_get("exif_lens_model")?,
        iso: row.try_get("exif_iso")?,
        f_number: row.try_get("exif_f_number")?,
        exposure_time: row.try_get("exif_exposure_time")?,
        focal_length_mm: row.try_get("exif_focal_length_mm")?,
        gps_latitude: row.try_get("exif_gps_latitude")?,
        gps_longitude: row.try_get("exif_gps_longitude")?,
    }))
}

fn map_item(row: &laravel::db::Row) -> laravel::Result<GalleryItemSummary> {
    let id = row.try_get::<i64>("id")?.to_string();
    let album_ids_json: String = row.try_get("album_ids_json")?;
    let album_ids: Vec<String> = serde_json::from_str(&album_ids_json)?;
    let taken_at_unix: Option<String> = row.try_get("taken_at_unix")?;
    let exif = map_exif(row)?;
    Ok(GalleryItemSummary {
        preview_url: format!("/files/{id}/preview"),
        download_url: format!("/files/{id}/download"),
        id,
        name: row.try_get("name")?,
        mime_type: row.try_get("mime_type")?,
        size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
        favorite: row.try_get("favorite")?,
        created_at_unix: row.try_get("created_at_unix")?,
        taken_at_unix,
        current_version: row.try_get("current_version")?,
        sha256: row.try_get("sha256")?,
        exif,
        album_ids,
    })
}

pub(super) async fn ensure_gallery_eligible_file(owner: i64, file_id: i64) -> laravel::Result<(i64, String)> {
    let row = db::query!(
        "WITH RECURSIVE visible AS (
            SELECT id, 1 AS depth FROM directories
            WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
            UNION ALL
            SELECT d.id, v.depth + 1 FROM directories d
            JOIN visible v ON d.parent_id = v.id
            WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
         )
         SELECT o.id AS object_id, o.mime_type
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE f.id = {file_id}
           AND f.user_id = {owner}
           AND f.deleted_at IS NULL
           AND o.verified_at IS NOT NULL
           AND t.state = 'completed'
           AND t.verified_bytes = o.size_bytes
           AND t.total_bytes = o.size_bytes
           AND t.verified_digest = o.sha256
           AND t.source_digest = o.sha256
           AND t.destination_verified_at = o.verified_at
           AND t.file_identifier IS NOT NULL
           AND t.protected_header IS NULL
           AND t.protected_metadata IS NULL
           AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
           AND NOT EXISTS(
                SELECT 1 FROM managed_telegram_inbox_receipts r
                WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected
           )
           AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
           AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')"
    )
    .select_one()
    .await?;

    let Some(row) = row else {
        return Err(laravel::abort_with(
            422,
            "Only verified photos and videos can be added to a gallery album.",
        ));
    };
    Ok((row.try_get("object_id")?, row.try_get("mime_type")?))
}

pub async fn list_gallery_items(user: &User, query: GalleryListQuery) -> laravel::Result<GalleryListResponse> {
    let owner = identity::owner(user)?;
    let owner_u64 = u64::try_from(owner).map_err(|_| laravel::abort_with(400, "Invalid owner."))?;
    let kind = validate_gallery_kind(query.kind.as_deref())?;
    let month = validate_gallery_month(query.month.as_deref())?;
    let (page, per_page, offset) = normalize_pagination(query.page, query.per_page)?;
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let camera = query
        .camera
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let favorite = query.favorite;

    if let Some(album_id) = query.album_id {
        if album_id <= 0 {
            return Err(laravel::abort_with(422, "Invalid identifier."));
        }
        let exists = GalleryAlbum::query()
            .filter(GalleryAlbum::id.eq(album_id) & GalleryAlbum::user_id.eq(owner_u64))
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort_with(404, "Gallery album unavailable."));
        }
    }

    let (total, rows) = if let Some(album_id) = query.album_id {
        let total = db::query!(
            "WITH RECURSIVE visible AS (
                SELECT id, 1 AS depth FROM directories
                WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
                UNION ALL
                SELECT d.id, v.depth + 1 FROM directories d
                JOIN visible v ON d.parent_id = v.id
                WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
             )
             SELECT count(*)::bigint
             FROM files f
             JOIN gallery_album_items gai ON gai.file_id = f.id AND gai.album_id = {album_id}
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             LEFT JOIN media_object_exif e ON e.object_id = o.id AND e.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND o.verified_at IS NOT NULL
               AND t.state = 'completed'
               AND t.verified_bytes = o.size_bytes
               AND t.total_bytes = o.size_bytes
               AND t.verified_digest = o.sha256
               AND t.source_digest = o.sha256
               AND t.destination_verified_at = o.verified_at
               AND t.file_identifier IS NOT NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
               AND NOT EXISTS(
                    SELECT 1 FROM managed_telegram_inbox_receipts r
                    WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected
               )
               AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
               AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')
               AND ({kind}::text IS NULL
                    OR ({kind}::text = 'image' AND o.mime_type LIKE 'image/%')
                    OR ({kind}::text = 'video' AND o.mime_type LIKE 'video/%'))
               AND ({favorite}::boolean IS NULL OR NOT {favorite}::boolean OR f.favorite)
               AND ({month}::text IS NULL OR to_char(COALESCE(e.taken_at, f.created_at) AT TIME ZONE 'UTC', 'YYYY-MM') = {month}::text)
               AND ({camera}::text IS NULL OR strpos(roxi_search_normalize(COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '') || ' ' || COALESCE(e.lens_model, '')), roxi_search_normalize({camera}::text)) > 0)
               AND ({q}::text IS NULL OR strpos(roxi_search_normalize(f.name || ' ' || COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '')), roxi_search_normalize({q}::text)) > 0)"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

        let rows = db::query!(
            "WITH RECURSIVE visible AS (
                SELECT id, 1 AS depth FROM directories
                WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
                UNION ALL
                SELECT d.id, v.depth + 1 FROM directories d
                JOIN visible v ON d.parent_id = v.id
                WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
             )
             SELECT f.id, f.name, o.mime_type, o.size_bytes, f.favorite,
                    f.current_version, encode(o.sha256, 'hex') AS sha256,
                    floor(extract(epoch from f.created_at))::bigint::text AS created_at_unix,
                    floor(extract(epoch from e.taken_at))::bigint::text AS taken_at_unix,
                    e.object_id AS exif_object_id,
                    e.width AS exif_width,
                    e.height AS exif_height,
                    e.orientation AS exif_orientation,
                    e.camera_make AS exif_camera_make,
                    e.camera_model AS exif_camera_model,
                    e.lens_model AS exif_lens_model,
                    e.iso AS exif_iso,
                    e.f_number AS exif_f_number,
                    e.exposure_time AS exif_exposure_time,
                    e.focal_length_mm AS exif_focal_length_mm,
                    e.gps_latitude AS exif_gps_latitude,
                    e.gps_longitude AS exif_gps_longitude,
                    COALESCE(
                        (SELECT json_agg(ai.album_id::text ORDER BY ai.album_id)
                         FROM gallery_album_items ai
                         JOIN gallery_albums ga ON ga.id = ai.album_id AND ga.user_id = f.user_id
                         WHERE ai.file_id = f.id),
                        '[]'::json
                    )::text AS album_ids_json
             FROM files f
             JOIN gallery_album_items gai ON gai.file_id = f.id AND gai.album_id = {album_id}
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             LEFT JOIN media_object_exif e ON e.object_id = o.id AND e.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND o.verified_at IS NOT NULL
               AND t.state = 'completed'
               AND t.verified_bytes = o.size_bytes
               AND t.total_bytes = o.size_bytes
               AND t.verified_digest = o.sha256
               AND t.source_digest = o.sha256
               AND t.destination_verified_at = o.verified_at
               AND t.file_identifier IS NOT NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
               AND NOT EXISTS(
                    SELECT 1 FROM managed_telegram_inbox_receipts r
                    WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected
               )
               AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
               AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')
               AND ({kind}::text IS NULL
                    OR ({kind}::text = 'image' AND o.mime_type LIKE 'image/%')
                    OR ({kind}::text = 'video' AND o.mime_type LIKE 'video/%'))
               AND ({favorite}::boolean IS NULL OR NOT {favorite}::boolean OR f.favorite)
               AND ({month}::text IS NULL OR to_char(COALESCE(e.taken_at, f.created_at) AT TIME ZONE 'UTC', 'YYYY-MM') = {month}::text)
               AND ({camera}::text IS NULL OR strpos(roxi_search_normalize(COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '') || ' ' || COALESCE(e.lens_model, '')), roxi_search_normalize({camera}::text)) > 0)
               AND ({q}::text IS NULL OR strpos(roxi_search_normalize(f.name || ' ' || COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '')), roxi_search_normalize({q}::text)) > 0)
             ORDER BY gai.position ASC, COALESCE(e.taken_at, f.created_at) DESC, f.id DESC
             LIMIT {per_page} OFFSET {offset}"
        )
        .select()
        .await?;
        (total, rows)
    } else {
        let total = db::query!(
            "WITH RECURSIVE visible AS (
                SELECT id, 1 AS depth FROM directories
                WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
                UNION ALL
                SELECT d.id, v.depth + 1 FROM directories d
                JOIN visible v ON d.parent_id = v.id
                WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
             )
             SELECT count(*)::bigint
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             LEFT JOIN media_object_exif e ON e.object_id = o.id AND e.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND o.verified_at IS NOT NULL
               AND t.state = 'completed'
               AND t.verified_bytes = o.size_bytes
               AND t.total_bytes = o.size_bytes
               AND t.verified_digest = o.sha256
               AND t.source_digest = o.sha256
               AND t.destination_verified_at = o.verified_at
               AND t.file_identifier IS NOT NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
               AND NOT EXISTS(
                    SELECT 1 FROM managed_telegram_inbox_receipts r
                    WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected
               )
               AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
               AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')
               AND ({kind}::text IS NULL
                    OR ({kind}::text = 'image' AND o.mime_type LIKE 'image/%')
                    OR ({kind}::text = 'video' AND o.mime_type LIKE 'video/%'))
               AND ({favorite}::boolean IS NULL OR NOT {favorite}::boolean OR f.favorite)
               AND ({month}::text IS NULL OR to_char(COALESCE(e.taken_at, f.created_at) AT TIME ZONE 'UTC', 'YYYY-MM') = {month}::text)
               AND ({camera}::text IS NULL OR strpos(roxi_search_normalize(COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '') || ' ' || COALESCE(e.lens_model, '')), roxi_search_normalize({camera}::text)) > 0)
               AND ({q}::text IS NULL OR strpos(roxi_search_normalize(f.name || ' ' || COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '')), roxi_search_normalize({q}::text)) > 0)"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

        let rows = db::query!(
            "WITH RECURSIVE visible AS (
                SELECT id, 1 AS depth FROM directories
                WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
                UNION ALL
                SELECT d.id, v.depth + 1 FROM directories d
                JOIN visible v ON d.parent_id = v.id
                WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
             )
             SELECT f.id, f.name, o.mime_type, o.size_bytes, f.favorite,
                    f.current_version, encode(o.sha256, 'hex') AS sha256,
                    floor(extract(epoch from f.created_at))::bigint::text AS created_at_unix,
                    floor(extract(epoch from e.taken_at))::bigint::text AS taken_at_unix,
                    e.object_id AS exif_object_id,
                    e.width AS exif_width,
                    e.height AS exif_height,
                    e.orientation AS exif_orientation,
                    e.camera_make AS exif_camera_make,
                    e.camera_model AS exif_camera_model,
                    e.lens_model AS exif_lens_model,
                    e.iso AS exif_iso,
                    e.f_number AS exif_f_number,
                    e.exposure_time AS exif_exposure_time,
                    e.focal_length_mm AS exif_focal_length_mm,
                    e.gps_latitude AS exif_gps_latitude,
                    e.gps_longitude AS exif_gps_longitude,
                    COALESCE(
                        (SELECT json_agg(ai.album_id::text ORDER BY ai.album_id)
                         FROM gallery_album_items ai
                         JOIN gallery_albums ga ON ga.id = ai.album_id AND ga.user_id = f.user_id
                         WHERE ai.file_id = f.id),
                        '[]'::json
                    )::text AS album_ids_json
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             LEFT JOIN media_object_exif e ON e.object_id = o.id AND e.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND o.verified_at IS NOT NULL
               AND t.state = 'completed'
               AND t.verified_bytes = o.size_bytes
               AND t.total_bytes = o.size_bytes
               AND t.verified_digest = o.sha256
               AND t.source_digest = o.sha256
               AND t.destination_verified_at = o.verified_at
               AND t.file_identifier IS NOT NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
               AND NOT EXISTS(
                    SELECT 1 FROM managed_telegram_inbox_receipts r
                    WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected
               )
               AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
               AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')
               AND ({kind}::text IS NULL
                    OR ({kind}::text = 'image' AND o.mime_type LIKE 'image/%')
                    OR ({kind}::text = 'video' AND o.mime_type LIKE 'video/%'))
               AND ({favorite}::boolean IS NULL OR NOT {favorite}::boolean OR f.favorite)
               AND ({month}::text IS NULL OR to_char(COALESCE(e.taken_at, f.created_at) AT TIME ZONE 'UTC', 'YYYY-MM') = {month}::text)
               AND ({camera}::text IS NULL OR strpos(roxi_search_normalize(COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '') || ' ' || COALESCE(e.lens_model, '')), roxi_search_normalize({camera}::text)) > 0)
               AND ({q}::text IS NULL OR strpos(roxi_search_normalize(f.name || ' ' || COALESCE(e.camera_make, '') || ' ' || COALESCE(e.camera_model, '')), roxi_search_normalize({q}::text)) > 0)
             ORDER BY COALESCE(e.taken_at, f.created_at) DESC, f.id DESC
             LIMIT {per_page} OFFSET {offset}"
        )
        .select()
        .await?;
        (total, rows)
    };

    let data: Vec<GalleryItemSummary> = rows.iter().map(map_item).collect::<laravel::Result<_>>()?;
    let has_more = offset.saturating_add(i64::try_from(data.len()).unwrap_or(0)) < total;
    Ok(GalleryListResponse {
        data,
        total,
        page,
        per_page,
        has_more,
    })
}

async fn load_exif_summary(owner: i64, object_id: i64) -> laravel::Result<Option<GalleryExifSummary>> {
    let row = db::query!(
        "SELECT object_id AS exif_object_id,
                width AS exif_width,
                height AS exif_height,
                orientation AS exif_orientation,
                floor(extract(epoch from taken_at))::bigint::text AS taken_at_unix,
                camera_make AS exif_camera_make,
                camera_model AS exif_camera_model,
                lens_model AS exif_lens_model,
                iso AS exif_iso,
                f_number AS exif_f_number,
                exposure_time AS exif_exposure_time,
                focal_length_mm AS exif_focal_length_mm,
                gps_latitude AS exif_gps_latitude,
                gps_longitude AS exif_gps_longitude
         FROM media_object_exif
         WHERE object_id = {object_id} AND user_id = {owner}"
    )
    .select_one()
    .await?;

    match row {
        Some(r) => map_exif(&r),
        None => Ok(None),
    }
}

pub async fn extract_item_exif(
    user: &User,
    file_id: i64,
    spool: &SpoolStorage,
) -> laravel::Result<ExtractGalleryExifResponse> {
    let owner = identity::owner(user)?;
    let row = db::query!(
        "WITH RECURSIVE visible AS (
            SELECT id, 1 AS depth FROM directories
            WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
            UNION ALL
            SELECT d.id, v.depth + 1 FROM directories d
            JOIN visible v ON d.parent_id = v.id
            WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
         )
         SELECT o.id AS object_id, o.mime_type
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE f.id = {file_id}
           AND f.user_id = {owner}
           AND f.deleted_at IS NULL
           AND o.verified_at IS NOT NULL
           AND t.state = 'completed'
           AND t.verified_bytes = o.size_bytes
           AND t.total_bytes = o.size_bytes
           AND t.verified_digest = o.sha256
           AND t.source_digest = o.sha256
           AND t.destination_verified_at = o.verified_at
           AND t.file_identifier IS NOT NULL
           AND t.protected_header IS NULL
           AND t.protected_metadata IS NULL
           AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id = o.id AND r.user_id = o.user_id)
           AND NOT EXISTS(
                SELECT 1 FROM managed_telegram_inbox_receipts r
                WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected
           )
           AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let object_id: i64 = row.try_get("object_id")?;
    let mime_type: String = row.try_get("mime_type")?;
    if !mime_type.starts_with("image/") || mime_type.eq_ignore_ascii_case("image/svg+xml") {
        return Err(laravel::abort_with(
            422,
            "EXIF extraction is only supported for images.",
        ));
    }

    if let Some(existing) = load_exif_summary(owner, object_id).await? {
        return Ok(ExtractGalleryExifResponse {
            file_id: file_id.to_string(),
            exif: Some(existing),
            extracted: false,
        });
    }

    let source = spool
        .open()?
        .verified_source_for(owner, object_id, qos::ReadClass::Interactive)
        .await
        .map_err(|_| {
            laravel::abort_with(
                503,
                "Verified source unavailable. Prepare download and retry when ready.",
            )
        })?;

    let target = source.size.min(exif_svc::MAX_EXIF_INSPECT_BYTES as u64);
    let mut bytes = Vec::with_capacity(usize::try_from(target).unwrap_or(0));
    while (bytes.len() as u64) < target {
        let chunk = source.read_next(bytes.len() as u64, target).await?;
        if chunk.is_empty() {
            break;
        }
        bytes.extend_from_slice(&chunk);
    }

    let parsed = exif_svc::extract_image_metadata(&bytes, &mime_type);
    if !parsed.is_empty() {
        let width = parsed.width;
        let height = parsed.height;
        let orientation = parsed.orientation;
        let taken_at = parsed.taken_at.as_deref();
        let camera_make = parsed.camera_make.as_deref();
        let camera_model = parsed.camera_model.as_deref();
        let lens_model = parsed.lens_model.as_deref();
        let iso = parsed.iso;
        let f_number = parsed.f_number;
        let exposure_time = parsed.exposure_time.as_deref();
        let focal_length_mm = parsed.focal_length_mm;
        let gps_latitude = parsed.gps_latitude;
        let gps_longitude = parsed.gps_longitude;
        db::query!(
            "INSERT INTO media_object_exif (
                object_id, user_id, width, height, orientation, taken_at,
                camera_make, camera_model, lens_model, iso, f_number,
                exposure_time, focal_length_mm, gps_latitude, gps_longitude
             )
             SELECT o.id, o.user_id, {width}, {height}, {orientation}, CAST({taken_at} AS timestamptz),
                    {camera_make}, {camera_model}, {lens_model}, {iso}, {f_number},
                    {exposure_time}, {focal_length_mm}, {gps_latitude}, {gps_longitude}
             FROM storage_objects o
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE o.id = {object_id}
               AND o.user_id = {owner}
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
             ON CONFLICT (object_id) DO NOTHING"
        )
        .insert()
        .await?;
    }

    let exif = load_exif_summary(owner, object_id).await?;
    Ok(ExtractGalleryExifResponse {
        file_id: file_id.to_string(),
        exif,
        extracted: true,
    })
}

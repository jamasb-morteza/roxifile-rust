//! Owner-scoped photo and video gallery queries over verified non-protected catalog objects.
use crate::domains::identity;
use crate::domains::media::dto::gallery::{
    GalleryItemSummary, GalleryListQuery, GalleryListResponse, validate_gallery_kind,
};
use crate::domains::media::dto::library::normalize_pagination;
use crate::models::User;
use laravel::db;

fn map_item(row: &laravel::db::Row) -> laravel::Result<GalleryItemSummary> {
    let id = row.try_get::<i64>("id")?.to_string();
    Ok(GalleryItemSummary {
        preview_url: format!("/files/{id}/preview"),
        download_url: format!("/files/{id}/download"),
        id,
        name: row.try_get("name")?,
        mime_type: row.try_get("mime_type")?,
        size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
        favorite: row.try_get("favorite")?,
        created_at_unix: row.try_get("created_at_unix")?,
        current_version: row.try_get("current_version")?,
        sha256: row.try_get("sha256")?,
    })
}

pub async fn list_gallery_items(user: &User, query: GalleryListQuery) -> laravel::Result<GalleryListResponse> {
    let owner = identity::owner(user)?;
    let kind = validate_gallery_kind(query.kind.as_deref())?;
    let (page, per_page, offset) = normalize_pagination(query.page, query.per_page)?;
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let favorite = query.favorite;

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
           AND ({q}::text IS NULL OR strpos(roxi_search_normalize(f.name), roxi_search_normalize({q}::text)) > 0)"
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
                floor(extract(epoch from f.created_at))::bigint::text AS created_at_unix
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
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
           AND ({q}::text IS NULL OR strpos(roxi_search_normalize(f.name), roxi_search_normalize({q}::text)) > 0)
         ORDER BY f.created_at DESC, f.id DESC
         LIMIT {per_page} OFFSET {offset}"
    )
    .select()
    .await?;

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

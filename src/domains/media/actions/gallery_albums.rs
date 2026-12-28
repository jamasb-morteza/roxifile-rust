//! Owner-scoped persistent gallery albums; removing items or deleting albums never deletes catalog files.
use crate::domains::identity;
use crate::domains::media::actions::gallery::ensure_gallery_eligible_file;
use crate::domains::media::dto::gallery::{
    CreateGalleryAlbumInput, GalleryAlbumListResponse, GalleryAlbumSummary, MutateGalleryAlbumItemsResponse,
    UpdateGalleryAlbumInput, validate_album_description, validate_album_name,
};
use crate::models::{GalleryAlbum, GalleryAlbumPolicy, User};
use laravel::auth::Authorizable;
use laravel::db;
use std::collections::HashSet;

const MAX_BATCH_ITEMS: usize = 200;

fn map_album(row: &laravel::db::Row) -> laravel::Result<GalleryAlbumSummary> {
    let id = row.try_get::<i64>("id")?.to_string();
    let cover_file_id: Option<i64> = row.try_get("resolved_cover_file_id")?;
    let cover_preview_url = cover_file_id.map(|fid| format!("/files/{fid}/preview"));
    Ok(GalleryAlbumSummary {
        id,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        cover_file_id: cover_file_id.map(|fid| fid.to_string()),
        cover_preview_url,
        item_count: row.try_get("item_count")?,
        created_at_unix: row.try_get("created_at_unix")?,
        updated_at_unix: row.try_get("updated_at_unix")?,
    })
}

async fn load_album_summary(owner: i64, album_id: i64) -> laravel::Result<GalleryAlbumSummary> {
    let row = db::query!(
        "WITH RECURSIVE visible AS (
            SELECT id, 1 AS depth FROM directories
            WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
            UNION ALL
            SELECT d.id, v.depth + 1 FROM directories d
            JOIN visible v ON d.parent_id = v.id
            WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
         )
         SELECT a.id, a.name, a.description,
                floor(extract(epoch from a.created_at))::bigint::text AS created_at_unix,
                floor(extract(epoch from a.updated_at))::bigint::text AS updated_at_unix,
                COALESCE(
                    (SELECT f.id
                     FROM files f
                     JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                     JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                     WHERE f.id = a.cover_file_id
                       AND f.user_id = a.user_id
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
                       AND NOT EXISTS(SELECT 1 FROM managed_telegram_inbox_receipts r WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected)
                       AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
                       AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')),
                    (SELECT ai.file_id
                     FROM gallery_album_items ai
                     JOIN files f ON f.id = ai.file_id AND f.user_id = a.user_id
                     JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                     JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                     WHERE ai.album_id = a.id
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
                       AND NOT EXISTS(SELECT 1 FROM managed_telegram_inbox_receipts r WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected)
                       AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
                       AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')
                     ORDER BY ai.position ASC, ai.file_id ASC
                     LIMIT 1)
                ) AS resolved_cover_file_id,
                (SELECT count(*)::bigint
                 FROM gallery_album_items ai
                 JOIN files f ON f.id = ai.file_id AND f.user_id = a.user_id
                 JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                 JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                 WHERE ai.album_id = a.id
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
                   AND NOT EXISTS(SELECT 1 FROM managed_telegram_inbox_receipts r WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected)
                   AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
                   AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')) AS item_count
         FROM gallery_albums a
         WHERE a.id = {album_id} AND a.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Gallery album unavailable."))?;

    map_album(&row)
}

fn dedupe_file_ids(file_ids: Vec<i64>) -> laravel::Result<Vec<i64>> {
    if file_ids.len() > MAX_BATCH_ITEMS {
        return Err(laravel::abort_with(422, "Too many gallery items in one request."));
    }
    let mut seen = HashSet::with_capacity(file_ids.len());
    let mut out = Vec::with_capacity(file_ids.len());
    for fid in file_ids {
        if fid <= 0 {
            return Err(laravel::abort_with(422, "Invalid identifier."));
        }
        if seen.insert(fid) {
            out.push(fid);
        }
    }
    Ok(out)
}

fn map_unique_error(err: laravel::Error) -> laravel::Error {
    let msg = err.to_string();
    if msg.contains("gallery_albums_user_name_unique") || msg.contains("23505") {
        laravel::abort_with(422, "An album with this name already exists.")
    } else {
        err
    }
}

pub async fn list_albums(user: &User) -> laravel::Result<GalleryAlbumListResponse> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "WITH RECURSIVE visible AS (
            SELECT id, 1 AS depth FROM directories
            WHERE user_id = {owner} AND parent_id IS NULL AND deleted_at IS NULL
            UNION ALL
            SELECT d.id, v.depth + 1 FROM directories d
            JOIN visible v ON d.parent_id = v.id
            WHERE d.user_id = {owner} AND d.deleted_at IS NULL AND v.depth < 64
         )
         SELECT a.id, a.name, a.description,
                floor(extract(epoch from a.created_at))::bigint::text AS created_at_unix,
                floor(extract(epoch from a.updated_at))::bigint::text AS updated_at_unix,
                COALESCE(
                    (SELECT f.id
                     FROM files f
                     JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                     JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                     WHERE f.id = a.cover_file_id
                       AND f.user_id = a.user_id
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
                       AND NOT EXISTS(SELECT 1 FROM managed_telegram_inbox_receipts r WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected)
                       AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
                       AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')),
                    (SELECT ai.file_id
                     FROM gallery_album_items ai
                     JOIN files f ON f.id = ai.file_id AND f.user_id = a.user_id
                     JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                     JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                     WHERE ai.album_id = a.id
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
                       AND NOT EXISTS(SELECT 1 FROM managed_telegram_inbox_receipts r WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected)
                       AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
                       AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')
                     ORDER BY ai.position ASC, ai.file_id ASC
                     LIMIT 1)
                ) AS resolved_cover_file_id,
                (SELECT count(*)::bigint
                 FROM gallery_album_items ai
                 JOIN files f ON f.id = ai.file_id AND f.user_id = a.user_id
                 JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                 JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                 WHERE ai.album_id = a.id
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
                   AND NOT EXISTS(SELECT 1 FROM managed_telegram_inbox_receipts r WHERE r.file_id = f.id AND r.user_id = f.user_id AND NOT r.gallery_projected)
                   AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id = f.directory_id))
                   AND (o.mime_type LIKE 'image/%' OR o.mime_type LIKE 'video/%')) AS item_count
         FROM gallery_albums a
         WHERE a.user_id = {owner}
         ORDER BY a.updated_at DESC, a.id DESC"
    )
    .select()
    .await?;

    let data: Vec<GalleryAlbumSummary> = rows.iter().map(map_album).collect::<laravel::Result<_>>()?;
    Ok(GalleryAlbumListResponse { data })
}

pub async fn create_album(user: &User, input: CreateGalleryAlbumInput) -> laravel::Result<GalleryAlbumSummary> {
    let owner = identity::owner(user)?;
    let owner_u64 = u64::try_from(owner).map_err(|_| laravel::abort_with(400, "Invalid owner."))?;
    let name = validate_album_name(&input.name)?;
    let description = validate_album_description(input.description.as_deref())?;
    let file_ids = dedupe_file_ids(input.file_ids)?;

    let dup = GalleryAlbum::query()
        .filter(GalleryAlbum::user_id.eq(owner_u64) & GalleryAlbum::name.eq(name.clone()))
        .exists()
        .await?;
    if dup {
        return Err(laravel::abort_with(422, "An album with this name already exists."));
    }

    let album_id = db::transaction(async |_| {
        if let Some(cover_id) = input.cover_file_id {
            if cover_id <= 0 {
                return Err(laravel::abort_with(422, "Invalid identifier."));
            }
            ensure_gallery_eligible_file(owner, cover_id).await?;
        }
        for &fid in &file_ids {
            ensure_gallery_eligible_file(owner, fid).await?;
        }

        let cover = input.cover_file_id;
        let row = db::query!(
            "INSERT INTO gallery_albums (user_id, name, description, cover_file_id)
             VALUES ({owner}, {name}, {description}, {cover})
             RETURNING id"
        )
        .insert_returning()
        .await
        .map_err(map_unique_error)?
        .ok_or_else(|| laravel::abort_with(500, "Album creation failed."))?;
        let album_id: i64 = row.try_get("id")?;

        for (idx, fid) in file_ids.iter().enumerate() {
            let pos = i32::try_from(idx).unwrap_or(i32::MAX);
            db::query!(
                "INSERT INTO gallery_album_items (album_id, file_id, position)
                 VALUES ({album_id}, {fid}, {pos})
                 ON CONFLICT (album_id, file_id) DO NOTHING"
            )
            .insert()
            .await?;
        }

        Ok::<_, laravel::Error>(album_id)
    })
    .await?;

    load_album_summary(owner, album_id).await
}

pub async fn update_album(
    user: &User,
    album_id: i64,
    input: UpdateGalleryAlbumInput,
) -> laravel::Result<GalleryAlbumSummary> {
    let owner = identity::owner(user)?;
    if album_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let Some(album) = GalleryAlbum::query()
        .filter(GalleryAlbum::id.eq(album_id))
        .first()
        .await?
    else {
        return Err(laravel::abort_with(404, "Gallery album unavailable."));
    };
    if !user.can(GalleryAlbumPolicy::update, &album).await? {
        return Err(laravel::abort_with(404, "Gallery album unavailable."));
    }

    let next_name = match input.name {
        Some(raw) => validate_album_name(&raw)?,
        None => album.name.clone(),
    };
    let next_desc = match input.description {
        Some(raw) => validate_album_description(Some(&raw))?,
        None => album.description.clone(),
    };

    if next_name != album.name {
        let dup = GalleryAlbum::query()
            .filter(
                GalleryAlbum::user_id.eq(user.id)
                    & GalleryAlbum::name.eq(next_name.clone())
                    & GalleryAlbum::id.ne(album_id),
            )
            .exists()
            .await?;
        if dup {
            return Err(laravel::abort_with(422, "An album with this name already exists."));
        }
    }

    let next_cover = match input.cover_file_id {
        None => album.cover_file_id,
        Some(None) => None,
        Some(Some(fid)) => {
            if fid <= 0 {
                return Err(laravel::abort_with(422, "Invalid identifier."));
            }
            ensure_gallery_eligible_file(owner, fid).await?;
            Some(fid)
        }
    };

    db::query!(
        "UPDATE gallery_albums
         SET name = {next_name},
             description = {next_desc},
             cover_file_id = {next_cover},
             updated_at = clock_timestamp()
         WHERE id = {album_id} AND user_id = {owner}"
    )
    .update()
    .await
    .map_err(map_unique_error)?;

    load_album_summary(owner, album_id).await
}

pub async fn delete_album(user: &User, album_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if album_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let Some(album) = GalleryAlbum::query()
        .filter(GalleryAlbum::id.eq(album_id))
        .first()
        .await?
    else {
        return Err(laravel::abort_with(404, "Gallery album unavailable."));
    };
    if !user.can(GalleryAlbumPolicy::delete, &album).await? {
        return Err(laravel::abort_with(404, "Gallery album unavailable."));
    }

    db::query!("DELETE FROM gallery_albums WHERE id = {album_id} AND user_id = {owner}")
        .delete()
        .await?;
    Ok(())
}

pub async fn add_album_items(
    user: &User,
    album_id: i64,
    file_ids: Vec<i64>,
) -> laravel::Result<MutateGalleryAlbumItemsResponse> {
    let owner = identity::owner(user)?;
    if album_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let file_ids = dedupe_file_ids(file_ids)?;
    if file_ids.is_empty() {
        return Err(laravel::abort_with(422, "Select at least one media item."));
    }

    let added = db::transaction(async |_| {
        let Some(album) = GalleryAlbum::query()
            .filter(GalleryAlbum::id.eq(album_id))
            .first()
            .await?
        else {
            return Err(laravel::abort_with(404, "Gallery album unavailable."));
        };
        if !user.can(GalleryAlbumPolicy::update, &album).await? {
            return Err(laravel::abort_with(404, "Gallery album unavailable."));
        }

        for &fid in &file_ids {
            ensure_gallery_eligible_file(owner, fid).await?;
        }

        let max_pos = db::query!(
            "SELECT COALESCE(max(position), -1)::integer FROM gallery_album_items WHERE album_id = {album_id}"
        )
        .scalar::<i32>()
        .await?
        .unwrap_or(-1);

        let mut next_pos = max_pos.saturating_add(1);
        let mut added = 0_usize;
        for fid in file_ids {
            let res = db::query!(
                "INSERT INTO gallery_album_items (album_id, file_id, position)
                 VALUES ({album_id}, {fid}, {next_pos})
                 ON CONFLICT (album_id, file_id) DO NOTHING"
            )
            .insert()
            .await?;
            if res.rows_affected() > 0 {
                added += 1;
                next_pos = next_pos.saturating_add(1);
            }
        }

        db::query!(
            "UPDATE gallery_albums SET updated_at = clock_timestamp() WHERE id = {album_id} AND user_id = {owner}"
        )
        .update()
        .await?;

        Ok::<_, laravel::Error>(added)
    })
    .await?;

    let album = load_album_summary(owner, album_id).await?;
    Ok(MutateGalleryAlbumItemsResponse { album, added })
}

pub async fn remove_album_item(user: &User, album_id: i64, file_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if album_id <= 0 || file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let Some(album) = GalleryAlbum::query()
        .filter(GalleryAlbum::id.eq(album_id))
        .first()
        .await?
    else {
        return Err(laravel::abort_with(404, "Gallery album unavailable."));
    };
    if !user.can(GalleryAlbumPolicy::update, &album).await? {
        return Err(laravel::abort_with(404, "Gallery album unavailable."));
    }

    db::transaction(async |_| {
        db::query!("DELETE FROM gallery_album_items WHERE album_id = {album_id} AND file_id = {file_id}")
            .delete()
            .await?;
        db::query!(
            "UPDATE gallery_albums
             SET cover_file_id = CASE WHEN cover_file_id = {file_id} THEN NULL ELSE cover_file_id END,
                 updated_at = clock_timestamp()
             WHERE id = {album_id} AND user_id = {owner}"
        )
        .update()
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await
}

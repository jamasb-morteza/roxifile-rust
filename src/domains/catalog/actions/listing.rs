use crate::domains::catalog::{
    self as catalog,
    dto::{Breadcrumb, Collection, Folder, Listing, Page, VerifiedFile},
};
use crate::models::User;
use crate::observability::cache::{
    catalog_breadcrumbs_key, catalog_dirs_key, catalog_epoch, catalog_files_key, catalog_ttl, get_or_load,
};
use laravel::db;

/// Lightweight per-owner state digest so direct SQL updates, background
/// completions, or deletion-settlement changes invalidate cached catalog views
/// alongside explicit post-commit `bump_catalog_epoch` calls.
pub(crate) async fn owner_catalog_fingerprint(owner: i64) -> laravel::Result<String> {
    db::query!(
        "SELECT
            (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE deleted_at IS NOT NULL)::bigint || ':' || count(*) FILTER (WHERE favorite)::bigint || ':' || COALESCE(max(id),0)::bigint || ':' || COALESCE(sum(metadata_revision),0)::bigint || ':' || COALESCE(sum(current_version),0)::bigint || ':' || COALESCE(sum(COALESCE(directory_id,0)),0)::bigint || ':' || COALESCE(floor(extract(epoch FROM max(updated_at))*1000000),0)::bigint FROM files WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE deleted_at IS NOT NULL)::bigint || ':' || COALESCE(max(id),0)::bigint || ':' || COALESCE(sum(COALESCE(parent_id,0)),0)::bigint || ':' || COALESCE(floor(extract(epoch FROM max(updated_at))*1000000),0)::bigint FROM directories WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE state='completed' AND file_identifier IS NOT NULL)::bigint || ':' || COALESCE(sum(total_bytes),0)::bigint || ':' || COALESCE(sum(verified_bytes),0)::bigint FROM upload_transfers WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE state='reclaimed')::bigint FROM storage_object_deletion_requests WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE state='authorized')::bigint FROM telegram_sessions WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint FROM s3_storage_connections WHERE user_id={owner} AND enabled)"
    )
    .scalar::<String>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Catalog fingerprint unavailable."))
}

pub(crate) async fn list_files(user: &User, listing: Listing) -> laravel::Result<Page<VerifiedFile>> {
    let owner = catalog::owner(user)?;
    let Listing {
        before,
        page,
        per_page,
        directory,
        trash,
        collection,
        global_trash,
    } = listing;
    let dir_key = directory.map_or_else(|| "root".to_owned(), |d| d.to_string());
    let coll_key = collection.map_or("none", |c| c.as_str());
    let page_key = page.map_or_else(|| "cursor".to_owned(), |p| p.to_string());
    let scope = format!(
        "d{dir_key}:t{}:g{}:c{coll_key}:p{page_key}:b{before}:n{per_page}",
        u8::from(trash),
        u8::from(global_trash)
    );
    let epoch = catalog_epoch(owner).await;
    let fp = owner_catalog_fingerprint(owner).await?;
    let cache_key = catalog_files_key(owner, epoch, &fp, &scope);

    get_or_load(&cache_key, catalog_ttl(), || async move {
        let global = collection.is_some() || global_trash;
        let favorites = collection == Some(Collection::Favorites);
        let duplicates = collection == Some(Collection::Duplicates);
        let limit = per_page + 1;
        let cursor_bound = if page.is_some() { i64::MAX } else { before };
        let offset = page.map_or(0_i64, |p| (p - 1).saturating_mul(per_page));
        db::transaction(async |_| {
            catalog::lock_owner(owner).await?;
            catalog::require_visible(owner, directory).await?;
            let total = db::query!(
                "WITH RECURSIVE visible AS (
                    SELECT id,1 AS depth FROM directories WHERE {global} AND user_id={owner} AND parent_id IS NULL AND deleted_at IS NULL
                    UNION ALL SELECT d.id,v.depth+1 FROM directories d JOIN visible v ON d.parent_id=v.id WHERE d.user_id={owner} AND d.deleted_at IS NULL AND v.depth<64
                )
                SELECT count(*)::bigint
                FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
                LEFT JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
                LEFT JOIN s3_upload_bindings sb ON sb.transfer_id=t.id AND sb.user_id=t.user_id
                WHERE (b.transfer_id IS NOT NULL OR sb.transfer_id IS NOT NULL)
                AND t.state='completed' AND t.verified_bytes=o.size_bytes AND t.total_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL AND f.user_id={owner}
                AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)
                AND ((NOT {global} AND f.directory_id IS NOT DISTINCT FROM CAST({directory} AS bigint))
                  OR ({global} AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id=f.directory_id))))
                AND (NOT {favorites} OR f.favorite)
                AND (NOT {duplicates} OR EXISTS (
                    SELECT 1 FROM storage_objects oo
                    JOIN files ff ON ff.object_id=oo.id AND ff.user_id=oo.user_id
                    JOIN upload_transfers tt ON tt.id=oo.id AND tt.user_id=oo.user_id
                    LEFT JOIN telegram_transfer_routes bb ON bb.transfer_id=tt.id AND bb.user_id=tt.user_id
                    LEFT JOIN s3_upload_bindings sbb ON sbb.transfer_id=tt.id AND sbb.user_id=tt.user_id
                    WHERE oo.user_id={owner} AND oo.sha256=o.sha256 AND oo.size_bytes=o.size_bytes
                    AND (bb.transfer_id IS NOT NULL OR sbb.transfer_id IS NOT NULL)
                    AND ff.id<>f.id AND ff.deleted_at IS NULL
                    AND (ff.directory_id IS NULL OR EXISTS (SELECT 1 FROM visible v WHERE v.id=ff.directory_id))
                    AND tt.state='completed' AND tt.verified_bytes=oo.size_bytes AND tt.total_bytes=oo.size_bytes
                    AND tt.verified_digest=oo.sha256 AND tt.source_digest=oo.sha256 AND tt.destination_verified_at=oo.verified_at
                    AND tt.file_identifier IS NOT NULL
                    AND NOT EXISTS (SELECT 1 FROM storage_object_deletion_requests rr WHERE rr.object_id=oo.id AND rr.user_id=oo.user_id)
                ))
                AND (f.deleted_at IS NOT NULL)={trash}"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            let rows = db::query!(
                "WITH RECURSIVE visible AS (
                    SELECT id,1 AS depth, ARRAY[name] AS path FROM directories WHERE {global} AND user_id={owner} AND parent_id IS NULL AND deleted_at IS NULL
                    UNION ALL SELECT d.id,v.depth+1,v.path||d.name FROM directories d JOIN visible v ON d.parent_id=v.id WHERE d.user_id={owner} AND d.deleted_at IS NULL AND v.depth<64
                )
                SELECT f.id,f.name,f.directory_id,f.favorite,f.metadata_revision,f.current_version,f.custom_metadata->>'tags' AS tags,o.size_bytes,encode(o.sha256,'hex') AS sha256,o.original_name,o.mime_type,o.mime_source,floor(extract(epoch FROM f.created_at))::bigint AS created_at,floor(extract(epoch FROM f.updated_at))::bigint AS updated_at,
                floor(extract(epoch FROM o.verified_at))::bigint AS verified_at,f.deleted_at IS NOT NULL AS trashed,
                CASE WHEN sb.transfer_id IS NOT NULL THEN 's3' ELSE 'telegram' END AS provider,
                CASE WHEN {global_trash} THEN COALESCE((SELECT '/'||array_to_string(v.path,'/') FROM visible v WHERE v.id=f.directory_id),'/') END AS original_location
                FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
                LEFT JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
                LEFT JOIN s3_upload_bindings sb ON sb.transfer_id=t.id AND sb.user_id=t.user_id
                WHERE (b.transfer_id IS NOT NULL OR sb.transfer_id IS NOT NULL)
                AND t.state='completed' AND t.verified_bytes=o.size_bytes AND t.total_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL AND f.user_id={owner}
                AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)
                AND ((NOT {global} AND f.directory_id IS NOT DISTINCT FROM CAST({directory} AS bigint))
                  OR ({global} AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id=f.directory_id))))
                AND (NOT {favorites} OR f.favorite)
                AND (NOT {duplicates} OR EXISTS (
                    SELECT 1 FROM storage_objects oo
                    JOIN files ff ON ff.object_id=oo.id AND ff.user_id=oo.user_id
                    JOIN upload_transfers tt ON tt.id=oo.id AND tt.user_id=oo.user_id
                    LEFT JOIN telegram_transfer_routes bb ON bb.transfer_id=tt.id AND bb.user_id=tt.user_id
                    LEFT JOIN s3_upload_bindings sbb ON sbb.transfer_id=tt.id AND sbb.user_id=tt.user_id
                    WHERE oo.user_id={owner} AND oo.sha256=o.sha256 AND oo.size_bytes=o.size_bytes
                    AND (bb.transfer_id IS NOT NULL OR sbb.transfer_id IS NOT NULL)
                    AND ff.id<>f.id AND ff.deleted_at IS NULL
                    AND (ff.directory_id IS NULL OR EXISTS (SELECT 1 FROM visible v WHERE v.id=ff.directory_id))
                    AND tt.state='completed' AND tt.verified_bytes=oo.size_bytes AND tt.total_bytes=oo.size_bytes
                    AND tt.verified_digest=oo.sha256 AND tt.source_digest=oo.sha256 AND tt.destination_verified_at=oo.verified_at
                    AND tt.file_identifier IS NOT NULL
                    AND NOT EXISTS (SELECT 1 FROM storage_object_deletion_requests rr WHERE rr.object_id=oo.id AND rr.user_id=oo.user_id)
                ))
                AND f.id<{cursor_bound} AND (f.deleted_at IS NOT NULL)={trash} ORDER BY f.id DESC LIMIT {limit} OFFSET {offset}"
            )
            .select()
            .await?;
            let more = rows.len() > per_page as usize;
            let mut data = Vec::new();
            for r in rows.into_iter().take(per_page as usize) {
                data.push(VerifiedFile {
                    id: r.try_get::<i64>("id")?.to_string(),
                    name: r.try_get("name")?,
                    original_name:r.try_get("original_name")?,
                    extension:catalog::extension(&r.try_get::<String>("name")?),
                    mime_type:r.try_get("mime_type")?,
                    mime_source:r.try_get("mime_source")?,
                    created_at_unix:r.try_get::<i64>("created_at")?.to_string(),
                    updated_at_unix:r.try_get::<i64>("updated_at")?.to_string(),
                    size_bytes: r.try_get::<i64>("size_bytes")?.to_string(),
                    sha256: r.try_get("sha256")?,
                    verified_at_unix: r.try_get::<i64>("verified_at")?.to_string(),
                    provider: r.try_get("provider")?,
                    directory_id: r.try_get::<Option<i64>>("directory_id")?.map(|v| v.to_string()),
                    trashed: r.try_get("trashed")?,
                    favorite: r.try_get("favorite")?,
                    tags: catalog::parse_tags(r.try_get::<Option<String>>("tags")?.as_deref()),
                    metadata_revision: r.try_get::<i64>("metadata_revision")?.to_string(),
                    current_version:r.try_get("current_version")?,
                    original_location:r.try_get("original_location")?,
                });
            }
            let next_cursor = if more { data.last().map(|f| f.id.clone()) } else { None };
            Ok::<_, laravel::Error>(Page {
                data,
                next_cursor,
                total,
                page,
                per_page,
            })
        })
        .await
    })
    .await
}
pub(crate) async fn list_directories(user: &User, listing: Listing) -> laravel::Result<Page<Folder>> {
    let owner = catalog::owner(user)?;
    let Listing {
        before,
        page,
        per_page,
        directory: parent,
        trash,
        global_trash,
        ..
    } = listing;
    let parent_key = parent.map_or_else(|| "root".to_owned(), |d| d.to_string());
    let page_key = page.map_or_else(|| "cursor".to_owned(), |p| p.to_string());
    let scope = format!(
        "d{parent_key}:t{}:g{}:p{page_key}:b{before}:n{per_page}",
        u8::from(trash),
        u8::from(global_trash)
    );
    let epoch = catalog_epoch(owner).await;
    let fp = owner_catalog_fingerprint(owner).await?;
    let cache_key = catalog_dirs_key(owner, epoch, &fp, &scope);

    get_or_load(&cache_key, catalog_ttl(), || async move {
        let limit = per_page + 1;
        let cursor_bound = if page.is_some() { i64::MAX } else { before };
        let offset = page.map_or(0_i64, |p| (p - 1).saturating_mul(per_page));
        db::transaction(async |_| {
            catalog::lock_owner(owner).await?;
            catalog::require_visible(owner, parent).await?;
            let total = db::query!(
                "WITH RECURSIVE visible AS (
                    SELECT id,1 AS depth FROM directories WHERE {global_trash} AND user_id={owner} AND parent_id IS NULL AND deleted_at IS NULL
                    UNION ALL SELECT d.id,v.depth+1 FROM directories d JOIN visible v ON d.parent_id=v.id WHERE d.user_id={owner} AND d.deleted_at IS NULL AND v.depth<64
                )
                SELECT count(*)::bigint
                FROM directories d WHERE d.user_id={owner}
                AND ((NOT {global_trash} AND d.parent_id IS NOT DISTINCT FROM CAST({parent} AS bigint))
                  OR ({global_trash} AND (d.parent_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id=d.parent_id))))
                AND (d.deleted_at IS NOT NULL)={trash}"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            let rows = db::query!(
                "WITH RECURSIVE visible AS (
                    SELECT id,1 AS depth,ARRAY[name] AS path FROM directories WHERE {global_trash} AND user_id={owner} AND parent_id IS NULL AND deleted_at IS NULL
                    UNION ALL SELECT d.id,v.depth+1,v.path||d.name FROM directories d JOIN visible v ON d.parent_id=v.id WHERE d.user_id={owner} AND d.deleted_at IS NULL AND v.depth<64
                )
                SELECT d.id,d.name,d.parent_id,d.deleted_at IS NOT NULL AS trashed,
                    CASE WHEN {global_trash} THEN COALESCE((SELECT '/'||array_to_string(v.path,'/') FROM visible v WHERE v.id=d.parent_id),'/') END AS original_location
                FROM directories d WHERE d.user_id={owner}
                AND ((NOT {global_trash} AND d.parent_id IS NOT DISTINCT FROM CAST({parent} AS bigint))
                  OR ({global_trash} AND (d.parent_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id=d.parent_id))))
                AND d.id<{cursor_bound} AND (d.deleted_at IS NOT NULL)={trash} ORDER BY d.id DESC LIMIT {limit} OFFSET {offset}"
            )
            .select()
            .await?;
            let more = rows.len() > per_page as usize;
            let mut data = Vec::new();
            for r in rows.into_iter().take(per_page as usize) {
                data.push(Folder {
                    id: r.try_get::<i64>("id")?.to_string(),
                    name: r.try_get("name")?,
                    parent_id: r.try_get::<Option<i64>>("parent_id")?.map(|v| v.to_string()),
                    trashed: r.try_get("trashed")?,
                    original_location: r.try_get("original_location")?,
                });
            }
            let next_cursor = if more { data.last().map(|f| f.id.clone()) } else { None };
            Ok::<_, laravel::Error>(Page {
                data,
                next_cursor,
                total,
                page,
                per_page,
            })
        })
        .await
    })
    .await
}

/// Bounded owner-scoped breadcrumb path, from the virtual root down.
pub(crate) async fn breadcrumbs(user: &User, id: i64) -> laravel::Result<Vec<Breadcrumb>> {
    let owner = catalog::owner(user)?;
    let epoch = catalog_epoch(owner).await;
    let fp = owner_catalog_fingerprint(owner).await?;
    let cache_key = catalog_breadcrumbs_key(owner, epoch, &fp, id);
    get_or_load(&cache_key, catalog_ttl(), || async move {
        db::transaction(async |_|{
            catalog::lock_owner(owner).await?;
            catalog::require_visible(owner,Some(id)).await?;
            let rows=db::query!("WITH RECURSIVE a AS (
                SELECT id,name,parent_id,1 AS depth FROM directories WHERE user_id={owner} AND id={id}
                UNION ALL SELECT d.id,d.name,d.parent_id,a.depth+1 FROM directories d JOIN a ON d.id=a.parent_id WHERE d.user_id={owner} AND a.depth<64
            ) SELECT id,name FROM a ORDER BY depth DESC").select().await?;
            let mut path=Vec::new();
            for r in rows {path.push(Breadcrumb{id:r.try_get::<i64>("id")?.to_string(),name:r.try_get::<String>("name")?});}
            Ok::<_,laravel::Error>(path)
        }).await
    })
    .await
}

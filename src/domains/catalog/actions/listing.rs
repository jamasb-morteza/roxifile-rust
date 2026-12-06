use crate::domains::catalog::{
    self as catalog,
    dto::{Breadcrumb, Collection, Folder, Listing, Page, VerifiedFile},
};
use crate::models::User;
use laravel::db;

const PAGE_SIZE: i64 = 50;

pub(crate) async fn list_files(user: &User, listing: Listing) -> laravel::Result<Page<VerifiedFile>> {
    let owner = catalog::owner(user)?;
    let Listing {
        before,
        directory,
        trash,
        collection,
        global_trash,
    } = listing;
    let global = collection.is_some() || global_trash;
    let favorites = collection == Some(Collection::Favorites);
    let duplicates = collection == Some(Collection::Duplicates);
    let limit = PAGE_SIZE + 1;
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        catalog::require_visible(owner, directory).await?;
        let rows = db::query!(
            "WITH RECURSIVE visible AS (
                SELECT id,1 AS depth, ARRAY[name] AS path FROM directories WHERE {global} AND user_id={owner} AND parent_id IS NULL AND deleted_at IS NULL
                UNION ALL SELECT d.id,v.depth+1,v.path||d.name FROM directories d JOIN visible v ON d.parent_id=v.id WHERE d.user_id={owner} AND d.deleted_at IS NULL AND v.depth<64
            )
            SELECT f.id,f.name,f.directory_id,f.favorite,f.metadata_revision,f.current_version,f.custom_metadata->>'tags' AS tags,o.size_bytes,encode(o.sha256,'hex') AS sha256,o.original_name,o.mime_type,o.mime_source,floor(extract(epoch FROM f.created_at))::bigint AS created_at,floor(extract(epoch FROM f.updated_at))::bigint AS updated_at,
            floor(extract(epoch FROM o.verified_at))::bigint AS verified_at,f.deleted_at IS NOT NULL AS trashed,
            CASE WHEN {global_trash} THEN COALESCE((SELECT '/'||array_to_string(v.path,'/') FROM visible v WHERE v.id=f.directory_id),'/') END AS original_location
            FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id WHERE t.state='completed' AND t.verified_bytes=o.size_bytes AND t.total_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL AND f.user_id={owner}
            AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)
            AND ((NOT {global} AND f.directory_id IS NOT DISTINCT FROM CAST({directory} AS bigint))
              OR ({global} AND (f.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id=f.directory_id))))
            AND (NOT {favorites} OR f.favorite)
            AND (NOT {duplicates} OR EXISTS (
                SELECT 1 FROM storage_objects oo
                JOIN files ff ON ff.object_id=oo.id AND ff.user_id=oo.user_id
                JOIN upload_transfers tt ON tt.id=oo.id AND tt.user_id=oo.user_id
                JOIN telegram_upload_bindings bb ON bb.transfer_id=tt.id AND bb.user_id=tt.user_id
                WHERE oo.user_id={owner} AND oo.sha256=o.sha256 AND oo.size_bytes=o.size_bytes
                AND ff.id<>f.id AND ff.deleted_at IS NULL
                AND (ff.directory_id IS NULL OR EXISTS (SELECT 1 FROM visible v WHERE v.id=ff.directory_id))
                AND tt.state='completed' AND tt.verified_bytes=oo.size_bytes AND tt.total_bytes=oo.size_bytes
                AND tt.verified_digest=oo.sha256 AND tt.source_digest=oo.sha256 AND tt.destination_verified_at=oo.verified_at
                AND tt.file_identifier IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM storage_object_deletion_requests rr WHERE rr.object_id=oo.id AND rr.user_id=oo.user_id)
            ))
            AND f.id<{before} AND (f.deleted_at IS NOT NULL)={trash} ORDER BY f.id DESC LIMIT {limit}"
        )
        .select()
        .await?;
        let more = rows.len() > PAGE_SIZE as usize;
        let mut data = Vec::new();
        for r in rows.into_iter().take(PAGE_SIZE as usize) {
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
                provider: "telegram",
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
        Ok::<_, laravel::Error>(Page { data, next_cursor })
    })
    .await
}
pub(crate) async fn list_directories(user: &User, listing: Listing) -> laravel::Result<Page<Folder>> {
    let owner = catalog::owner(user)?;
    let Listing {
        before,
        directory: parent,
        trash,
        global_trash,
        ..
    } = listing;
    let limit = PAGE_SIZE + 1;
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        catalog::require_visible(owner, parent).await?;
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
            AND d.id<{before} AND (d.deleted_at IS NOT NULL)={trash} ORDER BY d.id DESC LIMIT {limit}"
        )
        .select()
        .await?;
        let more = rows.len() > PAGE_SIZE as usize;
        let mut data = Vec::new();
        for r in rows.into_iter().take(PAGE_SIZE as usize) {
            data.push(Folder {
                id: r.try_get::<i64>("id")?.to_string(),
                name: r.try_get("name")?,
                parent_id: r.try_get::<Option<i64>>("parent_id")?.map(|v| v.to_string()),
                trashed: r.try_get("trashed")?,
                original_location: r.try_get("original_location")?,
            });
        }
        let next_cursor = if more { data.last().map(|f| f.id.clone()) } else { None };
        Ok::<_, laravel::Error>(Page { data, next_cursor })
    })
    .await
}

/// Bounded owner-scoped breadcrumb path, from the virtual root down.
pub(crate) async fn breadcrumbs(user: &User, id: i64) -> laravel::Result<Vec<Breadcrumb>> {
    let owner = catalog::owner(user)?;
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
}

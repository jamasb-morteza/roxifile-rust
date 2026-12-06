use crate::{
    models::User,
    support::catalog::{self, Edit},
};
use laravel::{db, prelude::*};
use serde::Serialize;

const PAGE_SIZE: i64 = 50;
#[derive(Serialize)]
struct VerifiedFile {
    id: String,
    name: String,
    size_bytes: String,
    original_name: String,
    extension: Option<String>,
    mime_type: String,
    mime_source: String,
    created_at_unix: String,
    updated_at_unix: String,
    sha256: String,
    verified_at_unix: String,
    provider: &'static str,
    directory_id: Option<String>,
    trashed: bool,
    favorite: bool,
    tags: Vec<String>,
    metadata_revision: String,
    current_version: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    original_location: Option<String>,
}
#[derive(Serialize)]
struct Folder {
    id: String,
    name: String,
    parent_id: Option<String>,
    trashed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    original_location: Option<String>,
}
#[derive(Serialize)]
struct Page<T> {
    data: Vec<T>,
    next_cursor: Option<String>,
}

#[laravel::query]
pub struct Cursor {
    before: Option<String>,
    directory: Option<String>,
    trash: Option<String>,
    trash_scope: Option<String>,
    collection: Option<String>,
}
fn positive(value: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
        .ok_or_else(|| laravel::abort_with(400, "Invalid catalog identifier."))
}
impl Cursor {
    fn collection(&self) -> laravel::Result<Option<&str>> {
        match self.collection.as_deref() {
            None => Ok(None),
            Some("favorites" | "recent" | "duplicates") => Ok(self.collection.as_deref()),
            _ => Err(laravel::abort_with(400, "Invalid catalog collection.")),
        }
    }
    fn global_trash(&self) -> laravel::Result<bool> {
        match self.trash_scope.as_deref() {
            None => Ok(false),
            Some("all")
                if self.trash.as_deref() == Some("1") && self.directory.is_none() && self.collection.is_none() =>
            {
                Ok(true)
            }
            _ => Err(laravel::abort_with(400, "Invalid trash scope.")),
        }
    }
    fn values(&self) -> laravel::Result<(i64, Option<i64>, bool)> {
        let before = self.before.as_deref().map(positive).transpose()?.unwrap_or(i64::MAX);
        let directory = self.directory.as_deref().map(positive).transpose()?;
        let trash = match self.trash.as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            _ => return Err(laravel::abort_with(400, "Invalid trash filter.")),
        };
        self.collection()?;
        self.global_trash()?;
        if self.collection.is_some() && (directory.is_some() || trash) {
            return Err(laravel::abort_with(400, "Invalid collection scope."));
        }
        Ok((before, directory, trash))
    }
}
fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}
pub async fn page(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<laravel::inertia::Page> {
    let owner = catalog::owner(&user)?;
    let (_, directory, trash) = cursor.values()?;
    catalog::require_visible(owner, directory).await?;
    Ok(laravel::inertia::render(
        "Files/Index",
        laravel::inertia::props! {
            offline_owner => owner.to_string(),
            directory => directory.map(|id|id.to_string()),
            trash => trash,
            global_trash => cursor.global_trash()?,
            collection => cursor.collection()?,
        },
    ))
}
pub async fn quota(user: Authenticated<User>) -> laravel::Result<Response> {
    json_response(catalog::quota::usage(&user).await?, StatusCode::OK)
}

pub async fn offline_owner(user: Authenticated<User>) -> laravel::Result<Response> {
    json_response(
        serde_json::json!({"owner":catalog::owner(&user)?.to_string()}),
        StatusCode::OK,
    )
}
pub async fn verified(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<Response> {
    let owner = catalog::owner(&user)?;
    let (before, directory, trash) = cursor.values()?;
    let collection = cursor.collection()?;
    let global_trash = cursor.global_trash()?;
    let global = collection.is_some() || global_trash;
    let favorites = collection == Some("favorites");
    let duplicates = collection == Some("duplicates");
    let limit = PAGE_SIZE + 1;
    let page = db::transaction(async |_| {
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
    .await?;
    json_response(page, StatusCode::OK)
}
pub async fn directories(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<Response> {
    let owner = catalog::owner(&user)?;
    let (before, parent, trash) = cursor.values()?;
    let global_trash = cursor.global_trash()?;
    let limit = PAGE_SIZE + 1;
    let page = db::transaction(async |_| {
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
    .await?;
    json_response(page, StatusCode::OK)
}
/// Bounded owner-scoped breadcrumb path, from the virtual root down.
pub async fn breadcrumbs(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let owner = catalog::owner(&user)?;
    let id = positive(&id)?;
    let path=db::transaction(async |_|{
        catalog::lock_owner(owner).await?;
        catalog::require_visible(owner,Some(id)).await?;
        let rows=db::query!("WITH RECURSIVE a AS (
            SELECT id,name,parent_id,1 AS depth FROM directories WHERE user_id={owner} AND id={id}
            UNION ALL SELECT d.id,d.name,d.parent_id,a.depth+1 FROM directories d JOIN a ON d.id=a.parent_id WHERE d.user_id={owner} AND a.depth<64
        ) SELECT id,name FROM a ORDER BY depth DESC").select().await?;
        let mut path=Vec::new();
        for r in rows {path.push(serde_json::json!({"id":r.try_get::<i64>("id")?.to_string(),"name":r.try_get::<String>("name")?}));}
        Ok::<_,laravel::Error>(path)
    }).await?;
    json_response(serde_json::json!({"data":path}), StatusCode::OK)
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateDirectory {
    #[validate(required, max_length(255))]
    name: String,
    parent_id: Option<String>,
}
pub async fn create_directory(
    user: Authenticated<User>,
    Valid(input): Valid<CreateDirectory>,
) -> laravel::Result<Response> {
    let parent = input.parent_id.as_deref().map(positive).transpose()?;
    let id = catalog::create_directory(&user, parent, &input.name).await?;
    json_response(serde_json::json!({"id":id.to_string()}), StatusCode::CREATED)
}
#[laravel::input]
#[validate(authenticated)]
pub struct Change {
    #[validate(required, max_length(16))]
    action: String,
    #[validate(max_length(255))]
    name: Option<String>,
    parent_id: Option<String>,
}
impl Change {
    fn edit(&self) -> laravel::Result<Edit<'_>> {
        Ok(match self.action.as_str() {
            "rename" if self.parent_id.is_none() => Edit::Rename(
                self.name
                    .as_deref()
                    .ok_or_else(|| laravel::abort_with(422, "Name required."))?,
            ),
            "move" if self.name.is_none() => Edit::Move(self.parent_id.as_deref().map(positive).transpose()?),
            "trash" if self.name.is_none() && self.parent_id.is_none() => Edit::Trash,
            "restore" if self.name.is_none() && self.parent_id.is_none() => Edit::Restore,
            _ => return Err(laravel::abort_with(422, "Invalid catalog operation.")),
        })
    }
}
pub async fn change_directory(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<Change>,
) -> laravel::Result<Response> {
    catalog::edit_directory(&user, positive(&id)?, input.edit()?).await?;
    Ok(Response::new("")
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}
pub async fn change_file(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<Change>,
) -> laravel::Result<Response> {
    catalog::edit_file(&user, positive(&id)?, input.edit()?).await?;
    Ok(Response::new("")
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}
#[laravel::input]
#[validate(authenticated)]
pub struct CopyFile {
    parent_id: Option<String>,
    #[validate(max_length(255))]
    name: Option<String>,
}
pub async fn copy_file(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<CopyFile>,
) -> laravel::Result<Response> {
    let id = catalog::copy_file(
        &user,
        positive(&id)?,
        input.parent_id.as_deref().map(positive).transpose()?,
        input.name.as_deref(),
    )
    .await?;
    json_response(serde_json::json!({"id":id.to_string()}), StatusCode::CREATED)
}
#[laravel::input]
pub struct BulkEntry {
    #[validate(required, max_length(16))]
    kind: String,
    #[validate(required, max_length(19))]
    id: String,
}
#[laravel::input]
#[validate(authenticated)]
pub struct BulkInput {
    #[validate(required, max_length(16))]
    action: String,
    #[validate(required, min_items(1), max_items(100))]
    items: Vec<BulkEntry>,
    parent_id: Option<String>,
}
pub async fn bulk(user: Authenticated<User>, Valid(input): Valid<BulkInput>) -> laravel::Result<Response> {
    use catalog::{BulkAction, BulkItem, ItemKind};
    let parent = input.parent_id.as_deref().map(positive).transpose()?;
    let action = match input.action.as_str() {
        "move" => BulkAction::Move(parent),
        "copy" => BulkAction::Copy(parent),
        "trash" if parent.is_none() => BulkAction::Trash,
        "restore" if parent.is_none() => BulkAction::Restore,
        _ => return Err(laravel::abort_with(422, "Invalid bulk operation.")),
    };
    let items = input
        .items
        .iter()
        .map(|item| {
            Ok(BulkItem {
                kind: match item.kind.as_str() {
                    "file" => ItemKind::File,
                    "directory" => ItemKind::Directory,
                    _ => return Err(laravel::abort_with(422, "Invalid item kind.")),
                },
                id: positive(&item.id)?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let results = catalog::bulk_edit(&user, &items, action).await?;
    let data=results.into_iter().map(|r|serde_json::json!({"kind":r.source.kind.as_str(),"source_id":r.source.id.to_string(),"id":r.id.to_string()})).collect::<Vec<_>>();
    json_response(
        serde_json::json!({"data":data}),
        if matches!(action, BulkAction::Copy(_)) {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
    )
}
#[laravel::input]
#[validate(authenticated)]
pub struct PurgeInput {
    #[validate(required, max_length(32))]
    confirmation: String,
    #[validate(required, min_items(1), max_items(100))]
    items: Vec<BulkEntry>,
}
pub async fn purge(user: Authenticated<User>, Valid(input): Valid<PurgeInput>) -> laravel::Result<Response> {
    if input.confirmation != "PERMANENTLY_DELETE" {
        return Err(laravel::abort_with(
            422,
            "Explicit permanent deletion confirmation required.",
        ));
    }
    let items = input
        .items
        .iter()
        .map(|item| {
            Ok(catalog::BulkItem {
                kind: match item.kind.as_str() {
                    "file" => catalog::ItemKind::File,
                    "directory" => catalog::ItemKind::Directory,
                    _ => return Err(laravel::abort_with(422, "Invalid item kind.")),
                },
                id: positive(&item.id)?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let result = catalog::purge(&user, &items).await?;
    json_response(
        serde_json::json!({"deleted_files":result.files,"deleted_directories":result.directories,
        "objects_pending_provider_deletion":result.objects_pending,"provider_deletion_confirmed":false}),
        StatusCode::OK,
    )
}
#[laravel::query]
pub struct PendingDeletionCursor {
    after: Option<String>,
}
pub async fn pending_deletions(
    user: Authenticated<User>,
    Query(cursor): Query<PendingDeletionCursor>,
) -> laravel::Result<Response> {
    let after = cursor.after.as_deref().map(positive).transpose()?.unwrap_or(0);
    let rows = catalog::pending_deletions(&user, after).await?;
    let next = if rows.len() == 100 {
        rows.last().map(|(id, _, _)| id.to_string())
    } else {
        None
    };
    let data=rows.into_iter().map(|(id,size,state)|serde_json::json!({"object_id":id.to_string(),"size_bytes":size.to_string(),"state":if state=="pending"{"pending_provider_deletion"}else{state.as_str()}})).collect::<Vec<_>>();
    json_response(serde_json::json!({"data":data,"next_cursor":next}), StatusCode::OK)
}
pub async fn properties(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    json_response(catalog::properties(&user, positive(&id)?).await?, StatusCode::OK)
}
#[laravel::input]
pub struct MetadataEntry {
    #[validate(required, max_length(64))]
    key: String,
    #[validate(max_length(256))]
    value: String,
}
#[laravel::input]
#[validate(authenticated)]
pub struct MetadataInput {
    #[validate(required, max_length(19))]
    revision: String,
    #[validate(max_items(16))]
    entries: Vec<MetadataEntry>,
}
pub async fn update_metadata(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<MetadataInput>,
) -> laravel::Result<Response> {
    let revision = input
        .revision
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0 && n.to_string() == input.revision)
        .ok_or_else(|| laravel::abort_with(422, "Invalid metadata revision."))?;
    let mut metadata = catalog::Metadata::new();
    for entry in input.entries {
        if metadata.insert(entry.key, entry.value).is_some() {
            return Err(laravel::abort_with(422, "Duplicate metadata key."));
        }
    }
    json_response(
        catalog::replace_metadata(&user, positive(&id)?, revision, &metadata).await?,
        StatusCode::OK,
    )
}
#[laravel::input]
pub struct BulkMetadataTarget {
    #[validate(required, max_length(19))]
    id: String,
    #[validate(required, max_length(19))]
    revision: String,
}
#[laravel::input]
#[validate(authenticated)]
pub struct BulkMetadataInput {
    #[validate(required, min_items(1), max_items(100))]
    items: Vec<BulkMetadataTarget>,
    #[validate(required, max_length(64))]
    key: String,
    #[validate(required, max_length(8))]
    action: String,
    #[validate(max_length(256))]
    value: Option<String>,
}
pub async fn update_bulk_metadata(
    user: Authenticated<User>,
    Valid(input): Valid<BulkMetadataInput>,
) -> laravel::Result<Response> {
    let value = match (input.action.as_str(), input.value.as_deref()) {
        ("set", Some(value)) => Some(value),
        ("remove", None) => None,
        _ => return Err(laravel::abort_with(422, "Invalid metadata action.")),
    };
    let items = input
        .items
        .iter()
        .map(|item| {
            let revision = item
                .revision
                .parse::<i64>()
                .ok()
                .filter(|n| *n >= 0 && n.to_string() == item.revision)
                .ok_or_else(|| laravel::abort_with(422, "Invalid metadata revision."))?;
            Ok((positive(&item.id)?, revision))
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let count = catalog::bulk_metadata(&user, &items, &input.key, value).await?;
    json_response(serde_json::json!({"updated": count}), StatusCode::OK)
}

#[laravel::input]
#[validate(authenticated)]
pub struct FavoriteInput {
    favorite: bool,
}
pub async fn update_favorite(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<FavoriteInput>,
) -> laravel::Result<Response> {
    json_response(
        catalog::set_favorite(&user, positive(&id)?, input.favorite).await?,
        StatusCode::OK,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    #[test]
    fn filenames_are_display_only_and_path_or_control_values_fall_back() {
        for value in ["../secret", "a/b", "a\\b", "\nhello", ".", "..", " x ", "x\u{202e}jpg"] {
            assert_eq!(
                catalog::display_name(7, &format!("filename {}", STANDARD.encode(value))),
                "roxifile-7.bin"
            );
        }
        assert_eq!(
            catalog::display_name(7, &format!("filename {}", STANDARD.encode("فایل.txt"))),
            "فایل.txt"
        );
        assert_eq!(catalog::display_name(7, "filename /w=="), "roxifile-7.bin");
    }
}

pub async fn versions(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    json_response(catalog::versions::history(&user, positive(&id)?).await?, StatusCode::OK)
}
#[laravel::input]
#[validate(authenticated)]
pub struct VersionInput {
    expected_version: i32,
    #[validate(max_length(19))]
    source_file_id: Option<String>,
    source_version: Option<i32>,
    restore_version: Option<i32>,
}
pub async fn append_version(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<VersionInput>,
) -> laravel::Result<Response> {
    let source = match (input.source_file_id, input.source_version, input.restore_version) {
        (Some(source), Some(version), None) => catalog::versions::Source::File(positive(&source)?, version),
        (None, None, Some(number)) => catalog::versions::Source::Version(number),
        _ => return Err(laravel::abort_with(422, "Choose one version source.")),
    };
    json_response(
        catalog::versions::append(&user, positive(&id)?, input.expected_version, source).await?,
        StatusCode::OK,
    )
}

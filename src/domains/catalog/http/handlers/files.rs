use crate::domains::catalog::{
    self as catalog, Edit, actions,
    dto::{Cursor, metadata_revision, positive},
};
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}
pub async fn page(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<laravel::inertia::Page> {
    let owner = catalog::owner(&user)?;
    let listing = cursor.listing()?;
    let directory = listing.directory;
    let trash = listing.trash;
    catalog::require_visible(owner, directory).await?;
    Ok(laravel::inertia::render(
        "Files/Index",
        laravel::inertia::props! {
            offline_owner => owner.to_string(),
            directory => directory.map(|id|id.to_string()),
            trash => trash,
            global_trash => listing.global_trash,
            collection => listing.collection.map(|collection| collection.as_str()),
        },
    ))
}
pub async fn quota(user: Authenticated<User>) -> laravel::Result<Response> {
    json_response(crate::domains::storage::quota::usage(&user).await?, StatusCode::OK)
}

pub async fn offline_owner(user: Authenticated<User>) -> laravel::Result<Response> {
    json_response(
        serde_json::json!({"owner":crate::domains::identity::owner(&user)?.to_string()}),
        StatusCode::OK,
    )
}
pub async fn verified(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<Response> {
    json_response(actions::list_files(&user, cursor.listing()?).await?, StatusCode::OK)
}
pub async fn directories(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<Response> {
    json_response(
        actions::list_directories(&user, cursor.listing()?).await?,
        StatusCode::OK,
    )
}
pub async fn breadcrumbs(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let path = actions::breadcrumbs(&user, positive(&id)?).await?;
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
impl BulkEntry {
    fn parse(&self) -> laravel::Result<catalog::BulkItem> {
        Ok(catalog::BulkItem {
            kind: match self.kind.as_str() {
                "file" => catalog::ItemKind::File,
                "directory" => catalog::ItemKind::Directory,
                _ => return Err(laravel::abort_with(422, "Invalid item kind.")),
            },
            id: positive(&self.id)?,
        })
    }
}
impl BulkInput {
    fn action(&self) -> laravel::Result<catalog::BulkAction> {
        use catalog::BulkAction;
        let parent = self.parent_id.as_deref().map(positive).transpose()?;
        Ok(match self.action.as_str() {
            "move" => BulkAction::Move(parent),
            "copy" => BulkAction::Copy(parent),
            "trash" if parent.is_none() => BulkAction::Trash,
            "restore" if parent.is_none() => BulkAction::Restore,
            _ => return Err(laravel::abort_with(422, "Invalid bulk operation.")),
        })
    }
}
pub async fn bulk(user: Authenticated<User>, Valid(input): Valid<BulkInput>) -> laravel::Result<Response> {
    let action = input.action()?;
    let items = input
        .items
        .iter()
        .map(BulkEntry::parse)
        .collect::<laravel::Result<Vec<_>>>()?;
    let results = catalog::bulk_edit(&user, &items, action).await?;
    let data=results.into_iter().map(|r|serde_json::json!({"kind":r.source.kind.as_str(),"source_id":r.source.id.to_string(),"id":r.id.to_string()})).collect::<Vec<_>>();
    json_response(
        serde_json::json!({"data":data}),
        if matches!(action, catalog::BulkAction::Copy(_)) {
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
        .map(BulkEntry::parse)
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
    let revision = metadata_revision(&input.revision)?;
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
            let revision = metadata_revision(&item.revision)?;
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

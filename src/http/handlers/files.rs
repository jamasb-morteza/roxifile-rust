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
}
#[derive(Serialize)]
struct Folder {
    id: String,
    name: String,
    parent_id: Option<String>,
    trashed: bool,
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
}
fn positive(value: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == value)
        .ok_or_else(|| laravel::abort_with(400, "Invalid catalog identifier."))
}
impl Cursor {
    fn values(&self) -> laravel::Result<(i64, Option<i64>, bool)> {
        let before = self.before.as_deref().map(positive).transpose()?.unwrap_or(i64::MAX);
        let directory = self.directory.as_deref().map(positive).transpose()?;
        let trash = match self.trash.as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            _ => return Err(laravel::abort_with(400, "Invalid trash filter.")),
        };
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
            directory => directory.map(|id|id.to_string()),
            trash => trash,
        },
    ))
}
pub async fn verified(user: Authenticated<User>, Query(cursor): Query<Cursor>) -> laravel::Result<Response> {
    let owner = catalog::owner(&user)?;
    let (before, directory, trash) = cursor.values()?;
    let limit = PAGE_SIZE + 1;
    let page = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        catalog::require_visible(owner, directory).await?;
        let rows = db::query!(
            "SELECT f.id,f.name,f.directory_id,o.size_bytes,encode(o.sha256,'hex') AS sha256,o.original_name,o.mime_type,o.mime_source,floor(extract(epoch FROM f.created_at))::bigint AS created_at,floor(extract(epoch FROM f.updated_at))::bigint AS updated_at,
            floor(extract(epoch FROM o.verified_at))::bigint AS verified_at,f.deleted_at IS NOT NULL AS trashed
            FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id WHERE t.state='completed' AND t.verified_bytes=o.size_bytes AND t.total_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL AND f.user_id={owner} AND f.directory_id IS NOT DISTINCT FROM CAST({directory} AS bigint)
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
    let limit = PAGE_SIZE + 1;
    let page = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        catalog::require_visible(owner, parent).await?;
        let rows = db::query!(
            "SELECT id,name,parent_id,deleted_at IS NOT NULL AS trashed FROM directories
            WHERE user_id={owner} AND parent_id IS NOT DISTINCT FROM CAST({parent} AS bigint)
            AND id<{before} AND (deleted_at IS NOT NULL)={trash} ORDER BY id DESC LIMIT {limit}"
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

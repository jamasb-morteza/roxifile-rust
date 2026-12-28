//! Version snapshots refer to verified immutable storage objects. Restoring an
//! old version appends a new snapshot; it never rewrites past history.
use super::*;
use serde::Serialize;

#[derive(Serialize)]
pub struct Version {
    pub number: i32,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: String,
    pub sha256: String,
    pub created_at_unix: String,
}
#[derive(Serialize)]
pub struct History {
    pub current_version: i32,
    pub versions: Vec<Version>,
    pub trashed: bool,
}

async fn read_history(user: &User, id: i64) -> laravel::Result<History> {
    let owner = owner(user)?;
    let entry = file(user, id).await?;
    require_visible(owner, entry.directory_id).await?;
    let current = entry.current_version;
    let rows = db::query!(
        "SELECT v.version_number,o.original_name,o.mime_type,o.size_bytes,encode(o.sha256,'hex') AS sha256,
        floor(extract(epoch FROM v.created_at))::bigint AS created
        FROM file_versions v JOIN storage_objects o ON o.id=v.object_id AND o.user_id=v.user_id
        WHERE v.file_id={id} AND v.user_id={owner} ORDER BY v.version_number DESC LIMIT 100"
    )
    .select()
    .await?;
    let versions = rows
        .into_iter()
        .map(|r| {
            Ok(Version {
                number: r.try_get("version_number")?,
                original_name: r.try_get("original_name")?,
                mime_type: r.try_get("mime_type")?,
                size_bytes: r.try_get::<i64>("size_bytes")?.to_string(),
                sha256: r.try_get("sha256")?,
                created_at_unix: r.try_get::<i64>("created")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    Ok(History {
        current_version: current,
        versions,
        trashed: entry.deleted_at.is_some(),
    })
}
pub async fn history(user: &User, id: i64) -> laravel::Result<History> {
    let owner = owner(user)?;
    db::transaction(async |_| {
        lock_owner(owner).await?;
        read_history(user, id).await
    })
    .await
}

pub enum Source {
    File(i64, i32),
    Version(i32),
}

pub async fn append(user: &User, id: i64, expected: i32, source: Source) -> laravel::Result<History> {
    let owner = owner(user)?;
    let history = db::transaction(async |_|{
        lock_owner(owner).await?;
        let target=file(user,id).await?;
        require_visible(owner,target.directory_id).await?;
        if target.deleted_at.is_some(){return Err(laravel::abort(404));}
        let current=db::query!("SELECT current_version FROM files WHERE id={id} AND user_id={owner} FOR UPDATE").scalar::<i32>().await?.ok_or_else(||laravel::abort(404))?;
        if expected!=current || current>=100{return Err(laravel::abort_with(409,"Version changed or history limit reached."));}
        let object=match source{
            Source::File(source, expected_source) => {
                if source == id {
                    return Err(laravel::abort_with(422, "Choose another verified file."));
                }
                let f = file(user, source).await?;
                require_visible(owner, f.directory_id).await?;
                if f.deleted_at.is_some() {
                    return Err(laravel::abort(404));
                }
                if f.current_version != expected_source {
                    return Err(laravel::abort_with(409, "Source version changed."));
                }
                f.object_id
            }
            Source::Version(number)=>{
                if number<=0||number>=current{return Err(laravel::abort_with(422,"Choose an earlier version."));}
                db::query!("SELECT object_id FROM file_versions WHERE file_id={id} AND user_id={owner} AND version_number={number}").scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?
            }
        };
        // Same immutable bytes need no duplicate version. A distinct object
        // with equal bytes remains a distinct verified provider identity.
        if object==target.object_id{return Err(laravel::abort_with(409,"Selected object is already current."));}
        let next=current+1;
        let inserted=db::query!("INSERT INTO file_versions(file_id,user_id,version_number,object_id)
            SELECT {id},{owner},{next},o.id FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
            WHERE o.id={object} AND o.user_id={owner} AND t.state='completed'
            AND (
                EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id=t.id AND b.user_id=t.user_id AND b.available)
                OR EXISTS(SELECT 1 FROM s3_upload_bindings sb JOIN s3_storage_connections sc ON sc.id=sb.s3_connection_id AND sc.user_id=sb.user_id AND sc.enabled WHERE sb.transfer_id=t.id AND sb.user_id=t.user_id)
            )
            AND t.total_bytes=o.size_bytes
            AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at
            AND t.file_identifier IS NOT NULL AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)").insert().await?;
        if inserted.rows_affected()!=1{return Err(laravel::abort_with(409,"Verified version unavailable."));}
        if db::query!("UPDATE files SET current_version={next},object_id={object},updated_at=clock_timestamp()
            WHERE id={id} AND user_id={owner} AND current_version={expected} AND deleted_at IS NULL").update().await?!=1{
            return Err(laravel::abort_with(409,"Version changed."));
        }
        read_history(user,id).await
    }).await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(history)
}

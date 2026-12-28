use crate::models::{Directory, DirectoryPolicy, File, FilePolicy, UploadTransfer, UploadTransferState, User};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::model::{create, update};
use laravel::{db, prelude::*};

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name.trim() == name
        && !matches!(name, "." | "..")
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'/'|'\\'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
pub fn display_name(id: i64, metadata: &str) -> String {
    metadata
        .split(',')
        .find_map(|entry| {
            let (key, value) = entry.trim().split_once(' ')?;
            if key != "filename" || value.len() > 1024 {
                return None;
            }
            let name = String::from_utf8(STANDARD.decode(value).ok()?).ok()?;
            valid_name(&name).then_some(name)
        })
        .unwrap_or_else(|| format!("roxifile-{id}.bin"))
}

pub use crate::domains::identity::owner;
pub(crate) async fn lock_owner(user: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM users WHERE id={user} FOR UPDATE")
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Owner unavailable."))?;
    Ok(())
}
/// A folder is visible only if all ancestors exist, are active and acyclic.
/// Walk at most 64 edges even if data was corrupted outside application APIs.
pub async fn require_visible(user: i64, id: Option<i64>) -> laravel::Result<()> {
    let Some(id) = id else { return Ok(()) };
    let ok=db::query!("WITH RECURSIVE ancestors AS (
        SELECT id,parent_id,deleted_at,ARRAY[id] AS visited,1 AS depth FROM directories WHERE id={id} AND user_id={user}
        UNION ALL SELECT d.id,d.parent_id,d.deleted_at,a.visited||d.id,a.depth+1
        FROM directories d JOIN ancestors a ON d.id=a.parent_id
        WHERE d.user_id={user} AND a.depth<64 AND NOT d.id=ANY(a.visited)
    ) SELECT COALESCE(bool_and(deleted_at IS NULL),false) AND COALESCE(bool_or(parent_id IS NULL),false) FROM ancestors").scalar::<bool>().await?;
    if ok != Some(true) {
        return Err(laravel::abort_with(404, "Directory unavailable."));
    }
    Ok(())
}
pub(super) async fn unique_name(user: i64, parent: Option<i64>, name: &str, except: i64) -> laravel::Result<()> {
    let owner_id = u64::try_from(user).map_err(|_| laravel::abort_with(400, "Invalid owner."))?;
    let mut query = Directory::query()
        .filter(Directory::user_id.eq(owner_id))
        .filter(Directory::name.eq(name))
        .filter(Directory::deleted_at.is_null())
        .filter(Directory::id.ne(except));
    query = match parent {
        Some(pid) => query.filter(Directory::parent_id.eq(pid)),
        None => query.filter(Directory::parent_id.is_null()),
    };
    if query.exists().await? {
        return Err(laravel::abort_with(409, "Directory name already exists."));
    }
    Ok(())
}
pub(super) async fn folder(user: &User, id: i64) -> laravel::Result<Directory> {
    let owner = owner(user)?;
    let item = Directory::query()
        .filter(Directory::id.eq(id) & Directory::user_id.eq(owner))
        .first_or_fail()
        .await?;
    user.authorize(DirectoryPolicy::update, &item).await?;
    Ok(item)
}
pub(crate) async fn file(user: &User, id: i64) -> laravel::Result<File> {
    let owner = owner(user)?;
    let item = File::query()
        .filter(File::id.eq(id) & File::user_id.eq(owner))
        .first_or_fail()
        .await?;
    user.authorize(FilePolicy::update, &item).await?;
    Ok(item)
}
pub(super) fn validate_name(name: &str) -> laravel::Result<()> {
    if !valid_name(name) {
        return Err(laravel::abort_with(422, "Invalid name."));
    }
    Ok(())
}
/// Validate the entire subtree depth after relocation, not just the parent.
pub(super) async fn placement(user: i64, parent: Option<i64>, moving: Option<i64>) -> laravel::Result<()> {
    require_visible(user, parent).await?;
    let parent_depth = if let Some(id) = parent {
        let row=db::query!("WITH RECURSIVE a AS (
            SELECT id,parent_id,1 AS depth FROM directories WHERE user_id={user} AND id={id}
            UNION ALL SELECT d.id,d.parent_id,a.depth+1 FROM directories d JOIN a ON d.id=a.parent_id WHERE d.user_id={user} AND a.depth<64
        ) SELECT max(depth) AS depth,COALESCE(bool_or(id=CAST({moving} AS bigint)),false) AS cycle FROM a").select_one().await?.ok_or_else(||laravel::abort_with(404,"Directory unavailable."))?;
        if row.try_get::<bool>("cycle")? {
            return Err(laravel::abort_with(409, "Circular directory move."));
        }
        row.try_get::<i32>("depth")?
    } else {
        0
    };
    let subtree_depth = if let Some(id) = moving {
        db::query!("WITH RECURSIVE tree AS (
            SELECT id,1 AS depth FROM directories WHERE user_id={user} AND id={id}
            UNION ALL SELECT d.id,t.depth+1 FROM directories d JOIN tree t ON d.parent_id=t.id WHERE d.user_id={user} AND t.depth<=64
        ) SELECT max(depth) FROM tree").scalar::<i32>().await?.unwrap_or(1)
    } else {
        1
    };
    if parent_depth + subtree_depth > 64 {
        return Err(laravel::abort_with(409, "Directory depth limit exceeded."));
    }
    Ok(())
}
pub async fn create_directory(user: &User, parent: Option<i64>, name: &str) -> laravel::Result<i64> {
    validate_name(name)?;
    let owner = owner(user)?;
    let id = db::transaction(async |_| {
        lock_owner(owner).await?;
        placement(owner, parent, None).await?;
        unique_name(owner, parent, name, 0).await?;
        let dir = create!(Directory {
            user,
            parent_id: parent,
            name: name.to_owned(),
        })
        .await?;
        Ok(dir.id)
    })
    .await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(id)
}
#[derive(Clone, Copy)]
pub enum Edit<'a> {
    Rename(&'a str),
    Move(Option<i64>),
    Trash,
    Restore,
}
pub async fn edit_directory(user: &User, id: i64, edit: Edit<'_>) -> laravel::Result<()> {
    let owner = owner(user)?;
    db::transaction(async |_| {
        lock_owner(owner).await?;
        edit_directory_locked(user, id, edit).await
    })
    .await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(())
}
pub(super) async fn edit_directory_locked(user: &User, id: i64, edit: Edit<'_>) -> laravel::Result<()> {
    let owner = owner(user)?;
    let mut d = folder(user, id).await?;
    require_visible(owner, d.parent_id).await?;
    match edit {
        Edit::Restore => {
            if d.deleted_at.is_none() {
                return Ok(());
            }
            unique_name(owner, d.parent_id, &d.name, id).await?;
            update!(d {
                deleted_at: None::<laravel::time::Timestamp>,
                updated_at: laravel::now(),
            })
            .await?;
        }
        Edit::Trash => {
            let deleted_at = d.deleted_at.unwrap_or_else(|| laravel::now().timestamp());
            update!(d {
                deleted_at: Some(deleted_at),
                updated_at: laravel::now(),
            })
            .await?;
        }
        Edit::Rename(name) => {
            require_visible(owner, Some(id)).await?;
            validate_name(name)?;
            unique_name(owner, d.parent_id, name, id).await?;
            update!(d {
                name: name.to_owned(),
                updated_at: laravel::now(),
            })
            .await?;
        }
        Edit::Move(parent) => {
            require_visible(owner, Some(id)).await?;
            placement(owner, parent, Some(id)).await?;
            unique_name(owner, parent, &d.name, id).await?;
            update!(d {
                parent_id: parent,
                updated_at: laravel::now(),
            })
            .await?;
        }
    }
    Ok(())
}
pub async fn edit_file(user: &User, id: i64, edit: Edit<'_>) -> laravel::Result<()> {
    let owner = owner(user)?;
    db::transaction(async |_| {
        lock_owner(owner).await?;
        edit_file_locked(user, id, edit).await
    })
    .await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(())
}
pub(super) async fn edit_file_locked(user: &User, id: i64, edit: Edit<'_>) -> laravel::Result<()> {
    let owner = owner(user)?;
    let mut f = file(user, id).await?;
    require_visible(owner, f.directory_id).await?;
    if f.deleted_at.is_some() && !matches!(edit, Edit::Restore | Edit::Trash) {
        return Err(laravel::abort_with(404, "File unavailable."));
    }
    match edit {
        Edit::Rename(name) => {
            validate_name(name)?;
            update!(f {
                name: name.to_owned(),
                updated_at: laravel::now(),
            })
            .await?;
        }
        Edit::Move(directory) => {
            require_visible(owner, directory).await?;
            update!(f {
                directory_id: directory,
                updated_at: laravel::now(),
            })
            .await?;
        }
        Edit::Trash => {
            let deleted_at = f.deleted_at.unwrap_or_else(|| laravel::now().timestamp());
            update!(f {
                deleted_at: Some(deleted_at),
                updated_at: laravel::now(),
            })
            .await?;
        }
        Edit::Restore => {
            update!(f {
                deleted_at: None::<laravel::time::Timestamp>,
                updated_at: laravel::now(),
            })
            .await?;
        }
    }
    Ok(())
}

pub use roxifile_core::content_type::ContentType;
pub fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() || ext.len() > 16 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        None
    } else {
        Some(ext.to_ascii_lowercase())
    }
}
/// Called inside TUS creation transaction. A later trashed parent retains the
/// original placement intent; completion stays hidden until its ancestor returns.
pub(crate) async fn set_upload_directory(user: i64, id: i64, directory: Option<i64>) -> laravel::Result<()> {
    if directory.is_none() {
        return Ok(());
    }
    let owner_id = u64::try_from(user).map_err(|_| laravel::abort_with(400, "Invalid owner."))?;
    lock_owner(user).await?;
    require_visible(user, directory).await?;
    let count = update!(UploadTransfer::query().filter(
        UploadTransfer::id.eq(id)
            & UploadTransfer::user_id.eq(owner_id)
            & UploadTransfer::state.eq(UploadTransferState::Queued)
            & UploadTransfer::ingress_bytes.eq(0)
            & UploadTransfer::provider_upload_id.is_null()
            & UploadTransfer::target_directory_id.is_null(),
    ) {
        target_directory_id: directory,
    })
    .await?;
    if count != 1 {
        return Err(laravel::abort_with(409, "Upload placement unavailable."));
    }
    Ok(())
}

pub async fn copy_file(user: &User, id: i64, directory: Option<i64>, name: Option<&str>) -> laravel::Result<i64> {
    let owner = owner(user)?;
    let copied = db::transaction(async |_| {
        lock_owner(owner).await?;
        copy_file_locked(user, id, directory, name).await
    })
    .await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(copied)
}
pub(super) async fn copy_file_locked(
    user: &User,
    id: i64,
    directory: Option<i64>,
    name: Option<&str>,
) -> laravel::Result<i64> {
    let owner = owner(user)?;
    let source = file(user, id).await?;
    require_visible(owner, source.directory_id).await?;
    if source.deleted_at.is_some() {
        return Err(laravel::abort_with(404, "File unavailable."));
    }
    require_visible(owner, directory).await?;
    let name = name.unwrap_or(&source.name);
    validate_name(name)?;
    let object = source.object_id;
    let row=db::query!("INSERT INTO files(user_id,object_id,directory_id,name,custom_metadata)
            SELECT {owner},o.id,{directory},{name},f.custom_metadata FROM storage_objects o
            JOIN files f ON f.object_id=o.id AND f.user_id=o.user_id AND f.id={id}
            JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
            WHERE o.id={object} AND o.user_id={owner} AND t.state='completed'
            AND (
                EXISTS(SELECT 1 FROM telegram_transfer_routes b WHERE b.transfer_id=t.id AND b.user_id=t.user_id AND b.available)
                OR EXISTS(SELECT 1 FROM s3_upload_bindings sb JOIN s3_storage_connections sc ON sc.id=sb.s3_connection_id AND sc.user_id=sb.user_id AND sc.enabled WHERE sb.transfer_id=t.id AND sb.user_id=t.user_id)
            )
            AND t.total_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)
            RETURNING id").insert_returning().await?.ok_or_else(||laravel::abort_with(404,"Verified object unavailable."))?;
    row.try_get("id")
}

/// Runs inside the verified-completion transaction, never from browser input.
#[allow(dead_code)]
pub(crate) async fn materialize_verified(user: i64, id: i64, content: ContentType) -> laravel::Result<()> {
    materialize_verified_with_exif(user, id, content, None).await
}

/// Runs inside the verified-completion transaction, persisting verified EXIF only for ordinary images.
pub(crate) async fn materialize_verified_with_exif(
    user: i64,
    id: i64,
    content: ContentType,
    exif: Option<&crate::domains::media::services::exif::ExtractedMediaMetadata>,
) -> laravel::Result<()> {
    let metadata=db::query!("SELECT t.tus_metadata FROM upload_transfers t JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id AND b.available WHERE t.id={id} AND t.user_id={user} AND t.state='completed' AND t.verified_bytes=t.total_bytes AND t.verified_digest=t.source_digest AND t.destination_verified_at IS NOT NULL AND t.file_identifier IS NOT NULL").scalar::<String>().await?;
    let Some(metadata) = metadata else { return Ok(()) };
    let name = display_name(id, &metadata);
    let mime = content.mime();
    let source = content.source();
    let count=db::query!("INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type,mime_source)
        SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,{mime},{source} FROM upload_transfers WHERE id={id} AND user_id={user} AND state='completed'").insert().await?;
    if count.rows_affected() != 1 {
        return Err(laravel::abort_with(500, "Storage object materialization failed."));
    }
    let count=db::query!("INSERT INTO files(user_id,object_id,directory_id,name)
        SELECT user_id,id,target_directory_id,{name} FROM upload_transfers WHERE id={id} AND user_id={user} AND state='completed'").insert().await?;
    if count.rows_affected() != 1 {
        return Err(laravel::abort_with(500, "Catalog materialization failed."));
    }
    if let Some(meta) = exif
        && !meta.is_empty()
        && mime.starts_with("image/")
    {
        let width = meta.width;
        let height = meta.height;
        let orientation = meta.orientation;
        let taken_at = meta.taken_at.as_deref();
        let camera_make = meta.camera_make.as_deref();
        let camera_model = meta.camera_model.as_deref();
        let lens_model = meta.lens_model.as_deref();
        let iso = meta.iso;
        let f_number = meta.f_number;
        let exposure_time = meta.exposure_time.as_deref();
        let focal_length_mm = meta.focal_length_mm;
        let gps_latitude = meta.gps_latitude;
        let gps_longitude = meta.gps_longitude;
        db::query!(
            "INSERT INTO media_object_exif (
                object_id, user_id, width, height, orientation, taken_at,
                camera_make, camera_model, lens_model, iso, f_number,
                exposure_time, focal_length_mm, gps_latitude, gps_longitude
             )
             SELECT t.id, t.user_id, {width}, {height}, {orientation}, CAST({taken_at} AS timestamptz),
                    {camera_make}, {camera_model}, {lens_model}, {iso}, {f_number},
                    {exposure_time}, {focal_length_mm}, {gps_latitude}, {gps_longitude}
             FROM upload_transfers t
             WHERE t.id = {id}
               AND t.user_id = {user}
               AND t.state = 'completed'
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
             ON CONFLICT (object_id) DO NOTHING"
        )
        .insert()
        .await?;
    }
    crate::observability::cache::bump_catalog_epoch(user).await;
    Ok(())
}

/// Runs inside the verified direct-S3 completion transaction, returning the materialized catalog file ID.
pub(crate) async fn materialize_verified_s3_with_exif(
    user: i64,
    id: i64,
    content: ContentType,
    exif: Option<&crate::domains::media::services::exif::ExtractedMediaMetadata>,
) -> laravel::Result<i64> {
    let metadata = db::query!(
        "SELECT t.tus_metadata
         FROM upload_transfers t
         JOIN s3_upload_bindings b ON b.transfer_id = t.id AND b.user_id = t.user_id
         WHERE t.id = {id} AND t.user_id = {user}
           AND t.state = 'completed'
           AND t.verified_bytes = t.total_bytes
           AND t.verified_digest = t.source_digest
           AND t.destination_verified_at IS NOT NULL
           AND t.file_identifier IS NOT NULL"
    )
    .scalar::<String>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Verified S3 upload missing metadata."))?;
    let name = display_name(id, &metadata);
    let mime = content.mime();
    let source = content.source();
    let count = db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type,mime_source)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,{mime},{source}
         FROM upload_transfers WHERE id={id} AND user_id={user} AND state='completed'"
    )
    .insert()
    .await?;
    if count.rows_affected() != 1 {
        return Err(laravel::abort_with(500, "Storage object materialization failed."));
    }
    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         SELECT user_id,id,target_directory_id,{name}
         FROM upload_transfers WHERE id={id} AND user_id={user} AND state='completed'
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Catalog materialization failed."))?;
    if let Some(meta) = exif
        && !meta.is_empty()
        && mime.starts_with("image/")
    {
        let width = meta.width;
        let height = meta.height;
        let orientation = meta.orientation;
        let taken_at = meta.taken_at.as_deref();
        let camera_make = meta.camera_make.as_deref();
        let camera_model = meta.camera_model.as_deref();
        let lens_model = meta.lens_model.as_deref();
        let iso = meta.iso;
        let f_number = meta.f_number;
        let exposure_time = meta.exposure_time.as_deref();
        let focal_length_mm = meta.focal_length_mm;
        let gps_latitude = meta.gps_latitude;
        let gps_longitude = meta.gps_longitude;
        db::query!(
            "INSERT INTO media_object_exif (
                object_id, user_id, width, height, orientation, taken_at,
                camera_make, camera_model, lens_model, iso, f_number,
                exposure_time, focal_length_mm, gps_latitude, gps_longitude
             )
             SELECT t.id, t.user_id, {width}, {height}, {orientation}, CAST({taken_at} AS timestamptz),
                    {camera_make}, {camera_model}, {lens_model}, {iso}, {f_number},
                    {exposure_time}, {focal_length_mm}, {gps_latitude}, {gps_longitude}
             FROM upload_transfers t
             WHERE t.id = {id}
               AND t.user_id = {user}
               AND t.state = 'completed'
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
             ON CONFLICT (object_id) DO NOTHING"
        )
        .insert()
        .await?;
    }
    crate::observability::cache::bump_catalog_epoch(user).await;
    Ok(file_id)
}

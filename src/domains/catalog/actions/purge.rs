//! Permanent logical deletion. Remote bytes remain until separately verified
//! provider settlement. Never infer provider deletion from a missing file row.
use super::*;
use std::collections::{BTreeSet, VecDeque};

const MAX_ROOTS: usize = 100;
const MAX_ENTRIES: usize = 256;

#[derive(Debug, Default)]
pub struct PurgeReport {
    pub files: usize,
    pub directories: usize,
    pub objects_pending: usize,
}

fn conflict(message: &str) -> laravel::Error {
    laravel::abort_with(409, message)
}
fn invalid(message: &str) -> laravel::Error {
    laravel::abort_with(422, message)
}

pub async fn purge(user: &User, items: &[BulkItem]) -> laravel::Result<PurgeReport> {
    if items.is_empty()
        || items.len() > MAX_ROOTS
        || items.iter().any(|i| i.id <= 0)
        || items.iter().copied().collect::<BTreeSet<_>>().len() != items.len()
    {
        return Err(invalid("Select between 1 and 100 distinct entries."));
    }
    let owner = owner(user)?;
    let report = db::transaction(async |_|{
        lock_owner(owner).await?;
        let mut dirs=Vec::new();
        let mut files=BTreeSet::new();
        let mut seen=BTreeSet::new();
        let mut queue=VecDeque::new();
        let mut placements=Vec::new();
        for item in items{
            match item.kind{
                ItemKind::File=>{
                    let f=file(user,item.id).await?;
                    require_visible(owner,f.directory_id).await?;
                    if f.deleted_at.is_none(){return Err(conflict("Only trashed entries may be permanently deleted."));}
                    files.insert(item.id);
                }
                ItemKind::Directory=>{
                    let d=folder(user,item.id).await?;
                    require_visible(owner,d.parent_id).await?;
                    if d.deleted_at.is_none(){return Err(conflict("Only trashed entries may be permanently deleted."));}
                    seen.insert(d.id);
                    queue.push_back((d.id,1usize));
                }
            }
        }
        // A trashed folder owns the entire hidden subtree, including active
        // children and independently trashed descendants. Bound discovery.
        while let Some((id,depth))=queue.pop_front(){
            dirs.push(id);
            let limit=(MAX_ENTRIES.checked_sub(seen.len()+files.len()).ok_or_else(||conflict("Deletion exceeds 256 catalog entries."))?+1) as i64;
            let children=db::query!("SELECT id FROM directories WHERE user_id={owner} AND parent_id={id} ORDER BY id LIMIT {limit}").select().await?;
            for row in children{
                let child=row.try_get::<i64>("id")?;
                if depth>=64 || !seen.insert(child) || seen.len()+files.len()>MAX_ENTRIES{
                    return Err(conflict("Deletion exceeds subtree limits or overlaps."));
                }
                queue.push_back((child,depth+1));
            }
            let limit=(MAX_ENTRIES-seen.len()-files.len()+1) as i64;
            let children=db::query!("SELECT id FROM files WHERE user_id={owner} AND directory_id={id} ORDER BY id LIMIT {limit}").select().await?;
            for row in children {
                if !files.insert(row.try_get("id")?) || seen.len()+files.len()>MAX_ENTRIES{
                    return Err(conflict("Deletion exceeds subtree limits or overlaps."));
                }
            }
            // Bound historical placement updates, and never detach active
            // or uncertain uploads. A folder FK remains the final race guard.
            let limit=(MAX_ENTRIES-placements.len()+1) as i64;
            let targets=db::query!("SELECT id,state FROM upload_transfers WHERE user_id={owner} AND target_directory_id={id} ORDER BY id LIMIT {limit}").select().await?;
            for target in targets {
                if placements.len()>=MAX_ENTRIES {return Err(conflict("Deletion exceeds historical placement limit."));}
                if !matches!(target.try_get::<String>("state")?.as_str(),"completed"|"cancelled"){
                    return Err(conflict("Directory contains an unsettled upload."));
                }
                placements.push(target.try_get::<i64>("id")?);
            }
        }
        let mut objects=BTreeSet::new();
        for id in &files{
            let id=*id;
            let rows=db::query!("SELECT object_id FROM file_versions WHERE file_id={id} AND user_id={owner} ORDER BY version_number LIMIT 101").select().await?;
            for row in rows{
                objects.insert(row.try_get::<i64>("object_id")?);
                if objects.len()>1024{return Err(conflict("Deletion exceeds 1024 distinct version objects."));}
            }
        }
        // Stable ordering and object-row locking also protect against direct
        // concurrent reference INSERTs (database trigger enforces the fence).
        for object in &objects{
            db::query!("SELECT id FROM storage_objects WHERE id={object} AND user_id={owner} FOR UPDATE").select_one().await?.ok_or_else(||laravel::abort(404))?;
        }
        for id in &files{
            if db::query!("DELETE FROM files WHERE id={id} AND user_id={owner}").delete().await?!=1{
                return Err(conflict("File changed during deletion."));
            }
        }
        // Reverse breadth-first order removes children before parents.
        for transfer in placements{
            if db::query!("UPDATE upload_transfers SET target_directory_id=NULL WHERE user_id={owner} AND id={transfer} AND state IN ('completed','cancelled')").update().await?!=1{
                return Err(conflict("Upload placement changed during deletion."));
            }
        }
        for id in dirs.iter().rev(){
            if db::query!("DELETE FROM directories WHERE id={id} AND user_id={owner}").delete().await?!=1{
                return Err(conflict("Directory changed during deletion."));
            }
        }
        let mut pending=0usize;
        for object in objects{
            let still_referenced=db::query!("SELECT EXISTS(SELECT 1 FROM files WHERE object_id={object} AND user_id={owner})
                OR EXISTS(SELECT 1 FROM file_versions WHERE object_id={object} AND user_id={owner})")
                .scalar::<bool>().await? == Some(true);
            if still_referenced {
                continue;
            }
            let retain_telegram=db::query!("SELECT EXISTS(
                SELECT 1 FROM managed_telegram_uploads mu
                JOIN managed_telegram_drives md ON md.id=mu.drive_id
                WHERE mu.transfer_id={object} AND mu.user_id={owner}
                  AND md.deletion_policy='retain_telegram'
            )").scalar::<bool>().await? == Some(true);
            if retain_telegram {
                let inserted=db::query!("INSERT INTO storage_object_deletion_requests
                    (object_id,user_id,state,dispatched_at,dispatched_locator,verified_at)
                    VALUES ({object},{owner},'verified',clock_timestamp(),'retained:telegram_policy',clock_timestamp())
                    ON CONFLICT(object_id) DO NOTHING").insert().await?;
                if inserted.rows_affected() > 0 {
                    db::query!("UPDATE upload_transfers SET spool_state='cleanup_pending',cleanup_requested_at=COALESCE(cleanup_requested_at,clock_timestamp()),updated_at=clock_timestamp()
                        WHERE id={object} AND user_id={owner} AND state='completed' AND spool_state='retained' AND lease_owner IS NULL").update().await?;
                    db::query!("UPDATE download_cache SET removal_requested=true,updated_at=clock_timestamp() WHERE object_id={object} AND user_id={owner}").update().await?;
                }
            } else {
                let result=db::query!("INSERT INTO storage_object_deletion_requests(object_id,user_id)
                    VALUES ({object},{owner})
                    ON CONFLICT(object_id) DO NOTHING").insert().await?;
                pending+=result.rows_affected() as usize;
            }
        }
        Ok(PurgeReport{files:files.len(),directories:dirs.len(),objects_pending:pending})
    }).await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(report)
}

/// Redacted owner-scoped pending deletion intents. No remote identifiers.
pub async fn pending(user: &User, after: i64) -> laravel::Result<Vec<(i64, i64, String)>> {
    let owner = owner(user)?;
    let rows = db::query!(
        "SELECT r.object_id,o.size_bytes,r.state FROM storage_object_deletion_requests r
        JOIN storage_objects o ON o.id=r.object_id AND o.user_id=r.user_id
        WHERE r.user_id={owner} AND r.object_id>{after} ORDER BY r.object_id LIMIT 100"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|r| Ok((r.try_get("object_id")?, r.try_get("size_bytes")?, r.try_get("state")?)))
        .collect()
}

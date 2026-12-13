//! Verified cutover only: an independently uploaded destination must already
//! exist. Never rewrite a provider binding, move credentials or delete source bytes.
use crate::domains::catalog::{copy_workflow::validate_request, file, lock_owner, owner, require_visible};
use crate::models::User;
use laravel::db;

pub async fn cutover(
    user: &User,
    request_id: &str,
    file_id: i64,
    source_version: i32,
    destination_file_id: i64,
    destination_version: i32,
) -> laravel::Result<i32> {
    validate_request(request_id, file_id, Some(destination_file_id), None)?;
    if file_id == destination_file_id
        || !(1..=99).contains(&source_version)
        || !(1..=100).contains(&destination_version)
    {
        return Err(laravel::abort_with(422, "Invalid storage cutover request."));
    }
    let owner = owner(user)?;
    db::transaction(async |_| {
        lock_owner(owner).await?;
        if let Some(row) = db::query!("SELECT file_id,source_version,destination_file_id,destination_version,result_version
            FROM storage_cutover_receipts WHERE user_id={owner} AND request_id=CAST({request_id} AS uuid)").select_one().await? {
            if row.try_get::<i64>("file_id")? != file_id || row.try_get::<i32>("source_version")? != source_version
                || row.try_get::<i64>("destination_file_id")? != destination_file_id || row.try_get::<i32>("destination_version")? != destination_version {
                return Err(laravel::abort_with(409, "Cutover request key already used with different parameters."));
            }
            return row.try_get("result_version");
        }
        let source = file(user,file_id).await?;
        let destination = file(user,destination_file_id).await?;
        require_visible(owner,source.directory_id).await?;
        require_visible(owner,destination.directory_id).await?;
        if source.deleted_at.is_some() || destination.deleted_at.is_some() {
            return Err(laravel::abort(404));
        }
        let src = source.object_id;
        let dst = destination.object_id;
        if src == dst {
            return Err(laravel::abort_with(409,"Choose an independently verified destination."));
        }
        // Verify both durable evidence records, distinct account placement and
        // current authorized session identity. These are local DB proofs, not a fresh remote read.
        let eligible = db::query!("WITH eligible AS (
            SELECT o.id,o.size_bytes,o.sha256,b.account_id
            FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
            JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id
            JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id
            WHERE o.user_id={owner} AND o.id IN ({src},{dst}) AND t.state='completed'
            AND t.total_bytes=o.size_bytes AND t.ingress_bytes=o.size_bytes AND t.confirmed_bytes=o.size_bytes
            AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256
            AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL AND t.telegram_message_id IS NOT NULL
            AND s.kind IN ('personal','bot') AND (s.kind='personal' OR b.destination IN ('channel','group')) AND s.state='authorized' AND s.invalid_session_at IS NULL AND s.telegram_account_id=b.account_id AND s.verified_home_dc=b.dc_id
            AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)
            ORDER BY s.id,o.id FOR SHARE OF s
        ) SELECT EXISTS(SELECT 1 FROM eligible a JOIN eligible b ON a.id={src} AND b.id={dst}
            AND a.account_id<>b.account_id AND a.size_bytes=b.size_bytes AND a.sha256=b.sha256
            JOIN files f ON f.id={file_id} AND f.user_id={owner} AND f.object_id=a.id AND f.current_version={source_version}
            JOIN files d ON d.id={destination_file_id} AND d.user_id={owner} AND d.object_id=b.id AND d.current_version={destination_version})").scalar::<bool>().await?;
        if eligible != Some(true) {
            return Err(laravel::abort_with(409,"Storage cutover evidence or file versions do not match."));
        }
        let next=source_version+1;
        db::query!("INSERT INTO file_versions(file_id,user_id,version_number,object_id) VALUES({file_id},{owner},{next},{dst})").insert().await?;
        if db::query!("UPDATE files SET current_version={next},object_id={dst},updated_at=clock_timestamp()
            WHERE id={file_id} AND user_id={owner} AND object_id={src} AND current_version={source_version} AND deleted_at IS NULL").update().await? != 1 {
            return Err(laravel::abort_with(409,"Source changed."));
        }
        db::query!("INSERT INTO storage_cutover_receipts(user_id,request_id,file_id,source_version,destination_file_id,destination_version,source_object_id,destination_object_id,result_version)
            VALUES({owner},CAST({request_id} AS uuid),{file_id},{source_version},{destination_file_id},{destination_version},{src},{dst},{next})").insert().await?;
        Ok(next)
    }).await
}

//! Idempotency receipts share the exact transaction that creates the catalog entry.
use super::{copy_file_locked, lock_owner, owner, valid_name};
use crate::models::User;
use laravel::db;

pub fn validate_request(request_id: &str, source: i64, target: Option<i64>, name: Option<&str>) -> laravel::Result<()> {
    let canonical = request_id.len() == 36
        && request_id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        });
    if !canonical || source <= 0 || target.is_some_and(|id| id <= 0) || name.is_some_and(|n| !valid_name(n)) {
        return Err(laravel::abort_with(422, "Invalid catalog copy request."));
    }
    Ok(())
}

pub async fn copy_once(
    user: &User,
    request_id: &str,
    source: i64,
    target: Option<i64>,
    name: Option<&str>,
) -> laravel::Result<i64> {
    validate_request(request_id, source, target, name)?;
    let owner = owner(user)?;
    let id = db::transaction(async |_| {
        lock_owner(owner).await?;
        if let Some(row) = db::query!("SELECT source_file_id,target_directory_id,target_name,result_file_id
            FROM catalog_copy_receipts WHERE user_id={owner} AND request_id=CAST({request_id} AS uuid)").select_one().await? {
            if row.try_get::<i64>("source_file_id")? != source
                || row.try_get::<Option<i64>>("target_directory_id")? != target
                || row.try_get::<Option<String>>("target_name")?.as_deref() != name {
                return Err(laravel::abort_with(409, "Copy request key already used with different parameters."));
            }
            return row.try_get("result_file_id");
        }
        let result = copy_file_locked(user, source, target, name).await?;
        db::query!("INSERT INTO catalog_copy_receipts(user_id,request_id,source_file_id,target_directory_id,target_name,result_file_id)
            VALUES({owner},CAST({request_id} AS uuid),{source},{target},{name},{result})").insert().await?;
        Ok(result)
    }).await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(id)
}

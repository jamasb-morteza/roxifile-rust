use super::super::dto::duplicates::{DuplicateFileEntry, DuplicateFileGroup, DuplicateReport};
use crate::domains::identity::owner;
use crate::models::User;
use laravel::db;
use std::collections::BTreeMap;

pub(crate) async fn detect_duplicates(user: &User) -> laravel::Result<DuplicateReport> {
    let owner_id = owner(user)?;

    let rows = db::query!(
        "SELECT f.id AS file_id, f.name, f.directory_id,
                encode(o.sha256, 'hex') AS sha256_hex, o.size_bytes
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         WHERE f.user_id = {owner_id}
           AND f.deleted_at IS NULL
           AND o.sha256 IN (
               SELECT o2.sha256
               FROM files f2
               JOIN storage_objects o2 ON o2.id = f2.object_id AND o2.user_id = f2.user_id
               WHERE f2.user_id = {owner_id}
                 AND f2.deleted_at IS NULL
               GROUP BY o2.sha256
               HAVING count(*) > 1
               ORDER BY (count(*) - 1) * max(o2.size_bytes) DESC
               LIMIT 50
           )
         ORDER BY o.size_bytes DESC, f.id ASC"
    )
    .select()
    .await?;

    let mut grouped: BTreeMap<String, (i64, Vec<DuplicateFileEntry>)> = BTreeMap::new();
    for row in &rows {
        let sha: String = row.try_get("sha256_hex")?;
        let size_bytes: i64 = row.try_get("size_bytes")?;
        let entry = DuplicateFileEntry {
            id: row.try_get::<i64>("file_id")?.to_string(),
            name: row.try_get("name")?,
            directory_id: row.try_get::<Option<i64>>("directory_id")?.map(|d| d.to_string()),
        };
        grouped
            .entry(sha)
            .or_insert_with(|| (size_bytes, Vec::new()))
            .1
            .push(entry);
    }

    let mut groups = Vec::with_capacity(grouped.len());
    let mut total_reclaimable_bytes: i64 = 0;
    for (sha256, (size_bytes, files)) in grouped {
        let copy_count = i64::try_from(files.len()).unwrap_or(i64::MAX);
        if copy_count <= 1 {
            continue;
        }
        let reclaimable_bytes = size_bytes.saturating_mul(copy_count - 1);
        total_reclaimable_bytes = total_reclaimable_bytes.saturating_add(reclaimable_bytes);
        groups.push(DuplicateFileGroup {
            sha256,
            size_bytes,
            copy_count,
            reclaimable_bytes,
            files,
        });
    }
    groups.sort_by_key(|a| std::cmp::Reverse(a.reclaimable_bytes));

    Ok(DuplicateReport {
        total_groups: groups.len(),
        total_reclaimable_bytes,
        groups,
    })
}

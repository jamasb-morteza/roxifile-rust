//! Idempotent import of legacy folders for already-imported accounts. Files are intentionally
//! not imported: they need verified provider evidence that legacy sessions cannot supply.
use super::entries::valid_name;
use crate::domains::catalog::dto::legacy_import::{DirectoryImportReport, LegacyDirectory, utc_timestamp};
use laravel::db;

async fn mapped(entity: &str, legacy_id: i64) -> laravel::Result<Option<i64>> {
    db::query!("SELECT new_id FROM legacy_import_map WHERE entity = {entity} AND legacy_id = {legacy_id}")
        .scalar::<i64>()
        .await
}

/// Runs inside the caller's transaction so dry runs can roll everything back together.
pub async fn import_directories(directories: &[LegacyDirectory]) -> laravel::Result<DirectoryImportReport> {
    let mut report = DirectoryImportReport::default();
    {
        let mut pending: Vec<&LegacyDirectory> = directories.iter().collect();
        while !pending.is_empty() {
            let before = pending.len();
            let mut deferred = Vec::new();
            for dir in pending {
                let legacy_id = dir.id;
                if mapped("directory", legacy_id).await?.is_some() {
                    report.skipped_existing += 1;
                    continue;
                }
                let Some(owner) = mapped("user", dir.user_id).await? else {
                    report
                        .invalid
                        .push(format!("directory {legacy_id}: owner was not imported"));
                    continue;
                };
                if !valid_name(&dir.name) {
                    report.invalid.push(format!("directory {legacy_id}: invalid name"));
                    continue;
                }
                let parent = match dir.parent_id {
                    None => None,
                    Some(parent_legacy) => match mapped("directory", parent_legacy).await? {
                        Some(id) => Some(id),
                        None => {
                            deferred.push(dir);
                            continue;
                        }
                    },
                };
                let name = &dir.name;
                let deleted = utc_timestamp(&dir.deleted_at);
                let created = utc_timestamp(&dir.created_at);
                let taken = db::query!(
                    "SELECT EXISTS(SELECT 1 FROM directories
                     WHERE user_id = {owner} AND parent_id IS NOT DISTINCT FROM {parent}::bigint
                       AND name = {name} AND deleted_at IS NULL)"
                )
                .scalar::<bool>()
                .await?
                    == Some(true);
                if taken && deleted.is_none() {
                    report
                        .conflicts
                        .push(format!("directory {legacy_id}: sibling name already exists"));
                    continue;
                }
                let new_id = db::query!(
                    "INSERT INTO directories(user_id, parent_id, name, deleted_at, created_at)
                     VALUES({owner}, {parent}::bigint, {name}, CAST({deleted} AS timestamptz),
                            COALESCE(CAST({created} AS timestamptz), clock_timestamp()))
                     RETURNING id"
                )
                .insert_returning()
                .await?
                .ok_or_else(|| laravel::abort_with(500, "Directory insert failed."))?
                .try_get::<i64>("id")?;
                db::query!(
                    "INSERT INTO legacy_import_map(entity, legacy_id, new_id) VALUES('directory', {legacy_id}, {new_id})"
                )
                .insert()
                .await?;
                report.imported += 1;
            }
            if deferred.len() == before {
                for dir in deferred {
                    report
                        .invalid
                        .push(format!("directory {}: parent missing or cyclic", dir.id));
                }
                break;
            }
            pending = deferred;
        }
    }
    Ok(report)
}

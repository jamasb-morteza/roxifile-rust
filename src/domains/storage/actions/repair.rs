use crate::domains::storage::dto::repair::RepairStatus;

pub(crate) async fn repair_status(
    user_id: i64,
    object_id: i64,
    cache: bool,
    before: Option<i32>,
) -> laravel::Result<Vec<RepairStatus>> {
    let target = if cache { "cache" } else { "data" };
    let rows = laravel::db::query!(
        "SELECT generation,target,CASE WHEN abandoned_at IS NOT NULL THEN 'abandoned' WHEN released_at IS NOT NULL THEN 'released' WHEN release_requested_at IS NOT NULL THEN 'release_pending' ELSE state END AS state,damaged_bytes,CASE WHEN released_at IS NULL AND abandoned_at IS NULL THEN reserved_bytes ELSE 0 END AS reserved_bytes,started_at::text AS started,completed_at::text AS completed
        FROM source_repairs WHERE user_id={user_id} AND object_id={object_id} AND target={target} AND (CAST({before} AS integer) IS NULL OR generation<{before}) ORDER BY generation DESC LIMIT 50"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(RepairStatus {
                generation: row.try_get("generation")?,
                target: row.try_get("target")?,
                state: row.try_get("state")?,
                damaged_bytes: row.try_get("damaged_bytes")?,
                reserved_bytes: row.try_get("reserved_bytes")?,
                started: row.try_get("started")?,
                completed: row.try_get("completed")?,
            })
        })
        .collect()
}

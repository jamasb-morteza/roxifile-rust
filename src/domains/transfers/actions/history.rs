use super::super::dto::history::{HistoryCursor, HistoryEntry, HistoryPage, cursor_values};
use crate::{domains::catalog, models::User};
use laravel::db;

const PAGE_SIZE: i64 = 50;

pub(in crate::domains::transfers) async fn get_transfer_history(
    user: &User,
    cursor: HistoryCursor,
) -> laravel::Result<HistoryPage> {
    let owner = catalog::owner(user)?;
    let (before_completed_at, before_id) = cursor_values(cursor.before.as_deref())?;
    let limit = PAGE_SIZE + 1;
    let rows = db::query!(
        "SELECT id,tus_id::text AS transfer_id,tus_metadata,total_bytes,
            floor(extract(epoch FROM destination_verified_at))::bigint AS completed_at,
            floor(extract(epoch FROM destination_verified_at)*1000000)::bigint AS completed_at_cursor
         FROM upload_transfers
         WHERE user_id={owner} AND tus_enabled AND state='completed' AND destination_verified_at IS NOT NULL
            AND (floor(extract(epoch FROM destination_verified_at)*1000000)::bigint,id)<({before_completed_at},{before_id})
         ORDER BY destination_verified_at DESC,id DESC LIMIT {limit}"
    )
    .select()
    .await?;
    let more = rows.len() > PAGE_SIZE as usize;
    let mut data = Vec::with_capacity(rows.len().min(PAGE_SIZE as usize));
    let mut last_cursor = None;
    for row in rows.into_iter().take(PAGE_SIZE as usize) {
        let id: i64 = row.try_get("id")?;
        data.push(HistoryEntry {
            transfer_id: row.try_get("transfer_id")?,
            name: catalog::display_name(id, &row.try_get::<String>("tus_metadata")?),
            size_bytes: row.try_get::<i64>("total_bytes")?.to_string(),
            completed_at_unix: row.try_get::<i64>("completed_at")?.to_string(),
        });
        last_cursor = Some((row.try_get::<i64>("completed_at_cursor")?, id));
    }
    let next_cursor = more.then(|| {
        let (completed_at, id) = last_cursor.unwrap();
        format!("{completed_at}:{id}")
    });
    Ok(HistoryPage { data, next_cursor })
}

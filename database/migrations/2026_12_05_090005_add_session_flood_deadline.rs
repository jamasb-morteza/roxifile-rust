use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.timestamp_tz("flood_until").precision(6).nullable();
        })
        .await?;

    // Existing cache retry records have no reason column. Conservatively
    // preserve their wait as the existing scheduler already does.
    tx.query("UPDATE telegram_sessions s SET flood_until=w.deadline FROM (SELECT session_id,MAX(deadline) AS deadline FROM (
        SELECT b.session_id,MAX(t.retry_at) AS deadline FROM telegram_upload_bindings b
        JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
        WHERE t.retry_class='rate_limited' AND t.retry_at>clock_timestamp() GROUP BY b.session_id
        UNION ALL
        SELECT b.session_id,MAX(c.retry_at) FROM telegram_upload_bindings b
        JOIN download_cache c ON c.object_id=b.transfer_id AND c.user_id=b.user_id
        WHERE c.state='retry_waiting' AND c.retry_at>clock_timestamp() GROUP BY b.session_id
    ) waits GROUP BY session_id) w WHERE s.id=w.session_id")
        .statement()
        .await?;

    Ok(())
}

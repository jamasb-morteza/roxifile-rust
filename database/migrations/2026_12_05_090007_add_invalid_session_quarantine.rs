use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table
                .timestamp_tz("invalid_session_at")
                .precision(6)
                .nullable();
            table.check(
                "telegram_sessions_invalid_session_guard",
                db::raw!("invalid_session_at IS NULL OR state='invalidated' OR owner_token IS NOT NULL"),
            );
        })
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table.drop_check("upload_transfers_retry_class_check");
            table.check(
                "upload_transfers_retry_class_check",
                db::raw!(
                    "retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session')"
                ),
            );
        })
        .await?;

    Ok(())
}

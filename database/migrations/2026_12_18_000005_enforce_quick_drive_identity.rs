use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE UNIQUE INDEX managed_quick_drive_active_user ON managed_telegram_drives(user_id) WHERE state='active'",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("managed_telegram_pairings", |table| {
            table
                .unique([
                    "id",
                    "user_id",
                    "managed_account_id",
                    "service_session_id",
                    "peer_id",
                ])
                .name("managed_telegram_pairings_id_user_id_managed_account_id_ser_key");
        })
        .await?;

    tx.schema()
        .alter("managed_telegram_drives", |table| {
            table
                .foreign([
                    "pairing_id",
                    "user_id",
                    "managed_account_id",
                    "service_session_id",
                    "peer_id",
                ])
                .references(
                    "managed_telegram_pairings",
                    [
                        "id",
                        "user_id",
                        "managed_account_id",
                        "service_session_id",
                        "peer_id",
                    ],
                )
                .name("quick_drive_pairing_identity");
        })
        .await?;

    Ok(())
}

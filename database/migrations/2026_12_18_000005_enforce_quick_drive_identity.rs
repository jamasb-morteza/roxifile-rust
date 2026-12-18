use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE UNIQUE INDEX managed_quick_drive_active_user ON managed_telegram_drives(user_id) WHERE state='active'",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE managed_telegram_pairings ADD UNIQUE (id,user_id,managed_account_id,service_session_id,peer_id)",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE managed_telegram_drives ADD CONSTRAINT quick_drive_pairing_identity
        FOREIGN KEY (pairing_id,user_id,managed_account_id,service_session_id,peer_id)
        REFERENCES managed_telegram_pairings(id,user_id,managed_account_id,service_session_id,peer_id)",
    )
    .statement()
    .await?;
    Ok(())
}

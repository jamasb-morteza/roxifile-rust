use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE managed_telegram_drives ADD UNIQUE (id,user_id,managed_account_id,service_session_id,peer_id)").statement().await?;
    tx.query("ALTER TABLE managed_telegram_accounts ADD UNIQUE (id,session_id,telegram_account_id)").statement().await?;
    tx.query("CREATE TABLE managed_telegram_uploads (
        transfer_id BIGINT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        drive_id BIGINT NOT NULL,
        generation BIGINT NOT NULL CHECK (generation>0),
        managed_account_id BIGINT NOT NULL,
        session_id BIGINT NOT NULL,
        telegram_account_id BIGINT NOT NULL,
        peer_id BIGINT NOT NULL,
        dc_id INTEGER NOT NULL CHECK (dc_id BETWEEN 1 AND 5),
        created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
        FOREIGN KEY (transfer_id,user_id) REFERENCES upload_transfers(id,user_id),
        FOREIGN KEY (drive_id,user_id,managed_account_id,session_id,peer_id)
          REFERENCES managed_telegram_drives(id,user_id,managed_account_id,service_session_id,peer_id),
        FOREIGN KEY (managed_account_id,session_id,telegram_account_id)
          REFERENCES managed_telegram_accounts(id,session_id,telegram_account_id)
    )").statement().await?;
    tx.query("CREATE INDEX managed_upload_drive ON managed_telegram_uploads(drive_id,transfer_id)").statement().await?;
    tx.query("CREATE INDEX managed_upload_owner ON managed_telegram_uploads(user_id,transfer_id)").statement().await?;
    tx.query("ALTER VIEW storage_quota_charges RENAME TO personal_storage_quota_charges").statement().await?;
    tx.query("CREATE VIEW storage_quota_charges AS
        SELECT * FROM personal_storage_quota_charges
        UNION ALL
        SELECT b.user_id,b.transfer_id,b.session_id,t.total_bytes,
            CASE WHEN r.object_id IS NOT NULL THEN 'retirement_pending'
                 WHEN o.id IS NOT NULL AND t.state='completed' THEN 'verified'
                 ELSE 'reserved' END
        FROM managed_telegram_uploads b
        JOIN upload_transfers t ON (t.id,t.user_id)=(b.transfer_id,b.user_id)
        LEFT JOIN storage_objects o ON (o.id,o.user_id)=(t.id,t.user_id)
        LEFT JOIN storage_object_deletion_requests r ON (r.object_id,r.user_id)=(o.id,o.user_id)
        WHERE r.state IS DISTINCT FROM 'reclaimed'
          AND NOT (t.state='cancelled' AND t.spool_state='cleaned'
            AND t.publication_key IS NULL AND t.file_identifier IS NULL AND o.id IS NULL
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.acknowledged_at IS NULL))").statement().await?;
    Ok(())
}

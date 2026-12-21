use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE storage_provider_transfers
            ADD COLUMN source_object_id BIGINT,
            ADD COLUMN telegram_account_id BIGINT,
            ADD COLUMN telegram_upload_id BIGINT UNIQUE REFERENCES upload_transfers(id) ON DELETE SET NULL,
            ADD COLUMN mesh_root_id BIGINT,
            ADD COLUMN mesh_root_identity VARCHAR(255),
            ADD COLUMN mesh_publish_authorized_at TIMESTAMPTZ(6)",
    ).statement().await?;
    tx.query(
        "CREATE INDEX storage_provider_mesh_work ON storage_provider_transfers(user_id,mesh_root_id,updated_at,id)
         WHERE mesh_root_id IS NOT NULL AND status IN ('pending','in_progress')",
    ).statement().await?;
    // Old stages never bound a mount or a source version. Never dispatch them to a newly installed agent.
    tx.query(
        "UPDATE storage_provider_transfers
         SET status='failed', verified=false, completed_at=NULL, updated_at=clock_timestamp(),
             error_message='Legacy transfer lacks destination evidence. Check both locations before submitting again.'
         WHERE source_kind IN ('mesh','telegram') AND destination_kind IN ('mesh','telegram')
           AND (status IN ('pending','in_progress','verified') OR
                (status='completed' AND NOT EXISTS (
                    SELECT 1 FROM upload_transfers u JOIN telegram_upload_bindings b ON b.transfer_id=u.id AND b.user_id=u.user_id
                    WHERE u.user_id=storage_provider_transfers.user_id AND u.state='completed'
                    AND storage_provider_transfers.destination_ref=concat('telegram:',b.session_id,':transfer:',u.id)
                    AND u.verified_bytes=storage_provider_transfers.bytes_total AND u.destination_verified_at IS NOT NULL
                    AND encode(u.verified_digest,'hex')=storage_provider_transfers.source_sha256)))",
    ).statement().await?;
    Ok(())
}

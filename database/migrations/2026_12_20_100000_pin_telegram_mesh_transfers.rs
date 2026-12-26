use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("storage_provider_transfers", |table| {
            table.big_integer("source_object_id").nullable();
            table.big_integer("telegram_account_id").nullable();
            table.big_integer("telegram_upload_id").nullable();
            table.big_integer("mesh_root_id").nullable();
            table.string("mesh_root_identity").length(255).nullable();
            table
                .timestamp_tz("mesh_publish_authorized_at")
                .precision(6)
                .nullable();

            table
                .unique("telegram_upload_id")
                .name("storage_provider_transfers_telegram_upload_id_key");
            table
                .foreign("telegram_upload_id")
                .references("upload_transfers", "id")
                .name("storage_provider_transfers_telegram_upload_id_fkey")
                .null_on_delete();
        })
        .await?;

    tx.query(
        "CREATE INDEX storage_provider_mesh_work ON storage_provider_transfers(user_id,mesh_root_id,updated_at,id)
         WHERE mesh_root_id IS NOT NULL AND status IN ('pending','in_progress')",
    )
    .statement()
    .await?;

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
    )
    .statement()
    .await?;

    Ok(())
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // All Telegram generation receipts reserve their numeric client identifier.
    // Keep retired generations reserved too; generic opaque handles are unaffected.
    // Fail rather than rewrite existing conflicting remote identifiers.
    tx.query("CREATE UNIQUE INDEX upload_provider_generations_telegram_file_id_unique
        ON upload_provider_generations ((split_part(provider_upload_id, ':', 5)))
        WHERE provider_upload_id LIKE 'telegram:%'").statement().await?;
    Ok(())
}

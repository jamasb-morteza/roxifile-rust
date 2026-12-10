use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE account_totp_factors (
            user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            secret_base32 VARCHAR(128) NOT NULL,
            confirmed_at TIMESTAMPTZ(6),
            last_used_step BIGINT,
            recovery_hashes JSONB NOT NULL DEFAULT '[]'::jsonb,
            created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            updated_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp()
        )",
    )
    .statement()
    .await?;
    Ok(())
}

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE managed_telegram_accounts
         DROP CONSTRAINT managed_telegram_accounts_state_check,
         ADD CONSTRAINT managed_telegram_accounts_state_check CHECK (state IN ('paused','pairing')),
         ADD COLUMN label TEXT NOT NULL DEFAULT 'RoxiFile Storage' CHECK (char_length(label) BETWEEN 1 AND 120),
         ADD COLUMN username TEXT NOT NULL DEFAULT '' CHECK (char_length(username) <= 64),
         ADD COLUMN username_verified_at TIMESTAMPTZ(6),
         ADD COLUMN quota_mib BIGINT NOT NULL DEFAULT 1024 CHECK (quota_mib BETWEEN 1 AND 1048576),
         ADD COLUMN max_file_mib BIGINT NOT NULL DEFAULT 100 CHECK (max_file_mib BETWEEN 1 AND quota_mib),
         ADD COLUMN max_users BIGINT NOT NULL DEFAULT 1000 CHECK (max_users BETWEEN 1 AND 100000)",
    )
    .statement()
    .await?;
    Ok(())
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE account_telegram_identities DROP CONSTRAINT account_telegram_identities_pkey",
        "ALTER TABLE account_telegram_identities ALTER COLUMN telegram_user_id DROP NOT NULL",
        "ALTER TABLE account_telegram_identities DROP CONSTRAINT IF EXISTS account_telegram_identities_user_id_key",
        "ALTER TABLE account_telegram_identities ADD PRIMARY KEY (user_id)",
        "CREATE UNIQUE INDEX account_telegram_identities_tg_id_uniq ON account_telegram_identities(telegram_user_id) WHERE telegram_user_id IS NOT NULL",
        "DROP INDEX IF EXISTS account_telegram_identities_username_idx",
        "CREATE UNIQUE INDEX account_telegram_identities_username_uniq ON account_telegram_identities(lower(username)) WHERE username IS NOT NULL",
        "ALTER TABLE account_telegram_login_codes ALTER COLUMN telegram_user_id DROP NOT NULL",
        "ALTER TABLE account_telegram_login_codes ADD COLUMN target_username VARCHAR(64)",
        "CREATE INDEX account_telegram_login_codes_user_purpose_idx ON account_telegram_login_codes(user_id, purpose, consumed_at)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

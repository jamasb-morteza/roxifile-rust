use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("account_telegram_identities", |table| {
            table.drop_primary();
        })
        .await?;

    tx.query("ALTER TABLE account_telegram_identities ALTER COLUMN telegram_user_id DROP NOT NULL")
        .statement()
        .await?;

    tx.schema()
        .alter("account_telegram_identities", |table| {
            table.drop_unique("account_telegram_identities_user_id_key");
            table.primary("user_id");
        })
        .await?;

    tx.query("CREATE UNIQUE INDEX account_telegram_identities_tg_id_uniq ON account_telegram_identities(telegram_user_id) WHERE telegram_user_id IS NOT NULL")
        .statement()
        .await?;
    tx.query("DROP INDEX IF EXISTS account_telegram_identities_username_idx")
        .statement()
        .await?;
    tx.query("CREATE UNIQUE INDEX account_telegram_identities_username_uniq ON account_telegram_identities(lower(username)) WHERE username IS NOT NULL")
        .statement()
        .await?;
    tx.query("ALTER TABLE account_telegram_login_codes ALTER COLUMN telegram_user_id DROP NOT NULL")
        .statement()
        .await?;

    tx.schema()
        .alter("account_telegram_login_codes", |table| {
            table.string("target_username").length(64).nullable();
            table
                .index(["user_id", "purpose", "consumed_at"])
                .name("account_telegram_login_codes_user_purpose_idx");
        })
        .await?;

    Ok(())
}

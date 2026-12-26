use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("managed_telegram_accounts", |table| {
            table.drop_check("managed_telegram_accounts_state_check");
            table.check(
                "managed_telegram_accounts_state_check",
                db::raw!("state IN ('paused','pairing')"),
            );
            table.text("label").default("RoxiFile Storage");
            table.text("username").default("");
            table
                .timestamp_tz("username_verified_at")
                .precision(6)
                .nullable();
            table.big_integer("quota_mib").default(1024);
            table.big_integer("max_file_mib").default(100);
            table.big_integer("max_users").default(1000);

            table.check(
                "managed_telegram_accounts_label_check",
                db::raw!("char_length(label) BETWEEN 1 AND 120"),
            );
            table.check(
                "managed_telegram_accounts_username_check",
                db::raw!("char_length(username) <= 64"),
            );
            table.check(
                "managed_telegram_accounts_quota_mib_check",
                db::raw!("quota_mib BETWEEN 1 AND 1048576"),
            );
            table.check(
                "managed_telegram_accounts_check",
                db::raw!("max_file_mib BETWEEN 1 AND quota_mib"),
            );
            table.check(
                "managed_telegram_accounts_max_users_check",
                db::raw!("max_users BETWEEN 1 AND 100000"),
            );
        })
        .await?;

    Ok(())
}

use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.integer("verified_home_dc").nullable();
            table
                .unique(["id", "user_id", "telegram_account_id"])
                .name("telegram_sessions_identity_unique");
            table.check(
                "telegram_sessions_verified_home_dc_check",
                db::raw!("verified_home_dc BETWEEN 1 AND 5"),
            );
            table.check(
                "telegram_sessions_verified_dc_check",
                db::raw!("verified_home_dc IS NULL OR state='authorized'"),
            );
        })
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table
                .unique(["id", "user_id"])
                .name("upload_transfers_owner_unique");
        })
        .await?;

    tx.schema()
        .create("telegram_upload_bindings", |table| {
            table.big_integer("transfer_id").primary();
            table.big_integer("user_id");
            table.big_integer("session_id");
            table.big_integer("account_id");
            table.integer("dc_id");
            table.text("destination").default("saved_messages");
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "telegram_upload_bindings_account_id_check",
                db::raw!("account_id>0"),
            );
            table.check(
                "telegram_upload_bindings_dc_id_check",
                db::raw!("dc_id BETWEEN 1 AND 5"),
            );
            table.check(
                "telegram_upload_bindings_destination_check",
                db::raw!("destination='saved_messages'"),
            );
            table
                .foreign(["transfer_id", "user_id"])
                .references("upload_transfers", ["id", "user_id"])
                .name("telegram_upload_bindings_transfer_id_user_id_fkey")
                .restrict_on_delete();
            table
                .foreign(["session_id", "user_id", "account_id"])
                .references("telegram_sessions", ["id", "user_id", "telegram_account_id"])
                .name("telegram_upload_bindings_session_id_user_id_account_id_fkey")
                .restrict_on_delete();
            table
                .index(["session_id", "transfer_id"])
                .name("telegram_upload_bindings_session_idx");
        })
        .await?;

    Ok(())
}

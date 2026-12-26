use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.uuid("spool_key").nullable();
            table.unique("spool_key").name("upload_transfers_spool_key_key");
            table.check(
                "upload_managed_spool_check",
                db::raw!("spool_key IS NULL OR total_bytes >= 0"),
            );
        })
        .await?;

    tx.schema()
        .create("upload_spool_budget", |table| {
            table.boolean("singleton").primary();
            table.text("root_identity");
            table.big_integer("global_limit");
            table.big_integer("user_limit");

            table.check("upload_spool_budget_singleton_check", db::raw!("singleton"));
            table.check(
                "upload_spool_budget_global_limit_check",
                db::raw!("global_limit > 0"),
            );
            table.check(
                "upload_spool_budget_check",
                db::raw!("user_limit > 0 AND user_limit <= global_limit"),
            );
        })
        .await?;

    tx.query("CREATE INDEX upload_spool_reserved_idx ON upload_transfers (user_id) INCLUDE (total_bytes) WHERE spool_key IS NOT NULL AND spool_state <> 'cleaned'")
        .statement()
        .await?;

    Ok(())
}

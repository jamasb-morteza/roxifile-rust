use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("account_google_identities", |table| {
            table.string("subject").primary();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
        })
        .await
}

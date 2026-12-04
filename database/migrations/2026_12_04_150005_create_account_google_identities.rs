use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("account_google_identities", |table| {
            table.string("subject").primary();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
        })
        .await
}

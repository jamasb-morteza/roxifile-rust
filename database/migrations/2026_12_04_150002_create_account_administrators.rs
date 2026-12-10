use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("account_administrators", |table| {
            table.foreign_id("user_id").primary().constrained().cascade_on_delete();
        })
        .await
}

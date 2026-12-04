use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("account_administrators", |table| {
            table.foreign_id("user_id").primary().constrained().cascade_on_delete();
        })
        .await
}

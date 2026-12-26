use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("webhook_deliveries", |table| {
            table.text("payload_raw").nullable();
        })
        .await
}

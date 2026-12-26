use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("source_repairs", |table| {
            table.integer("generation").default(1);
            table.check(
                "source_repairs_generation_check",
                db::raw!("generation BETWEEN 1 AND 1000"),
            );
            table.drop_primary();
            table.primary(["object_id", "target", "generation"]);
        })
        .await?;

    tx.query("CREATE UNIQUE INDEX source_repairs_one_active_idx ON source_repairs(object_id,target) WHERE released_at IS NULL AND abandoned_at IS NULL")
        .statement()
        .await?;

    Ok(())
}

use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_transfers", |table| {
            table.string("priority").length(8).default("normal");
            table.check(
                "mesh_transfers_priority_check",
                db::raw!("priority IN ('low','normal','high')"),
            );
        })
        .await?;

    tx.schema()
        .alter("mesh_qos_policy", |table| {
            table.boolean("adaptive_enabled").default(false);
        })
        .await?;

    Ok(())
}

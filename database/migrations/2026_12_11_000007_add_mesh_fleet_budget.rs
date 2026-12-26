use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_qos_policy", |table| {
            table.big_integer("fleet_mib").default(0);
            table.check(
                "mesh_qos_policy_fleet_mib_check",
                db::raw!("fleet_mib = 0 OR fleet_mib BETWEEN 32 AND 16384"),
            );
        })
        .await?;

    Ok(())
}

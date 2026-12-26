use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_devices", |table| {
            table.integer("lan_protocol_version").default(0);
            table.check(
                "mesh_devices_lan_protocol_version_check",
                db::raw!("lan_protocol_version IN (0, 1)"),
            );
        })
        .await?;

    tx.schema()
        .alter("mesh_transfers", |table| {
            table.boolean("lan_scoped").default(false);
            table.check(
                "mesh_transfers_check",
                db::raw!("NOT lan_scoped OR transport_mode = 'lan_direct'"),
            );
        })
        .await?;

    Ok(())
}

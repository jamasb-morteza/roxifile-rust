use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_devices", |table| {
            table.integer("quic_protocol_version").default(0);
            table.check(
                "mesh_devices_quic_protocol_version_check",
                db::raw!("quic_protocol_version IN (0, 3)"),
            );
        })
        .await?;

    Ok(())
}

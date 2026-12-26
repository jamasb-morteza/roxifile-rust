use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_devices", |table| {
            table.string("qos_session").length(64).nullable();
        })
        .await?;

    // Do not cascade delete a grant: a disconnected/revoked process may still hold it.
    tx.schema()
        .create("mesh_bandwidth_leases", |table| {
            table.big_integer("device_id");
            table.big_integer("user_id");
            table.boolean("outgoing");
            table.string("session_id").length(64);
            table.big_integer("rate_bps");
            table.timestamp_tz("expires_at").precision(6);
            table.primary(["device_id", "outgoing"]);
            table.check(
                "mesh_bandwidth_leases_rate_bps_check",
                db::raw!("rate_bps BETWEEN 65536 AND 1073741824"),
            );
            table.index("expires_at").name("mesh_bandwidth_leases_expiry_idx");
        })
        .await?;

    Ok(())
}

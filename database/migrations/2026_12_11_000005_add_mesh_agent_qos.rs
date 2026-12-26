use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_qos_policy", |table| {
            table.big_integer("upload_mib").default(8);
            table.big_integer("download_mib").default(8);
            table.check(
                "mesh_qos_policy_upload_mib_check",
                db::raw!("upload_mib BETWEEN 1 AND 1024"),
            );
            table.check(
                "mesh_qos_policy_download_mib_check",
                db::raw!("download_mib BETWEEN 1 AND 1024"),
            );
        })
        .await?;

    tx.schema()
        .alter("mesh_devices", |table| {
            table.jsonb("qos_sample").nullable();
            table.timestamp_tz("qos_sampled_at").precision(6).nullable();
            table.check(
                "mesh_qos_sample_pair",
                db::raw!("(qos_sample IS NULL) = (qos_sampled_at IS NULL)"),
            );
        })
        .await?;

    Ok(())
}

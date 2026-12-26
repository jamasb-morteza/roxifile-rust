use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.boolean("tus_enabled").default(false);
            table.uuid("tus_id").default(db::raw!("gen_random_uuid()"));
            table.timestamp_tz("tus_expires_at").precision(6).nullable();
            table.text("tus_metadata").default("");
            table.timestamp_tz("tus_terminated_at").precision(6).nullable();
            table.big_integer("ingress_fence").default(0);
            table.string("ingress_lease_owner").length(128).nullable();
            table
                .timestamp_tz("ingress_lease_expires_at")
                .precision(6)
                .nullable();

            table.unique("tus_id").name("upload_transfers_tus_id_unique");
            table.check(
                "upload_transfers_ingress_fence_check",
                db::raw!("ingress_fence >= 0"),
            );
            table.check(
                "upload_transfers_tus_expiry_check",
                db::raw!("tus_enabled = (tus_expires_at IS NOT NULL)"),
            );
            table.check(
                "upload_transfers_tus_metadata_check",
                db::raw!("tus_enabled OR (tus_metadata = '' AND tus_terminated_at IS NULL)"),
            );
            table.check(
                "upload_transfers_ingress_lease_pair_check",
                db::raw!("(ingress_lease_owner IS NULL) = (ingress_lease_expires_at IS NULL)"),
            );
            table.check(
                "upload_transfers_ingress_lease_fence_check",
                db::raw!("ingress_lease_owner IS NULL OR ingress_fence > 0"),
            );
        })
        .await?;

    tx.query("CREATE INDEX upload_transfers_tus_owner_idx ON upload_transfers (user_id, tus_id) WHERE tus_enabled")
        .statement()
        .await?;
    tx.query("CREATE INDEX upload_transfers_ingress_lease_idx ON upload_transfers (ingress_lease_expires_at) WHERE ingress_lease_expires_at IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}

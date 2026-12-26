use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_devices", |table| {
            table.drop_check("mesh_devices_lan_protocol_version_check");
            table.check(
                "mesh_devices_lan_protocol_version_check",
                db::raw!("lan_protocol_version IN (0,1,2)"),
            );
            table.text("lan_public_key").nullable();
            table
                .unique("lan_public_key")
                .name("mesh_devices_lan_public_key_key");
            table.check(
                "mesh_devices_lan_public_key_check",
                db::raw!(
                    "lan_public_key IS NULL OR (length(lan_public_key)=64 AND lan_public_key ~ '^[0-9a-f]+$')"
                ),
            );
            table.check(
                "mesh_devices_lan_identity_required",
                db::raw!("lan_protocol_version<>2 OR lan_public_key IS NOT NULL"),
            );
        })
        .await?;

    tx.schema()
        .alter("mesh_transfers", |table| {
            table.text("lan_source_key").nullable();
            table.text("lan_dest_key").nullable();
            table.check(
                "mesh_transfer_lan_identity_pair",
                db::raw!(
                    "(lan_source_key IS NULL AND lan_dest_key IS NULL) OR (lan_scoped AND lan_source_key IS NOT NULL AND lan_dest_key IS NOT NULL AND lan_source_key<>lan_dest_key AND length(lan_source_key)=64 AND length(lan_dest_key)=64 AND lan_source_key ~ '^[0-9a-f]+$' AND lan_dest_key ~ '^[0-9a-f]+$')"
                ),
            );
        })
        .await?;

    Ok(())
}

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE mesh_devices DROP CONSTRAINT mesh_devices_lan_protocol_version_check",
        "ALTER TABLE mesh_devices ADD CONSTRAINT mesh_devices_lan_protocol_version_check CHECK (lan_protocol_version IN (0,1,2))",
        "ALTER TABLE mesh_devices ADD COLUMN lan_public_key TEXT UNIQUE CHECK (lan_public_key IS NULL OR (length(lan_public_key)=64 AND lan_public_key ~ '^[0-9a-f]+$'))",
        "ALTER TABLE mesh_devices ADD CONSTRAINT mesh_devices_lan_identity_required CHECK (lan_protocol_version<>2 OR lan_public_key IS NOT NULL)",
        "ALTER TABLE mesh_transfers ADD COLUMN lan_source_key TEXT, ADD COLUMN lan_dest_key TEXT",
        "ALTER TABLE mesh_transfers ADD CONSTRAINT mesh_transfer_lan_identity_pair CHECK ((lan_source_key IS NULL AND lan_dest_key IS NULL) OR (lan_scoped AND lan_source_key IS NOT NULL AND lan_dest_key IS NOT NULL AND lan_source_key<>lan_dest_key AND length(lan_source_key)=64 AND length(lan_dest_key)=64 AND lan_source_key ~ '^[0-9a-f]+$' AND lan_dest_key ~ '^[0-9a-f]+$'))",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

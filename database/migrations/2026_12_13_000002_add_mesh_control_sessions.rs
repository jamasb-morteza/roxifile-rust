use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_devices", |table| {
            table.boolean("control_session_required").default(false);
            table.text("control_session_hash").nullable();
            table
                .timestamp_tz("control_session_expires_at")
                .precision(6)
                .nullable();
            table.check(
                "mesh_control_session_valid",
                db::raw!(
                    "(control_session_hash IS NULL AND control_session_expires_at IS NULL) OR (control_session_required AND control_session_hash IS NOT NULL AND control_session_expires_at IS NOT NULL AND length(control_session_hash)=64 AND control_session_hash ~ '^[0-9a-f]+$')"
                ),
            );
        })
        .await?;

    Ok(())
}

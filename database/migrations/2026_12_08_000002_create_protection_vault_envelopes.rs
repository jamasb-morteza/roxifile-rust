use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Opaque wrapped-key envelope only: the server never receives vault passwords,
    // recovery secrets or raw vault keys.
    tx.schema()
        .create("protection_vault_envelopes", |table| {
            table.big_integer("user_id");
            table.big_integer("connection_id");
            table.text("envelope_json");
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .default(db::raw!("clock_timestamp()"));

            table.primary(["user_id", "connection_id"]);

            table.check(
                "protection_vault_envelopes_envelope_json_check",
                db::raw!("octet_length(envelope_json) <= 2048"),
            );

            table
                .foreign("user_id")
                .references("users", "id")
                .name("protection_vault_envelopes_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("connection_id")
                .references("telegram_sessions", "id")
                .name("protection_vault_envelopes_connection_id_fkey")
                .cascade_on_delete();
        })
        .await
}

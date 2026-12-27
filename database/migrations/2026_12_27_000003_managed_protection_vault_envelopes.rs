use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Opaque wrapped-key envelope per beneficiary + Managed Telegram drive.
    // Separate from personal `protection_vault_envelopes` so IDs never collide
    // and the service account owner never shares vault scope with beneficiaries.
    tx.schema()
        .create("managed_protection_vault_envelopes", |table| {
            table.id();
            table.big_integer("user_id");
            table.big_integer("drive_id");
            table.text("envelope_json");
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["user_id", "drive_id"])
                .name("managed_protection_vault_envelopes_user_drive_unique");
            table
                .index("drive_id")
                .name("managed_protection_vault_envelopes_drive_id_idx");

            table.check(
                "managed_protection_vault_envelopes_envelope_json_check",
                db::raw!("octet_length(envelope_json) <= 2048"),
            );

            table
                .foreign("user_id")
                .references("users", "id")
                .name("managed_protection_vault_envelopes_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("drive_id")
                .references("managed_telegram_drives", "id")
                .name("managed_protection_vault_envelopes_drive_id_fkey")
                .cascade_on_delete();
        })
        .await
}

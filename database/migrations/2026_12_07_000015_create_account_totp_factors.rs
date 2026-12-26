use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("account_totp_factors", |table| {
            table.big_integer("user_id").primary();
            table.string("secret_base32").length(128);
            table.timestamp_tz("confirmed_at").nullable();
            table.big_integer("last_used_step").nullable();
            table.jsonb("recovery_hashes").default(db::raw!("'[]'::jsonb"));
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .default(db::raw!("clock_timestamp()"));

            table
                .foreign("user_id")
                .references("users", "id")
                .name("account_totp_factors_user_id_fkey")
                .cascade_on_delete();
        })
        .await
}

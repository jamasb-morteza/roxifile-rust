use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mobile_music_taste_signals", |table| {
            table.big_integer("consent_id");
            table.string("fingerprint_hex").length(64);
            table.integer("play_weight");
            table.small_integer("completion_ratio_bp");
            table
                .foreign("consent_id")
                .references("consent_records", "id")
                .name("mobile_taste_consent_fk")
                .cascade_on_delete();
            table.unique(["consent_id", "fingerprint_hex"]).name("mobile_taste_consent_key_uq");
            table.index(["fingerprint_hex", "consent_id"]).name("mobile_taste_key_consent_idx");
            table.check("mobile_taste_key_check", db::raw!("fingerprint_hex ~ '^[0-9a-f]{{64}}$'"));
            table.check("mobile_taste_weight_check", db::raw!("play_weight BETWEEN 1 AND 10000"));
            table.check("mobile_taste_completion_check", db::raw!("completion_ratio_bp BETWEEN 0 AND 10000"));
        })
        .await
}

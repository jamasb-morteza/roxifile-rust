use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.text("verified_phone_tag").nullable();
            table.check(
                "telegram_sessions_check5",
                db::raw!(
                    "verified_phone_tag IS NULL OR \
                    (kind='personal' AND telegram_account_id IS NOT NULL AND length(verified_phone_tag)=43)"
                ),
            );
        })
        .await?;

    tx.query(
        "CREATE INDEX telegram_sessions_verified_phone_idx ON telegram_sessions (verified_phone_tag)
         WHERE verified_phone_tag IS NOT NULL",
    )
    .statement()
    .await?;

    Ok(())
}

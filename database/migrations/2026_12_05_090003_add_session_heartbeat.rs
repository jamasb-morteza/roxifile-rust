use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Existing owned rows deliberately remain unknown, not falsely marked alive.
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.timestamp_tz("last_heartbeat_at").precision(6).nullable();
            table.text("owner_guard_identity").nullable();
            table.check(
                "telegram_sessions_owner_guard_identity_check",
                db::raw!("owner_guard_identity ~ '^[0-9a-f]{{64}}$'"),
            );
            table.check(
                "telegram_session_heartbeat_owner",
                db::raw!(
                    "owner_token IS NOT NULL OR (last_heartbeat_at IS NULL AND owner_guard_identity IS NULL)"
                ),
            );
            table.check(
                "telegram_session_guard_heartbeat",
                db::raw!("owner_guard_identity IS NULL OR last_heartbeat_at IS NOT NULL"),
            );
        })
        .await?;

    tx.query("CREATE INDEX telegram_sessions_heartbeat_idx ON telegram_sessions(last_heartbeat_at,id) WHERE owner_token IS NOT NULL")
        .statement()
        .await?;

    tx.schema()
        .create("telegram_session_recovery_receipts", |table| {
            table.big_integer("session_id");
            table.big_integer("user_id");
            table.big_integer("old_fence");
            table.big_integer("new_fence");
            table
                .timestamp_tz("recovered_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.primary(["session_id", "old_fence"]);
            table.check(
                "telegram_session_recovery_receipts_old_fence_check",
                db::raw!("old_fence>0"),
            );
            table.check(
                "telegram_session_recovery_receipts_check",
                db::raw!("new_fence=old_fence+1"),
            );
            table
                .foreign("session_id")
                .references("telegram_sessions", "id")
                .name("telegram_session_recovery_receipts_session_id_fkey")
                .restrict_on_delete();
            table
                .foreign("user_id")
                .references("users", "id")
                .name("telegram_session_recovery_receipts_user_id_fkey")
                .restrict_on_delete();
        })
        .await?;

    Ok(())
}

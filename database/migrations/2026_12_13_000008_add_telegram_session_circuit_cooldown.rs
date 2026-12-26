use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.text("circuit_state").default("closed");
            table.integer("circuit_failure_count").default(0);
            table.timestamp_tz("circuit_opened_at").precision(6).nullable();
            table.timestamp_tz("cooldown_until").precision(6).nullable();
            table.text("cooldown_reason").nullable();
            table.uuid("circuit_probe_token").nullable();
            table
                .timestamp_tz("circuit_probe_expires_at")
                .precision(6)
                .nullable();
            table.big_integer("circuit_transitions_total").default(0);

            table.check(
                "telegram_sessions_circuit_state_check",
                db::raw!("circuit_state IN ('closed', 'open', 'half_open')"),
            );
            table.check(
                "telegram_sessions_circuit_failure_count_check",
                db::raw!("circuit_failure_count >= 0"),
            );
            table.check(
                "telegram_sessions_circuit_transitions_check",
                db::raw!("circuit_transitions_total >= 0"),
            );
            table.check(
                "telegram_sessions_cooldown_reason_len_check",
                db::raw!("cooldown_reason IS NULL OR char_length(cooldown_reason) <= 64"),
            );
            table.check(
                "telegram_sessions_circuit_probe_pair_check",
                db::raw!("(circuit_probe_token IS NULL) = (circuit_probe_expires_at IS NULL)"),
            );
            table.check(
                "telegram_sessions_circuit_open_cooldown_check",
                db::raw!("circuit_state <> 'open' OR cooldown_until IS NOT NULL"),
            );
            table.check(
                "telegram_sessions_circuit_half_open_probe_check",
                db::raw!("circuit_state <> 'half_open' OR circuit_probe_token IS NOT NULL"),
            );
        })
        .await?;

    tx.query(
        "CREATE INDEX telegram_sessions_circuit_state_idx
         ON telegram_sessions (circuit_state, cooldown_until)
         WHERE state = 'authorized'",
    )
    .statement()
    .await?;

    Ok(())
}

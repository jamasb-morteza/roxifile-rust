use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE telegram_sessions
            ADD COLUMN circuit_state TEXT NOT NULL DEFAULT 'closed',
            ADD COLUMN circuit_failure_count INTEGER NOT NULL DEFAULT 0,
            ADD COLUMN circuit_opened_at TIMESTAMPTZ(6),
            ADD COLUMN cooldown_until TIMESTAMPTZ(6),
            ADD COLUMN cooldown_reason TEXT,
            ADD COLUMN circuit_probe_token UUID,
            ADD COLUMN circuit_probe_expires_at TIMESTAMPTZ(6),
            ADD COLUMN circuit_transitions_total BIGINT NOT NULL DEFAULT 0,
            ADD CONSTRAINT telegram_sessions_circuit_state_check
                CHECK (circuit_state IN ('closed', 'open', 'half_open')),
            ADD CONSTRAINT telegram_sessions_circuit_failure_count_check
                CHECK (circuit_failure_count >= 0),
            ADD CONSTRAINT telegram_sessions_circuit_transitions_check
                CHECK (circuit_transitions_total >= 0),
            ADD CONSTRAINT telegram_sessions_cooldown_reason_len_check
                CHECK (cooldown_reason IS NULL OR char_length(cooldown_reason) <= 64),
            ADD CONSTRAINT telegram_sessions_circuit_probe_pair_check
                CHECK ((circuit_probe_token IS NULL) = (circuit_probe_expires_at IS NULL)),
            ADD CONSTRAINT telegram_sessions_circuit_open_cooldown_check
                CHECK (circuit_state <> 'open' OR cooldown_until IS NOT NULL),
            ADD CONSTRAINT telegram_sessions_circuit_half_open_probe_check
                CHECK (circuit_state <> 'half_open' OR circuit_probe_token IS NOT NULL)",
    )
    .statement()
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

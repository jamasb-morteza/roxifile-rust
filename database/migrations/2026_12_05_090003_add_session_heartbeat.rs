use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Existing owned rows deliberately remain unknown, not falsely marked alive.
    tx.query("ALTER TABLE telegram_sessions ADD COLUMN last_heartbeat_at TIMESTAMPTZ(6),
        ADD COLUMN owner_guard_identity TEXT CHECK(owner_guard_identity ~ '^[0-9a-f]{64}$'),
        ADD CONSTRAINT telegram_session_heartbeat_owner CHECK(owner_token IS NOT NULL OR (last_heartbeat_at IS NULL AND owner_guard_identity IS NULL)),
        ADD CONSTRAINT telegram_session_guard_heartbeat CHECK(owner_guard_identity IS NULL OR last_heartbeat_at IS NOT NULL)").statement().await?;
    tx.query("CREATE INDEX telegram_sessions_heartbeat_idx ON telegram_sessions(last_heartbeat_at,id) WHERE owner_token IS NOT NULL").statement().await?;
    tx.query("CREATE TABLE telegram_session_recovery_receipts (
        session_id BIGINT NOT NULL REFERENCES telegram_sessions(id) ON DELETE RESTRICT,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
        old_fence BIGINT NOT NULL CHECK(old_fence>0),
        new_fence BIGINT NOT NULL CHECK(new_fence=old_fence+1),
        recovered_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        PRIMARY KEY(session_id,old_fence)
    )").statement().await?;
    Ok(())
}

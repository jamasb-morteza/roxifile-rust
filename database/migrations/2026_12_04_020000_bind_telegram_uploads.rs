use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE telegram_sessions
        ADD COLUMN verified_home_dc INTEGER CHECK (verified_home_dc BETWEEN 1 AND 5),
        ADD CONSTRAINT telegram_sessions_identity_unique UNIQUE (id,user_id,telegram_account_id),
        ADD CONSTRAINT telegram_sessions_verified_dc_check CHECK (verified_home_dc IS NULL OR state='authorized')")
        .statement().await?;
    tx.query("ALTER TABLE upload_transfers ADD CONSTRAINT upload_transfers_owner_unique UNIQUE (id,user_id)").statement().await?;
    tx.query("CREATE TABLE telegram_upload_bindings (
        transfer_id BIGINT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        session_id BIGINT NOT NULL,
        account_id BIGINT NOT NULL CHECK (account_id>0),
        dc_id INTEGER NOT NULL CHECK (dc_id BETWEEN 1 AND 5),
        destination TEXT NOT NULL DEFAULT 'saved_messages' CHECK (destination='saved_messages'),
        created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        FOREIGN KEY (transfer_id,user_id) REFERENCES upload_transfers(id,user_id) ON DELETE RESTRICT,
        FOREIGN KEY (session_id,user_id,account_id) REFERENCES telegram_sessions(id,user_id,telegram_account_id) ON DELETE RESTRICT
    )").statement().await?;
    tx.query("CREATE INDEX telegram_upload_bindings_session_idx ON telegram_upload_bindings (session_id,transfer_id)").statement().await?;
    Ok(())
}

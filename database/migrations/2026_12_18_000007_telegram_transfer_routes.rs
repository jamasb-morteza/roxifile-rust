use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Retain revoked routes. A missing binding is otherwise interpreted as a generic transfer.
    tx.query(
        "CREATE VIEW telegram_transfer_routes AS
        SELECT b.transfer_id,b.user_id,b.session_id,b.account_id,b.dc_id,b.destination,
               b.destination_chat_id,b.drive_id,b.created_at,b.user_id AS service_owner_id,
               NULL::bigint AS managed_generation, true AS available
        FROM telegram_upload_bindings b
        UNION ALL
        SELECT b.transfer_id,b.user_id,b.session_id,b.telegram_account_id,b.dc_id,'direct_user',
               b.peer_id,b.drive_id,b.created_at,a.owner_user_id,b.generation,
               a.state='pairing' AND d.state='active' AND d.generation=b.generation
               AND p.state='paired' AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
               AND beneficiary.email_verified_at IS NOT NULL AND beneficiary.suspended_at IS NULL
               AND EXISTS(SELECT 1 FROM account_administrators adm WHERE adm.user_id=a.owner_user_id)
               AND s.kind='personal' AND NOT s.shared_enabled AND s.user_id=a.owner_user_id
               AND s.telegram_account_id=b.telegram_account_id AND s.state='authorized'
               AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
               AND s.dc_migration_required_at IS NULL AND s.verified_home_dc=b.dc_id
        FROM managed_telegram_uploads b
        JOIN managed_telegram_accounts a ON a.id=b.managed_account_id
        JOIN managed_telegram_drives d ON d.id=b.drive_id
        JOIN managed_telegram_pairings p ON p.id=d.pairing_id
        JOIN telegram_sessions s ON s.id=b.session_id
        JOIN users u ON u.id=a.owner_user_id
        JOIN users beneficiary ON beneficiary.id=b.user_id",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX managed_upload_session ON managed_telegram_uploads(session_id,transfer_id)")
        .statement()
        .await?;
    Ok(())
}

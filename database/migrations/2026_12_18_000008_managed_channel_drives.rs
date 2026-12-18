use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE managed_telegram_accounts
         ADD COLUMN allow_channel_drives BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE managed_telegram_drives
         DROP CONSTRAINT IF EXISTS managed_telegram_drives_state_check,
         DROP CONSTRAINT IF EXISTS managed_telegram_drives_pairing_id_key",
    )
    .statement()
    .await?;
    tx.query("DROP INDEX IF EXISTS managed_telegram_drives_live_peer_idx")
        .statement()
        .await?;
    tx.query("DROP INDEX IF EXISTS managed_quick_drive_active_user")
        .statement()
        .await?;

    tx.query(
        "ALTER TABLE managed_telegram_drives
         ADD COLUMN destination_kind TEXT NOT NULL DEFAULT 'direct_user',
         ADD COLUMN destination_chat_id BIGINT,
         ADD COLUMN effective_target_id BIGINT,
         ADD COLUMN destination_title TEXT,
         ADD COLUMN rights_verified_at TIMESTAMPTZ(6),
         ADD COLUMN permission_lost_at TIMESTAMPTZ(6),
         ADD COLUMN permission_loss_reason TEXT,
         ADD COLUMN recovery_requested_at TIMESTAMPTZ(6)",
    )
    .statement()
    .await?;
    tx.query("UPDATE managed_telegram_drives SET effective_target_id = peer_id WHERE effective_target_id IS NULL")
        .statement()
        .await?;
    tx.query("ALTER TABLE managed_telegram_drives ALTER COLUMN effective_target_id SET NOT NULL")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE managed_telegram_drives
         ADD CONSTRAINT managed_telegram_drives_state_check CHECK (state IN ('active','permission_lost','revoked')),
         ADD CONSTRAINT managed_telegram_drives_dest_kind_check CHECK (destination_kind IN ('direct_user','channel')),
         ADD CONSTRAINT managed_telegram_drives_dest_title_check CHECK (destination_title IS NULL OR char_length(destination_title) BETWEEN 1 AND 255),
         ADD CONSTRAINT managed_telegram_drives_loss_reason_check CHECK (permission_loss_reason IS NULL OR char_length(permission_loss_reason) BETWEEN 1 AND 64),
         ADD CONSTRAINT managed_telegram_drives_dest_consistency_check CHECK (
             (destination_kind = 'direct_user' AND destination_chat_id IS NULL AND effective_target_id = peer_id)
             OR (destination_kind = 'channel' AND destination_chat_id IS NOT NULL AND destination_chat_id <= -1000000000001 AND effective_target_id = destination_chat_id)
         ),
         ADD CONSTRAINT managed_telegram_drives_route_identity_key UNIQUE (id, user_id, managed_account_id, service_session_id, peer_id, destination_kind, effective_target_id)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX managed_quick_drive_pairing_unique ON managed_telegram_drives (pairing_id) WHERE destination_kind = 'direct_user'",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX managed_telegram_drives_live_peer_idx ON managed_telegram_drives (peer_id) WHERE destination_kind = 'direct_user' AND state = 'active'",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX managed_quick_drive_active_user ON managed_telegram_drives (user_id) WHERE destination_kind = 'direct_user' AND state = 'active'",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX managed_channel_drive_live_dest_idx ON managed_telegram_drives (managed_account_id, destination_chat_id) WHERE destination_kind = 'channel' AND state IN ('active','permission_lost')",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE managed_telegram_uploads
         ADD COLUMN destination_kind TEXT NOT NULL DEFAULT 'direct_user',
         ADD COLUMN destination_chat_id BIGINT,
         ADD COLUMN effective_target_id BIGINT",
    )
    .statement()
    .await?;
    tx.query("UPDATE managed_telegram_uploads SET effective_target_id = peer_id WHERE effective_target_id IS NULL")
        .statement()
        .await?;
    tx.query("ALTER TABLE managed_telegram_uploads ALTER COLUMN effective_target_id SET NOT NULL")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE managed_telegram_uploads
         ADD CONSTRAINT managed_telegram_uploads_dest_kind_check CHECK (destination_kind IN ('direct_user','channel')),
         ADD CONSTRAINT managed_telegram_uploads_dest_consistency_check CHECK (
             (destination_kind = 'direct_user' AND destination_chat_id IS NULL AND effective_target_id = peer_id)
             OR (destination_kind = 'channel' AND destination_chat_id IS NOT NULL AND destination_chat_id <= -1000000000001 AND effective_target_id = destination_chat_id)
         ),
         ADD CONSTRAINT managed_telegram_uploads_drive_dest_fk FOREIGN KEY (drive_id, user_id, managed_account_id, session_id, peer_id, destination_kind, effective_target_id)
         REFERENCES managed_telegram_drives(id, user_id, managed_account_id, service_session_id, peer_id, destination_kind, effective_target_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE managed_telegram_channel_challenges (
            id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            pairing_id BIGINT NOT NULL,
            managed_account_id BIGINT NOT NULL,
            service_session_id BIGINT NOT NULL,
            user_id BIGINT NOT NULL,
            peer_id BIGINT NOT NULL CHECK (peer_id > 0),
            label TEXT NOT NULL CHECK (char_length(label) BETWEEN 1 AND 120),
            code_digest TEXT NOT NULL CHECK (char_length(code_digest) = 64),
            state TEXT NOT NULL DEFAULT 'issued' CHECK (state IN ('issued','observed','confirmed','canceled','expired')),
            channel_chat_id BIGINT CHECK (channel_chat_id IS NULL OR channel_chat_id <= -1000000000001),
            channel_title TEXT CHECK (channel_title IS NULL OR char_length(channel_title) BETWEEN 1 AND 255),
            owner_verified BOOLEAN NOT NULL DEFAULT FALSE,
            service_rights_verified BOOLEAN NOT NULL DEFAULT FALSE,
            channel_private_verified BOOLEAN NOT NULL DEFAULT FALSE,
            expires_at TIMESTAMPTZ(6) NOT NULL,
            observed_at TIMESTAMPTZ(6),
            confirmed_at TIMESTAMPTZ(6),
            created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            updated_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            FOREIGN KEY (pairing_id, user_id, managed_account_id, service_session_id, peer_id)
                REFERENCES managed_telegram_pairings(id, user_id, managed_account_id, service_session_id, peer_id) ON DELETE CASCADE,
            CHECK (
                state NOT IN ('observed','confirmed')
                OR (channel_chat_id IS NOT NULL AND owner_verified AND service_rights_verified AND channel_private_verified)
            )
        )",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX managed_channel_challenges_live_user_idx ON managed_telegram_channel_challenges (user_id) WHERE state IN ('issued','observed')",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX managed_channel_challenges_expiry_idx ON managed_telegram_channel_challenges (expires_at, id) WHERE state IN ('issued','observed')",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX managed_channel_challenges_receiver_idx ON managed_telegram_channel_challenges (managed_account_id, expires_at) WHERE state = 'issued'",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE OR REPLACE VIEW telegram_transfer_routes AS
        SELECT b.transfer_id,b.user_id,b.session_id,b.account_id,b.dc_id,b.destination,
               b.destination_chat_id,b.drive_id,b.created_at,b.user_id AS service_owner_id,
               NULL::bigint AS managed_generation, true AS available
        FROM telegram_upload_bindings b
        UNION ALL
        SELECT b.transfer_id,b.user_id,b.session_id,b.telegram_account_id,b.dc_id,b.destination_kind,
               b.effective_target_id,b.drive_id,b.created_at,a.owner_user_id,b.generation,
               a.state='pairing' AND d.state='active'
               AND (d.generation=b.generation OR EXISTS(SELECT 1 FROM storage_objects o WHERE o.id=b.transfer_id AND o.user_id=b.user_id))
               AND (b.destination_kind='direct_user' OR (a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL))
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

    Ok(())
}

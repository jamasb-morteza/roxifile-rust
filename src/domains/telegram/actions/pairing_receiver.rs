use crate::domains::telegram::{
    actions::{
        managed_channels::{self, ChannelProof},
        pairings,
    },
    runtime::{AuthOutcome, Runtime},
    services::browser_auth,
};
use laravel::db;
use std::time::Duration;

pub async fn due_accounts() -> laravel::Result<Vec<i64>> {
    let rows = db::query!(
        "SELECT a.id FROM managed_telegram_accounts a
         WHERE a.state='pairing' AND (a.username_verified_at IS NULL
            OR a.username_verified_at < clock_timestamp()-interval '10 minutes'
            OR EXISTS (SELECT 1 FROM managed_telegram_pairings p WHERE p.managed_account_id=a.id
              AND p.state='issued' AND p.expires_at>clock_timestamp())
            OR (a.allow_channel_drives AND (
                EXISTS (SELECT 1 FROM managed_telegram_channel_challenges c WHERE c.managed_account_id=a.id
                  AND c.state='issued' AND c.expires_at>clock_timestamp())
                OR EXISTS (SELECT 1 FROM managed_telegram_drives d WHERE d.managed_account_id=a.id
                  AND d.destination_kind='channel' AND (
                    (d.state='permission_lost' AND d.recovery_requested_at IS NOT NULL)
                    OR (d.state='active' AND (d.rights_verified_at IS NULL OR d.rights_verified_at < clock_timestamp()-interval '15 minutes'))
                  ))
            )))
         ORDER BY a.id"
    )
    .select()
    .await?;
    rows.iter().map(|row| row.try_get("id")).collect()
}

pub async fn receive(id: i64) -> laravel::Result<()> {
    let Some(row) = db::query!(
        "SELECT a.session_id,a.owner_user_id,a.telegram_account_id,a.username,a.allow_channel_drives,
            EXISTS (SELECT 1 FROM managed_telegram_pairings p WHERE p.managed_account_id=a.id
              AND p.state='issued' AND p.expires_at>clock_timestamp()) AS pending
         FROM managed_telegram_accounts a
         JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id AND s.telegram_account_id=a.telegram_account_id
         JOIN account_administrators admin ON admin.user_id=a.owner_user_id
         JOIN users u ON u.id=admin.user_id
         WHERE a.id={id} AND a.state='pairing' AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
           AND s.kind='personal' AND s.state='authorized' AND NOT s.shared_enabled AND s.verified_home_dc IS NOT NULL
           AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL"
    ).select_one().await? else {return Ok(())};
    let owner: i64 = row.try_get("owner_user_id")?;
    let session: i64 = row.try_get("session_id")?;
    let account: i64 = row.try_get("telegram_account_id")?;
    let username: String = row.try_get("username")?;
    let (api_id, _, proxy, direct) = browser_auth::resolve_runtime_params(owner, session).await?;
    let mut runtime = Runtime::start(owner, session, api_id, proxy, direct).await?;
    let result = tokio::time::timeout(Duration::from_secs(50), async {
        if runtime.restore().await? != AuthOutcome::Authorized(account) {
            return Err(laravel::abort(409));
        }
        runtime.check_ownership().await?;
        let Some(current) = db::query!(
            "SELECT a.username, a.allow_channel_drives,
                EXISTS (SELECT 1 FROM managed_telegram_pairings p
                    WHERE p.managed_account_id=a.id AND p.state='issued' AND p.expires_at>clock_timestamp()) AS pending
             FROM managed_telegram_accounts a
             JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
                AND s.telegram_account_id=a.telegram_account_id
             JOIN account_administrators admin ON admin.user_id=a.owner_user_id
             JOIN users u ON u.id=admin.user_id
             WHERE a.id={id} AND a.session_id={session} AND a.owner_user_id={owner}
               AND a.telegram_account_id={account} AND a.state='pairing'
               AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
               AND s.kind='personal' AND s.state='authorized' AND NOT s.shared_enabled
               AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
               AND s.dc_migration_required_at IS NULL AND s.verified_home_dc IS NOT NULL"
        )
        .select_one()
        .await?
        else {
            return Ok(());
        };
        let current_username: String = current.try_get("username")?;
        let allow_channel_drives: bool = current.try_get("allow_channel_drives")?;
        let pending: bool = current.try_get("pending")?;
        if current_username != username {
            return Ok(());
        }
        let matches = runtime.matches_service_username(&current_username).await?;
        runtime.check_ownership().await?;
        let changed = db::query!(
            "UPDATE managed_telegram_accounts SET username_verified_at=CASE WHEN {matches} THEN clock_timestamp() ELSE NULL END
             WHERE id={id} AND owner_user_id={owner} AND state='pairing' AND username={username} AND telegram_account_id={account} AND session_id={session}"
        )
        .update()
        .await?;
        if changed != 1 || !matches {
            return Ok(());
        }
        if pending {
            for (peer, code) in runtime.recent_pairing_proofs().await? {
                runtime.check_ownership().await?;
                pairings::observe(session, account, peer, &code).await?;
            }
        }
        if allow_channel_drives {
            let channel_work = managed_channels::due_channel_checks(id).await?;
            if !channel_work.pending_challenge_peers.is_empty() {
                for (channel_chat_id, title, creator_peer_id, code) in runtime
                    .recent_channel_proofs(&channel_work.pending_challenge_peers)
                    .await?
                {
                    runtime.check_ownership().await?;
                    managed_channels::observe(
                        session,
                        account,
                        channel_chat_id,
                        &title,
                        creator_peer_id,
                        &code,
                        ChannelProof::complete(),
                    )
                    .await?;
                }
            }
            for check in channel_work.drive_checks {
                runtime.check_ownership().await?;
                match runtime
                    .verify_managed_channel_rights(check.channel_chat_id, check.beneficiary_peer_id)
                    .await?
                {
                    Ok(title) => {
                        if check.permission_lost {
                            managed_channels::record_rights_restored(
                                check.drive_id,
                                session,
                                &title,
                                ChannelProof::complete(),
                            )
                            .await?;
                        } else {
                            managed_channels::record_rights_verified(check.drive_id, session, &title).await?;
                        }
                    }
                    Err(reason) => {
                        if !check.permission_lost {
                            managed_channels::record_permission_loss(check.drive_id, session, reason).await?;
                        }
                    }
                }
            }
        }
        Ok(())
    })
    .await;
    let shutdown = runtime.shutdown().await;
    result.map_err(|_| laravel::abort(504))??;
    shutdown
}

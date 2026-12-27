use crate::domains::telegram::{
    actions::{
        managed_channels::{self, ChannelProof},
        managed_groups, managed_inbox, pairings,
    },
    dto::managed_groups::GroupProof,
    jobs::inbox as inbox_jobs,
    services::{
        session_broker::{self, Command},
        session_manager::{Route, SharedSession, Work},
    },
};
use laravel::db;
use std::collections::BTreeSet;
use std::time::Duration;

const MAX_DIFF_SLICES: usize = 5;

pub async fn due_accounts() -> laravel::Result<Vec<i64>> {
    let rows = db::query!(
        "SELECT a.id FROM managed_telegram_accounts a
         WHERE a.state='pairing' AND (a.username_verified_at IS NULL
            OR a.username_verified_at < clock_timestamp()-interval '10 minutes'
            OR EXISTS (SELECT 1 FROM managed_telegram_pairings p WHERE p.managed_account_id=a.id
              AND p.state='issued' AND p.expires_at>clock_timestamp())
            OR (a.allow_inbox AND EXISTS (SELECT 1 FROM managed_telegram_drives d WHERE d.managed_account_id=a.id
              AND d.state='active' AND d.inbox_enabled=TRUE))
            OR (a.allow_channel_drives AND (
                EXISTS (SELECT 1 FROM managed_telegram_channel_challenges c WHERE c.managed_account_id=a.id
                  AND c.state='issued' AND c.expires_at>clock_timestamp())
                OR EXISTS (SELECT 1 FROM managed_telegram_drives d WHERE d.managed_account_id=a.id
                  AND d.destination_kind='channel' AND (
                    (d.state='permission_lost' AND d.recovery_requested_at IS NOT NULL)
                    OR (d.state='active' AND (d.rights_verified_at IS NULL OR d.rights_verified_at < clock_timestamp()-interval '15 minutes'))
                  ))
            ))
            OR (a.allow_group_drives AND (
                EXISTS (SELECT 1 FROM managed_telegram_group_challenges c WHERE c.managed_account_id=a.id
                  AND c.state='issued' AND c.expires_at>clock_timestamp())
                OR EXISTS (SELECT 1 FROM managed_telegram_drives d WHERE d.managed_account_id=a.id
                  AND d.destination_kind='group' AND (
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
    receive_for_owner(id, None).await
}

pub(crate) async fn receive_for_owner(id: i64, expected_owner: Option<i64>) -> laravel::Result<()> {
    let Some(row) = db::query!(
        "SELECT a.session_id,a.owner_user_id,a.telegram_account_id,a.username,a.allow_channel_drives,a.allow_group_drives,a.allow_inbox,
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
    if expected_owner.is_some_and(|expected| expected != owner) {
        return Err(laravel::abort(404));
    }
    if session_broker::request::<()>(owner, Command::Inbox { account: id })
        .await?
        .is_some()
    {
        return Ok(());
    }
    let runtime =
        SharedSession::acquire(owner, session, Route::for_account(owner, session).await?, Work::Inbox).await?;
    let mut affected_drives = BTreeSet::<(i64, i64)>::new();
    let result = tokio::time::timeout(Duration::from_secs(50), async {
        if runtime.verified_account() != Some(account) {
            return Err(laravel::abort(409));
        }
        runtime.check_shared_ownership().await?;
        let Some(current) = db::query!(
            "SELECT a.username, a.allow_channel_drives, a.allow_group_drives, a.allow_inbox,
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
        let allow_group_drives: bool = current.try_get("allow_group_drives")?;
        let allow_inbox: bool = current.try_get("allow_inbox")?;
        let pending: bool = current.try_get("pending")?;
        if current_username != username {
            return Ok(());
        }
        let matches = runtime.matches_service_username(&current_username).await?;
        runtime.check_shared_ownership().await?;
        let changed = db::query!(
            "UPDATE managed_telegram_accounts SET username_verified_at=CASE WHEN {matches} THEN clock_timestamp() ELSE NULL END
             WHERE id={id} AND owner_user_id={owner} AND state='pairing' AND username={username} AND telegram_account_id={account} AND session_id={session}"
        )
        .update()
        .await?;
        if changed != 1 || !matches {
            return Ok(());
        }

        let channel_work = if allow_channel_drives {
            Some(managed_channels::due_channel_checks(id).await?)
        } else {
            None
        };
        let group_work = if allow_group_drives {
            Some(managed_groups::due_group_checks(id).await?)
        } else {
            None
        };
        let pending_channel_peers: &[i64] = channel_work
            .as_ref()
            .map_or(&[], |work| work.pending_challenge_peers.as_slice());
        let pending_group_peers: &[i64] = group_work
            .as_ref()
            .map_or(&[], |work| work.pending_challenge_peers.as_slice());

        let mut cursor = managed_inbox::load_cursor(id).await?;
        let mut need_fallback_proof_scan = false;

        match cursor {
            None => {
                let initial = runtime.fetch_update_state().await?;
                runtime.check_shared_ownership().await?;
                let _ = managed_inbox::persist_cursor_and_receipts(id, session, Some(initial), &[]).await?;
                cursor = Some(initial);
                need_fallback_proof_scan = true;
            }
            Some(cur) if cur.resync_required => {
                let reanchored = runtime.fetch_update_state().await?;
                runtime.check_shared_ownership().await?;
                let _ = managed_inbox::persist_cursor_and_receipts(id, session, Some(reanchored), &[]).await?;
                cursor = Some(reanchored);
                need_fallback_proof_scan = true;
            }
            Some(_) => {}
        }

        if let Some(mut active_cursor) = cursor && !need_fallback_proof_scan {
            for _ in 0..MAX_DIFF_SLICES {
                runtime.check_shared_ownership().await?;
                let batch = runtime.fetch_update_difference(active_cursor).await?;
                if batch.too_long {
                    let reanchored = runtime.fetch_update_state().await?;
                    runtime.check_shared_ownership().await?;
                    let _ = managed_inbox::persist_cursor_and_receipts(id, session, Some(reanchored), &[]).await?;
                    need_fallback_proof_scan = true;
                    break;
                }
                if pending {
                    for (peer, code) in batch.pairing_proofs {
                        runtime.check_shared_ownership().await?;
                        pairings::observe(session, account, peer, &code).await?;
                    }
                }
                if allow_channel_drives && !pending_channel_peers.is_empty() {
                    for (channel_chat_id, code) in batch.channel_proof_candidates {
                        for &peer_id in pending_channel_peers {
                            runtime.check_shared_ownership().await?;
                            if let Ok(title) = runtime.verify_managed_channel_rights(channel_chat_id, peer_id).await? {
                                managed_channels::observe(
                                    session,
                                    account,
                                    channel_chat_id,
                                    &title,
                                    peer_id,
                                    &code,
                                    ChannelProof::complete(),
                                )
                                .await?;
                                break;
                            }
                        }
                    }
                }
                if allow_group_drives && !pending_group_peers.is_empty() {
                    for (group_chat_id, sender_user_id, code) in batch.group_proof_candidates {
                        if pending_group_peers.contains(&sender_user_id) {
                            runtime.check_shared_ownership().await?;
                            if let Ok(title) = runtime.verify_managed_group_rights(group_chat_id, sender_user_id).await? {
                                managed_groups::observe(
                                    session,
                                    account,
                                    group_chat_id,
                                    &title,
                                    sender_user_id,
                                    &code,
                                    GroupProof::complete(),
                                )
                                .await?;
                            }
                        }
                    }
                }
                runtime.check_shared_ownership().await?;
                let persisted = managed_inbox::persist_cursor_and_receipts(
                    id,
                    session,
                    Some(batch.cursor),
                    if allow_inbox { &batch.inbox_messages } else { &[] },
                )
                .await?;
                affected_drives.extend(persisted.affected_drives);
                active_cursor = batch.cursor;
                if !batch.has_more {
                    break;
                }
            }
        }

        if need_fallback_proof_scan {
            if pending {
                for (peer, code) in runtime.recent_pairing_proofs().await? {
                    runtime.check_shared_ownership().await?;
                    pairings::observe(session, account, peer, &code).await?;
                }
            }
            if allow_channel_drives && !pending_channel_peers.is_empty() {
                for (channel_chat_id, title, creator_peer_id, code) in runtime
                    .recent_channel_proofs(pending_channel_peers)
                    .await?
                {
                    runtime.check_shared_ownership().await?;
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
            if allow_group_drives && !pending_group_peers.is_empty() {
                for (group_chat_id, title, creator_peer_id, code) in
                    runtime.recent_group_proofs(pending_group_peers).await?
                {
                    runtime.check_shared_ownership().await?;
                    managed_groups::observe(
                        session,
                        account,
                        group_chat_id,
                        &title,
                        creator_peer_id,
                        &code,
                        GroupProof::complete(),
                    )
                    .await?;
                }
            }
        }

        if allow_inbox {
            for channel in managed_inbox::due_inbox_channel_drives(id).await? {
                runtime.check_shared_ownership().await?;
                let msgs = runtime
                    .scan_channel_inbox_messages(channel.channel_chat_id, channel.cursor_message_id)
                    .await?;
                if !msgs.is_empty() {
                    let persisted = managed_inbox::persist_cursor_and_receipts(id, session, None, &msgs).await?;
                    affected_drives.extend(persisted.affected_drives);
                }
            }
        }

        if let Some(channel_work) = channel_work {
            for check in channel_work.drive_checks {
                runtime.check_shared_ownership().await?;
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
        if let Some(group_work) = group_work {
            for check in group_work.drive_checks {
                runtime.check_shared_ownership().await?;
                match runtime
                    .verify_managed_group_rights(check.group_chat_id, check.beneficiary_peer_id)
                    .await?
                {
                    Ok(title) => {
                        if check.permission_lost {
                            managed_groups::record_rights_restored(
                                check.drive_id,
                                session,
                                &title,
                                GroupProof::complete(),
                            )
                            .await?;
                        } else {
                            managed_groups::record_rights_verified(check.drive_id, session, &title).await?;
                        }
                    }
                    Err(reason) => {
                        if !check.permission_lost {
                            managed_groups::record_permission_loss(check.drive_id, session, reason).await?;
                        }
                    }
                }
            }
        }
        Ok(())
    })
    .await;
    let shutdown = runtime.release().await;
    result.map_err(|_| laravel::abort(504))??;
    shutdown?;

    for (drive_id, generation) in affected_drives {
        inbox_jobs::dispatch_drive_drain(drive_id, generation).await?;
    }
    Ok(())
}

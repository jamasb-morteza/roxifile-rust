use super::super::dto::trust::{
    AccountDataExport, AccountSecurityOverview, ActiveShareSummary, ExportDirectory, ExportFile, ExportPlaylist,
    ExportProfile, ExportSummary, ExportWorkspace, ProtectionDeviceSummary, SecurityAuditItem, TrustedRecipientSummary,
};
use crate::config::SpoolStorage;
use crate::models::User;
use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::validation::ValidRequest;

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteAccount {
    #[validate(required, current_password)]
    password: Password,
    #[validate(required, max_length(16))]
    confirmation: String,
}

async fn deletion_blockers_for_owner(owner: i64) -> laravel::Result<Vec<String>> {
    let mut blockers = Vec::new();
    let is_last_admin = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM account_administrators WHERE user_id = {owner}
         ) AND (SELECT count(*)::bigint FROM account_administrators) = 1"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if is_last_admin {
        blockers.push(
            "You are the last administrator; assign another administrator before deleting this account.".to_owned(),
        );
    }

    let has_other_managed_drives = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM managed_telegram_drives d
            WHERE d.user_id <> {owner}
              AND (
                  d.managed_account_id IN (
                      SELECT id FROM managed_telegram_accounts WHERE owner_user_id = {owner}
                  )
                  OR d.service_session_id IN (
                      SELECT id FROM telegram_sessions WHERE user_id = {owner}
                  )
              )
         ) OR EXISTS (
            SELECT 1 FROM managed_telegram_uploads mu
            JOIN managed_telegram_drives d ON d.id = mu.drive_id
            WHERE d.user_id = {owner} AND mu.user_id <> {owner}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if has_other_managed_drives {
        blockers.push("Active managed Telegram drives for other users depend on this account.".to_owned());
    }

    let has_active_transfers = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM upload_transfers
            WHERE user_id = {owner}
              AND lease_owner IS NOT NULL
              AND lease_expires_at > clock_timestamp()
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if has_active_transfers {
        blockers.push("Finish or cancel active transfers before deleting your account.".to_owned());
    }

    Ok(blockers)
}

async fn load_active_shares(owner: i64, limit: i64) -> laravel::Result<Vec<ActiveShareSummary>> {
    let rows = db::query!(
        "SELECT id, target_kind, target_id, audience, allow_download, download_count, max_downloads,
                floor(extract(epoch FROM expires_at))::bigint AS expires_at_unix,
                floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM sharing_links
         WHERE owner_id = {owner} AND revoked_at IS NULL
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ActiveShareSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                target_kind: row.try_get("target_kind")?,
                target_id: row.try_get::<i64>("target_id")?.to_string(),
                audience: row.try_get("audience")?,
                allow_download: row.try_get("allow_download")?,
                download_count: row.try_get("download_count")?,
                max_downloads: row.try_get("max_downloads")?,
                expires_at_unix: row.try_get::<Option<i64>>("expires_at_unix")?.map(|ts| ts.to_string()),
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect()
}

async fn load_trusted_recipients(owner: i64, limit: i64) -> laravel::Result<Vec<TrustedRecipientSummary>> {
    let rows = db::query!(
        "SELECT id, recipient_user_id, recipient_device_id, verified_fingerprint, label,
                floor(extract(epoch FROM trusted_at))::bigint AS trusted_at_unix
         FROM protection_trusted_recipients
         WHERE user_id = {owner} AND revoked_at IS NULL
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(TrustedRecipientSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                recipient_user_id: row.try_get::<i64>("recipient_user_id")?.to_string(),
                recipient_device_id: row.try_get::<i64>("recipient_device_id")?.to_string(),
                verified_fingerprint: row.try_get("verified_fingerprint")?,
                label: row.try_get("label")?,
                trusted_at_unix: row.try_get::<i64>("trusted_at_unix")?.to_string(),
            })
        })
        .collect()
}

async fn load_protection_devices(owner: i64, limit: i64) -> laravel::Result<Vec<ProtectionDeviceSummary>> {
    let rows = db::query!(
        "SELECT id, name, fingerprint, algorithm, status,
                floor(extract(epoch FROM verified_at))::bigint AS verified_at_unix,
                floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM protection_devices
         WHERE user_id = {owner} AND revoked_at IS NULL
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ProtectionDeviceSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                fingerprint: row.try_get("fingerprint")?,
                algorithm: row.try_get("algorithm")?,
                status: row.try_get("status")?,
                verified_at_unix: row.try_get::<Option<i64>>("verified_at_unix")?.map(|ts| ts.to_string()),
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect()
}

async fn load_audit_events(owner: i64, limit: i64) -> laravel::Result<Vec<SecurityAuditItem>> {
    let rows = db::query!(
        "SELECT id, actor_user_id, event_type, summary,
                floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM account_security_audit_logs
         WHERE target_user_id = {owner} OR actor_user_id = {owner}
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            let actor_id: Option<i64> = row.try_get("actor_user_id")?;
            Ok(SecurityAuditItem {
                id: row.try_get::<i64>("id")?.to_string(),
                event_type: row.try_get("event_type")?,
                summary: row.try_get("summary")?,
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
                actor_is_self: actor_id == Some(owner),
            })
        })
        .collect()
}

pub(crate) async fn security_overview(
    actor: &User,
    current_session_id: &str,
) -> laravel::Result<AccountSecurityOverview> {
    let owner = i64::try_from(actor.id)?;
    let details = super::account::get_account_details(super::super::dto::account::GetAccountDetailsDto {
        actor,
        current_session_id: current_session_id.to_string(),
    })
    .await?;
    let active_shares = load_active_shares(owner, 50).await?;
    let trusted_recipients = load_trusted_recipients(owner, 50).await?;
    let protection_devices = load_protection_devices(owner, 50).await?;
    let audit_events = load_audit_events(owner, 40).await?;
    let deletion_blockers = deletion_blockers_for_owner(owner).await?;

    Ok(AccountSecurityOverview {
        session_inventory_supported: details.session_inventory_supported,
        sessions: details.sessions,
        telegram_connections: details.telegram_connections,
        active_shares,
        trusted_recipients,
        protection_devices,
        audit_events,
        deletion_blockers,
    })
}

pub(crate) async fn export_account_data(actor: &User) -> laravel::Result<AccountDataExport> {
    let owner = i64::try_from(actor.id)?;
    let exported_at_unix = laravel::now().timestamp().as_second().to_string();

    let dir_rows = db::query!(
        "SELECT id, name, parent_id, (deleted_at IS NOT NULL) AS trashed,
                floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM directories
         WHERE user_id = {owner}
         ORDER BY id ASC
         LIMIT 5000"
    )
    .select()
    .await?;
    let directories = dir_rows
        .into_iter()
        .map(|row| {
            Ok::<_, laravel::Error>(ExportDirectory {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                parent_id: row.try_get::<Option<i64>>("parent_id")?.map(|id| id.to_string()),
                trashed: row.try_get("trashed")?,
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let file_rows = db::query!(
        "SELECT f.id, f.name, o.original_name, f.directory_id, o.size_bytes,
                encode(o.sha256, 'hex') AS sha256_hex, o.mime_type,
                CASE WHEN sb.transfer_id IS NOT NULL THEN 's3' ELSE 'telegram' END AS provider,
                (t.protected_header IS NOT NULL OR t.protected_metadata IS NOT NULL) AS protected,
                f.favorite, (f.deleted_at IS NOT NULL) AS trashed,
                floor(extract(epoch FROM f.created_at))::bigint AS created_at_unix
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         LEFT JOIN s3_upload_bindings sb ON sb.transfer_id = t.id AND sb.user_id = t.user_id
         WHERE f.user_id = {owner}
         ORDER BY f.id ASC
         LIMIT 10000"
    )
    .select()
    .await?;
    let files = file_rows
        .into_iter()
        .map(|row| {
            Ok::<_, laravel::Error>(ExportFile {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                original_name: row.try_get("original_name")?,
                directory_id: row.try_get::<Option<i64>>("directory_id")?.map(|id| id.to_string()),
                size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
                sha256_hex: row.try_get("sha256_hex")?,
                mime_type: row.try_get("mime_type")?,
                provider: row.try_get("provider")?,
                protected: row.try_get("protected")?,
                favorite: row.try_get("favorite")?,
                trashed: row.try_get("trashed")?,
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let playlist_rows = db::query!(
        "SELECT id, name, visibility, floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM media_playlists
         WHERE owner_id = {owner}
         ORDER BY id ASC
         LIMIT 1000"
    )
    .select()
    .await?;
    let playlists = playlist_rows
        .into_iter()
        .map(|row| {
            Ok::<_, laravel::Error>(ExportPlaylist {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                visibility: row.try_get("visibility")?,
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let workspace_rows = db::query!(
        "SELECT w.id, w.name,
                CASE WHEN w.owner_id = {owner} THEN 'owner' ELSE COALESCE(m.role, 'member') END AS role,
                floor(extract(epoch FROM w.created_at))::bigint AS created_at_unix
         FROM sharing_workspaces w
         LEFT JOIN sharing_workspace_members m ON m.workspace_id = w.id AND m.user_id = {owner}
         WHERE w.owner_id = {owner} OR m.user_id = {owner}
         ORDER BY w.id ASC
         LIMIT 500"
    )
    .select()
    .await?;
    let workspaces = workspace_rows
        .into_iter()
        .map(|row| {
            Ok::<_, laravel::Error>(ExportWorkspace {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                role: row.try_get("role")?,
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let share_links = load_active_shares(owner, 500).await?;
    let telegram_connections = super::account::list_connections_for_user(actor).await?;
    let s3_connections = crate::domains::storage::actions::s3::list_s3_for_owner(owner).await?;
    let protection_devices = load_protection_devices(owner, 200).await?;
    let trusted_recipients = load_trusted_recipients(owner, 200).await?;
    let recent_security_events = load_audit_events(owner, 100).await?;
    let billing = Some(super::billing::billing_export_summary(owner).await?);
    let curator_row =
        db::query!("SELECT handle, verification_status FROM media_curator_profiles WHERE user_id = {owner}")
            .select_one()
            .await?;
    let (curator_handle, curator_verification_status) = match curator_row {
        Some(r) => (
            Some(r.try_get::<String>("handle")?),
            Some(r.try_get::<String>("verification_status")?),
        ),
        None => (None, None),
    };
    let creator_offers_count =
        db::query!("SELECT count(*)::bigint FROM sharing_creator_offers WHERE owner_id = {owner}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let creator_purchases_count =
        db::query!("SELECT count(*)::bigint FROM sharing_creator_purchases WHERE buyer_user_id = {owner}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let curator_supports_sent_count =
        db::query!("SELECT count(*)::bigint FROM media_curator_supports WHERE supporter_user_id = {owner}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let creator_monetization = Some(super::super::dto::trust::CreatorMonetizationExportSummary {
        curator_handle,
        curator_verification_status,
        creator_offers_count,
        creator_purchases_count,
        curator_supports_sent_count,
    });

    let protected_files = files.iter().filter(|f| f.protected).count();
    let summary = ExportSummary {
        directories: directories.len(),
        files: files.len(),
        protected_files,
        playlists: playlists.len(),
        share_links: share_links.len(),
        workspaces: workspaces.len(),
        telegram_connections: telegram_connections.len(),
        s3_connections: s3_connections.len(),
        protection_devices: protection_devices.len(),
        trusted_recipients: trusted_recipients.len(),
        security_events: recent_security_events.len(),
    };

    let profile_created_at = actor.created_at.as_second().to_string();

    super::administrators::record_audit_event(
        Some(owner),
        Some(owner),
        "account_data_exported",
        "Account data export generated.",
        serde_json::json!({}),
    )
    .await?;

    Ok(AccountDataExport {
        format: "roxifile-account-export-v1".to_owned(),
        exported_at_unix,
        profile: ExportProfile {
            id: actor.id.to_string(),
            name: actor.name.clone(),
            email: actor.email.clone(),
            verified: actor.email_verified_at.is_some(),
            created_at_unix: profile_created_at,
        },
        summary,
        directories,
        files,
        playlists,
        share_links,
        workspaces,
        telegram_connections,
        s3_connections,
        protection_devices,
        trusted_recipients,
        recent_security_events,
        billing,
        creator_monetization,
    })
}

pub(crate) async fn hard_delete_account(
    auth: Auth<User>,
    form: ValidRequest<DeleteAccount>,
    spool_cfg: &SpoolStorage,
) -> laravel::Result<()> {
    let actor = form
        .request()
        .user::<User>()
        .await?
        .ok_or_else(|| laravel::abort_with(401, "Unauthenticated."))?;
    if !auth.user().await?.is_some_and(|u| u.id == actor.id) {
        return Err(laravel::abort_with(403, "Authenticated actor mismatch."));
    }
    if form.confirmation.trim() != "DELETE" {
        return Err(laravel::abort_with(
            422,
            "Type DELETE to confirm permanent account deletion.",
        ));
    }

    let owner = i64::try_from(actor.id)?;
    let spool_keys = db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id = {owner} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Account not found."))?;

        let blockers = deletion_blockers_for_owner(owner).await?;
        if let Some(first) = blockers.into_iter().next() {
            return Err(laravel::abort_with(409, first));
        }

        let spool_keys = db::query!(
            "SELECT spool_key::text AS key
             FROM upload_transfers
             WHERE user_id = {owner} AND spool_key IS NOT NULL"
        )
        .select()
        .await?
        .into_iter()
        .filter_map(|row| row.try_get::<Option<String>>("key").ok().flatten())
        .collect::<Vec<_>>();

        // Delete in topological order to satisfy all ON DELETE RESTRICT foreign keys.
        db::query!("DELETE FROM sessions WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!(
            "DELETE FROM managed_telegram_uploads
             WHERE user_id = {owner}
                OR drive_id IN (SELECT id FROM managed_telegram_drives WHERE user_id = {owner})
                OR managed_account_id IN (SELECT id FROM managed_telegram_accounts WHERE owner_user_id = {owner})"
        )
        .delete()
        .await?;
        db::query!(
            "DELETE FROM managed_telegram_inbox_receipts
             WHERE user_id = {owner}
                OR drive_id IN (SELECT id FROM managed_telegram_drives WHERE user_id = {owner})"
        )
        .delete()
        .await?;
        db::query!(
            "DELETE FROM managed_telegram_group_grants
             WHERE grantee_user_id = {owner}
                OR drive_id IN (SELECT id FROM managed_telegram_drives WHERE user_id = {owner})"
        )
        .delete()
        .await?;
        db::query!("DELETE FROM managed_telegram_drives WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM managed_telegram_pairings WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM managed_telegram_accounts WHERE owner_user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM storage_audit_incidents WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM storage_audit_runs WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM media_playback_sync_state WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM sharing_creator_purchases WHERE buyer_user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM sharing_creator_offers WHERE owner_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM media_curator_supports WHERE supporter_user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM media_curator_profiles WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM media_track_showcase_reactions WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM media_track_comments WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM media_track_dossiers WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM ai_mcp_access_audit_logs WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM voluntary_file_contributions WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM music_taste_pseudonymous_signals WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM consent_records WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM api_personal_tokens WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM billing_ai_credit_ledger WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM billing_entitlement_addons WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM billing_checkout_orders WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM billing_subscriptions WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM files WHERE user_id = {owner}").delete().await?;
        db::query!("DELETE FROM file_versions WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM download_cache WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM storage_object_deletion_requests WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM source_repairs WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM storage_objects WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM telegram_upload_bindings WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!(
            "DELETE FROM upload_transfer_parts
             WHERE transfer_id IN (SELECT id FROM upload_transfers WHERE user_id = {owner})"
        )
        .delete()
        .await?;
        db::query!(
            "DELETE FROM upload_source_part_digests
             WHERE transfer_id IN (SELECT id FROM upload_transfers WHERE user_id = {owner})"
        )
        .delete()
        .await?;
        db::query!(
            "DELETE FROM upload_provider_generations
             WHERE transfer_id IN (SELECT id FROM upload_transfers WHERE user_id = {owner})"
        )
        .delete()
        .await?;
        db::query!("DELETE FROM upload_transfers WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("UPDATE directories SET parent_id = NULL WHERE user_id = {owner}")
            .update()
            .await?;
        db::query!("DELETE FROM directories WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM telegram_session_recovery_receipts WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM telegram_session_proxy_fallbacks WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM telegram_sessions WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM telegram_proxies WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM saved_file_searches WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM catalog_copy_receipts WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM storage_cutover_receipts WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!("DELETE FROM storage_quota_limits WHERE user_id = {owner}")
            .delete()
            .await?;
        db::query!(
            "DELETE FROM account_security_audit_logs WHERE actor_user_id = {owner} AND target_user_id = {owner}"
        )
        .delete()
        .await?;
        db::query!(
            "INSERT INTO account_security_audit_logs (actor_user_id, target_user_id, event_type, summary, metadata)
             VALUES (NULL, NULL, 'account_hard_deleted', 'Account permanently deleted by owner.', '{{}}'::jsonb)"
        )
        .insert()
        .await?;
        db::query!("DELETE FROM users WHERE id = {owner}").delete().await?;

        Ok::<_, laravel::Error>(spool_keys)
    })
    .await?;

    if !spool_keys.is_empty()
        && let Ok(spool) = spool_cfg.open()
    {
        spool.remove_deleted_account_spools(&spool_keys).await;
    }

    let _ = auth.logout().await;
    Ok(())
}

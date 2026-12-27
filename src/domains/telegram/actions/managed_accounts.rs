use crate::domains::telegram::dto::managed_accounts::ManagedPolicy;
use crate::{domains::identity, models::User};
use laravel::db;
use serde::Serialize;

#[derive(Serialize)]
pub struct ManagedTelegramAccount {
    pub id: String,
    pub session_id: String,
    pub owner_user_id: String,
    pub telegram_account_id: String,
    pub state: String,
    pub label: String,
    pub username: String,
    pub username_verified: bool,
    pub quota_mib: i64,
    pub max_file_mib: i64,
    pub max_users: i64,
    pub allow_channel_drives: bool,
    pub allow_group_drives: bool,
    pub allow_inbox: bool,
    pub healthy: bool,
}

fn map(row: &db::Row) -> laravel::Result<ManagedTelegramAccount> {
    Ok(ManagedTelegramAccount {
        id: row.try_get::<i64>("id")?.to_string(),
        session_id: row.try_get::<i64>("session_id")?.to_string(),
        owner_user_id: row.try_get::<i64>("owner_user_id")?.to_string(),
        telegram_account_id: row.try_get::<i64>("telegram_account_id")?.to_string(),
        state: row.try_get("state")?,
        label: row.try_get("label")?,
        username: row.try_get("username")?,
        username_verified: row.try_get("username_verified")?,
        quota_mib: row.try_get("quota_mib")?,
        max_file_mib: row.try_get("max_file_mib")?,
        max_users: row.try_get("max_users")?,
        allow_channel_drives: row.try_get("allow_channel_drives")?,
        allow_group_drives: row.try_get("allow_group_drives")?,
        allow_inbox: row.try_get("allow_inbox")?,
        healthy: row.try_get("healthy")?,
    })
}

pub async fn list(actor: &User) -> laravel::Result<Vec<ManagedTelegramAccount>> {
    let owner = crate::domains::telegram::actions::connections::require_verified_owner(actor).await?;
    if !identity::is_administrator(actor).await? {
        return Err(laravel::abort_with(403, "Administrator access required."));
    }
    let rows = db::query!(
        "SELECT m.id, m.session_id, m.owner_user_id, m.telegram_account_id, m.state,
                m.label, m.username, m.quota_mib, m.max_file_mib, m.max_users, m.allow_channel_drives, m.allow_group_drives, m.allow_inbox,
                COALESCE(m.username_verified_at > clock_timestamp() - interval '15 minutes', FALSE) AS username_verified,
                COALESCE(s.state='authorized' AND s.invalid_session_at IS NULL
                 AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
                 AND s.verified_home_dc IS NOT NULL AND s.shared_enabled=FALSE
                 AND s.kind='personal' AND s.telegram_account_id=m.telegram_account_id, FALSE) AS healthy
         FROM managed_telegram_accounts m
         JOIN telegram_sessions s ON s.id=m.session_id AND s.user_id=m.owner_user_id
         WHERE m.owner_user_id={owner} ORDER BY m.id"
    )
    .select()
    .await?;
    rows.iter().map(map).collect()
}

pub async fn register(actor: &User, session_id: i64) -> laravel::Result<ManagedTelegramAccount> {
    let owner = crate::domains::telegram::actions::connections::require_verified_owner(actor).await?;
    if !identity::is_administrator(actor).await? {
        return Err(laravel::abort_with(403, "Administrator access required."));
    }
    let row = db::transaction(async |_| {
        // Take a fresh statement snapshot after any concurrent invite, binding or grant commits.
        db::query!("SELECT id FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE")
            .select_one().await?.ok_or_else(|| laravel::abort_with(409, "Session is ineligible or registration conflicts."))?;
      let row = db::query!(
        "INSERT INTO managed_telegram_accounts (session_id, owner_user_id, telegram_account_id)
         SELECT s.id, s.user_id, s.telegram_account_id
         FROM telegram_sessions s
         WHERE s.id={session_id} AND s.user_id={owner} AND s.kind='personal' AND s.state='authorized'
           AND s.shared_enabled=FALSE AND s.telegram_account_id IS NOT NULL
           AND s.encrypted_snapshot IS NOT NULL AND s.verified_home_dc IS NOT NULL
           AND s.owner_token IS NULL AND s.invalid_session_at IS NULL
           AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM telegram_connection_invites i WHERE i.session_id=s.id
               AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at>clock_timestamp())
           AND NOT EXISTS (SELECT 1 FROM telegram_connection_grants g WHERE g.session_id=s.id AND g.revoked_at IS NULL)
           AND NOT EXISTS (SELECT 1 FROM app_telegram_messaging_settings ms WHERE ms.admin_telegram_session_id=s.id)
           AND NOT EXISTS (SELECT 1 FROM telegram_upload_bindings b WHERE b.session_id=s.id)
           AND EXISTS (SELECT 1 FROM account_administrators a JOIN users u ON u.id=a.user_id
                       WHERE a.user_id=s.user_id AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL)
         ON CONFLICT (session_id) DO UPDATE SET updated_at=managed_telegram_accounts.updated_at
           WHERE managed_telegram_accounts.owner_user_id=EXCLUDED.owner_user_id
             AND managed_telegram_accounts.telegram_account_id=EXCLUDED.telegram_account_id
         RETURNING id, session_id, owner_user_id, telegram_account_id, state,
                  label, username, quota_mib, max_file_mib, max_users, allow_channel_drives, allow_group_drives, allow_inbox,
                  COALESCE((SELECT s.state='authorized' AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
                    AND s.dc_migration_required_at IS NULL AND s.verified_home_dc IS NOT NULL AND NOT s.shared_enabled
                    AND s.kind='personal' AND s.telegram_account_id=managed_telegram_accounts.telegram_account_id
                   FROM telegram_sessions s WHERE s.id=managed_telegram_accounts.session_id), FALSE) AS healthy,
                  COALESCE(username_verified_at > clock_timestamp()-interval '15 minutes',FALSE) AS username_verified"
      )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(409, "Session is ineligible or registration conflicts."))?;
    Ok(row)
    }).await?;
    map(&row)
}

pub async fn update(actor: &User, managed_id: i64, policy: ManagedPolicy) -> laravel::Result<ManagedTelegramAccount> {
    let ManagedPolicy {
        label,
        username,
        quota_mib,
        max_file_mib,
        max_users,
        state,
        allow_channel_drives,
        allow_group_drives,
        allow_inbox,
    } = policy;
    let state = state.as_str();
    let label = label.trim();
    let username = username.trim().trim_start_matches('@');
    let owner = crate::domains::telegram::actions::connections::require_verified_owner(actor).await?;
    if !identity::is_administrator(actor).await? {
        return Err(laravel::abort_with(403, "Administrator access required."));
    }
    if label.is_empty()
        || label.chars().count() > 120
        || username.len() > 64
        || !(1..=1_048_576).contains(&quota_mib)
        || !(1..=quota_mib).contains(&max_file_mib)
        || !(1..=100_000).contains(&max_users)
        || !matches!(state, "paused" | "pairing")
        || (state == "pairing" && username.is_empty())
        || (!username.is_empty()
            && (username.len() < 5
                || !username
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                || !username.as_bytes()[0].is_ascii_alphabetic()))
    {
        return Err(laravel::abort_with(422, "Invalid managed Telegram account policy."));
    }
    db::transaction(async |_| {
        let previous = db::query!("SELECT username FROM managed_telegram_accounts
            WHERE id={managed_id} AND owner_user_id={owner} FOR UPDATE")
            .scalar::<String>().await?.ok_or_else(|| laravel::abort(409))?;
        let row = db::query!(
        "UPDATE managed_telegram_accounts m
         SET label={label},
             username_verified_at=CASE WHEN m.username IS DISTINCT FROM {username} OR {state}='paused'
                                       THEN NULL ELSE m.username_verified_at END,
             username={username}, quota_mib={quota_mib},
             max_file_mib={max_file_mib}, max_users={max_users}, state={state},
             allow_channel_drives=COALESCE({allow_channel_drives}, m.allow_channel_drives),
             allow_group_drives=COALESCE({allow_group_drives}, m.allow_group_drives),
             allow_inbox=COALESCE({allow_inbox}, m.allow_inbox),
             updated_at=clock_timestamp()
         FROM telegram_sessions s
         WHERE m.id={managed_id} AND m.owner_user_id={owner}
           AND s.id=m.session_id AND s.user_id=m.owner_user_id
           AND ({state}='paused' OR (s.kind='personal' AND s.state='authorized' AND s.shared_enabled=FALSE
           AND NOT EXISTS (SELECT 1 FROM telegram_connection_invites i WHERE i.session_id=s.id
               AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at>clock_timestamp())
           AND NOT EXISTS (SELECT 1 FROM telegram_connection_grants g WHERE g.session_id=s.id AND g.revoked_at IS NULL)
           AND NOT EXISTS (SELECT 1 FROM app_telegram_messaging_settings ms WHERE ms.admin_telegram_session_id=s.id)
           AND NOT EXISTS (SELECT 1 FROM telegram_upload_bindings b WHERE b.session_id=s.id)
           AND s.telegram_account_id=m.telegram_account_id AND s.encrypted_snapshot IS NOT NULL
           AND s.verified_home_dc IS NOT NULL AND s.owner_token IS NULL
           AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
           AND s.dc_migration_required_at IS NULL))
           AND EXISTS (SELECT 1 FROM account_administrators a JOIN users u ON u.id=a.user_id
                       WHERE a.user_id=m.owner_user_id AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL)
         RETURNING m.id, m.session_id, m.owner_user_id, m.telegram_account_id, m.state,
                   m.label, m.username, m.quota_mib, m.max_file_mib, m.max_users, m.allow_channel_drives, m.allow_group_drives, m.allow_inbox,
                   COALESCE(m.username_verified_at > clock_timestamp() - interval '15 minutes', FALSE) AS username_verified,
                   COALESCE(s.state='authorized' AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
                    AND s.dc_migration_required_at IS NULL AND s.verified_home_dc IS NOT NULL AND NOT s.shared_enabled
                    AND s.kind='personal' AND s.telegram_account_id=m.telegram_account_id, FALSE) AS healthy"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(409, "Managed account is unavailable or its session is unhealthy."))?;
        if state == "paused" || previous != username {
            db::query!("UPDATE managed_telegram_pairings SET state='canceled',updated_at=clock_timestamp()
                WHERE managed_account_id={managed_id} AND state IN ('issued','observed')")
                .update().await?;
        }
        if state == "paused" || allow_channel_drives == Some(false) {
            db::query!(
                "UPDATE managed_telegram_channel_challenges SET state='canceled',updated_at=clock_timestamp()
                 WHERE managed_account_id={managed_id} AND state IN ('issued','observed')"
            )
            .update()
            .await?;
        }
        if state == "paused" || allow_group_drives == Some(false) {
            db::query!(
                "UPDATE managed_telegram_group_challenges SET state='canceled',updated_at=clock_timestamp()
                 WHERE managed_account_id={managed_id} AND state IN ('issued','observed')"
            )
            .update()
            .await?;
        }
        map(&row)
    }).await
}

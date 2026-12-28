use laravel::{crypt, db};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionKind {
    Personal,
    Bot,
}

impl ConnectionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Bot => "bot",
        }
    }
    fn parse(value: &str) -> Result<Self, SessionError> {
        match value {
            "personal" => Ok(Self::Personal),
            "bot" => Ok(Self::Bot),
            _ => Err(SessionError::Corrupt),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Pending,
    Authorized,
    Invalidated,
}

impl SessionState {
    fn parse(value: &str) -> Result<Self, SessionError> {
        match value {
            "pending" => Ok(Self::Pending),
            "authorized" => Ok(Self::Authorized),
            "invalidated" => Ok(Self::Invalidated),
            _ => Err(SessionError::Corrupt),
        }
    }
}

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("Telegram session unavailable")]
    Unavailable,
    #[error("Telegram session checkpoint invalid")]
    Corrupt,
    #[error("Telegram session checkpoint too large")]
    Capacity,
    #[error("Telegram account identity or connection type does not match")]
    Identity,
    #[error("Telegram account identity mismatch (expected {expected_id}, got {actual_id})")]
    IdentityMismatch {
        expected_id: i64,
        actual_id: i64,
        actual_name: Option<String>,
        actual_username: Option<String>,
    },
    #[error("Telegram account is already linked to another active connection")]
    AccountAlreadyLinked,
    #[error("Telegram account {account_id} is already linked")]
    AccountAlreadyLinkedTo {
        account_id: i64,
        actual_name: Option<String>,
        actual_username: Option<String>,
        own_connection: Option<(i64, String)>,
    },
    #[error("Telegram operation could not be completed")]
    Remote,
    #[error("Telegram DC migration requires operator review")]
    DcMigration,
    #[error("Telegram SOCKS5 route failed before request dispatch")]
    ProxyBeforeDispatch,
    #[error("Telegram reconnect budget exhausted; yield the runtime before retrying")]
    ReconnectBudget,
    #[error("Telegram session must be stopped before ownership can be released")]
    Shutdown,
}

/// Diagnostic only. Staleness never grants a replacement sender ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipHealth {
    Unowned,
    Healthy,
    Stale,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: i64,
    pub user_id: i64,
    pub kind: ConnectionKind,
    pub state: SessionState,
    pub account_id: Option<i64>,
    pub owned: bool,
    pub authentication_required: bool,
    pub invalid_session: bool,
    pub dc_migration_required: bool,
    pub migration_target_dc: Option<i32>,
    pub ownership_health: OwnershipHealth,
    pub fence: i64,
}

pub struct SessionLease {
    id: i64,
    user_id: i64,
    token: String,
    fence: i64,
    kind: ConnectionKind,
    state: SessionState,
    account_id: Option<i64>,
}

impl std::fmt::Debug for SessionLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionLease")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("token", &"[REDACTED]")
            .field("fence", &self.fence)
            .field("kind", &self.kind)
            .field("state", &self.state)
            .field("account_id", &self.account_id)
            .finish()
    }
}

impl SessionLease {
    pub fn id(&self) -> i64 {
        self.id
    }
    pub fn user_id(&self) -> i64 {
        self.user_id
    }
    pub fn kind(&self) -> ConnectionKind {
        self.kind
    }
    pub fn state(&self) -> SessionState {
        self.state
    }
    pub fn account_id(&self) -> Option<i64> {
        self.account_id
    }
}

/// A narrow admission policy for experimental protected staging; full vault
/// lifecycle and encrypted catalog modes belong to Phase 14.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectedUploadMode {
    Contents,
    ContentsAndMetadata,
}

impl ProtectedUploadMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contents => "contents",
            Self::ContentsAndMetadata => "contents_and_metadata",
        }
    }
}

pub async fn create_protected(user_id: i64, mode: ProtectedUploadMode) -> laravel::Result<i64> {
    let mode = mode.as_str();
    let row=db::query!("INSERT INTO telegram_sessions (user_id,kind,protected_upload_mode) VALUES ({user_id},'personal',{mode}) RETURNING id")
        .insert_returning().await?.ok_or(SessionError::Corrupt)?;
    row.try_get("id")
}

pub async fn create(user_id: i64, kind: ConnectionKind) -> laravel::Result<i64> {
    let kind = kind.as_str();
    let row = db::query!("INSERT INTO telegram_sessions (user_id,kind) VALUES ({user_id},{kind}) RETURNING id")
        .insert_returning()
        .await?
        .ok_or(SessionError::Corrupt)?;
    row.try_get("id")
}

pub async fn info(user_id: i64, id: i64) -> laravel::Result<SessionInfo> {
    let row=db::query!("SELECT kind,state,telegram_account_id,owner_token IS NOT NULL AS owned,authentication_required_at IS NOT NULL AS authentication_required,invalid_session_at IS NOT NULL AS invalid_session,dc_migration_required_at IS NOT NULL AS dc_migration_required,migration_target_dc,fence,CASE WHEN owner_token IS NULL THEN 'unowned' WHEN last_heartbeat_at IS NULL THEN 'unknown' WHEN last_heartbeat_at<=clock_timestamp()-interval '90 seconds' THEN 'stale' ELSE 'healthy' END AS ownership_health FROM telegram_sessions WHERE id={id} AND user_id={user_id}").select_one().await?.ok_or(SessionError::Unavailable)?;
    let state = SessionState::parse(&row.try_get::<String>("state")?)?;
    Ok(SessionInfo {
        id,
        user_id,
        kind: ConnectionKind::parse(&row.try_get::<String>("kind")?)?,
        state,
        account_id: row.try_get("telegram_account_id")?,
        owned: row.try_get("owned")?,
        authentication_required: row.try_get("authentication_required")?,
        invalid_session: row.try_get("invalid_session")?,
        dc_migration_required: row.try_get("dc_migration_required")?,
        migration_target_dc: row.try_get("migration_target_dc")?,
        fence: row.try_get("fence")?,
        ownership_health: match row.try_get::<String>("ownership_health")?.as_str() {
            "unowned" => OwnershipHealth::Unowned,
            "healthy" => OwnershipHealth::Healthy,
            "stale" => OwnershipHealth::Stale,
            "unknown" => OwnershipHealth::Unknown,
            _ => return Err(SessionError::Corrupt.into()),
        },
    })
}

/// No expiry-based takeover: a disconnected database does not prove that the MTProto sender stopped.
pub async fn acquire(user_id: i64, id: i64) -> laravel::Result<SessionLease> {
    acquire_inner(user_id, id, None).await
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn acquire_guarded(
    user_id: i64,
    id: i64,
    guard: &crate::domains::transfers::durable::spool::SessionProcessGuard,
) -> laravel::Result<SessionLease> {
    acquire_inner(user_id, id, Some(guard.identity.as_str())).await
}

async fn acquire_inner(user_id: i64, id: i64, guard_identity: Option<&str>) -> laravel::Result<SessionLease> {
    let row=db::query!("UPDATE telegram_sessions SET route_mode='idle',active_proxy_ids=NULL,owner_token=gen_random_uuid(),owner_guard_identity={guard_identity},fence=fence+1,acquired_at=clock_timestamp(),last_heartbeat_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id={id} AND user_id={user_id} AND state IN ('pending','authorized') AND invalid_session_at IS NULL AND owner_token IS NULL RETURNING owner_token::text AS token,fence,kind,state,telegram_account_id").update_returning().await?.ok_or(SessionError::Unavailable)?;
    Ok(SessionLease {
        id,
        user_id,
        token: row.try_get("token")?,
        fence: row.try_get("fence")?,
        kind: ConnectionKind::parse(&row.try_get::<String>("kind")?)?,
        state: SessionState::parse(&row.try_get::<String>("state")?)?,
        account_id: row.try_get("telegram_account_id")?,
    })
}

/// Local operator recovery. A heartbeat is evidence of suspicion only.
/// Require the original kernel lock, exact persisted identity and observed fence.
#[cfg(feature = "grammers-client")]
pub async fn recover_stale_local(
    spool: &crate::domains::transfers::durable::spool::Spool,
    user: i64,
    id: i64,
    expected_fence: i64,
) -> laravel::Result<()> {
    if user <= 0 || id <= 0 || expected_fence <= 0 {
        return Err(SessionError::Unavailable.into());
    }
    // A configured but wrong root/limits fails here; an uninitialized spool
    // budget is permitted for a session created before the first transfer.
    spool.retirement_root_matches().await?;
    let guard = spool.lock_session(user, id, false)?;
    let identity = guard.identity.as_str();
    db::transaction(async |_| {
        let row = db::query!(
            "UPDATE telegram_sessions SET state=CASE WHEN invalid_session_at IS NOT NULL THEN 'invalidated' ELSE state END,encrypted_snapshot=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE encrypted_snapshot END,verified_home_dc=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE verified_home_dc END,route_mode=NULL,active_proxy_ids=NULL,owner_token=NULL,owner_guard_identity=NULL,
            acquired_at=NULL,last_heartbeat_at=NULL,fence=fence+1,updated_at=clock_timestamp()
            WHERE id={id} AND user_id={user} AND fence={expected_fence}
            AND owner_token IS NOT NULL AND owner_guard_identity={identity}
            AND last_heartbeat_at<=clock_timestamp()-interval '90 seconds'
            AND state IN ('pending','authorized') RETURNING fence"
        )
        .update_returning()
        .await?
        .ok_or(SessionError::Unavailable)?;
        let new_fence: i64 = row.try_get("fence")?;
        db::query!(
            "INSERT INTO telegram_session_recovery_receipts(session_id,user_id,old_fence,new_fence)
            VALUES({id},{user},{expected_fence},{new_fence})"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await
}

/// A heartbeat is renewable only by the still-current, non-stale owner.
/// A stale reservation cannot be silently revived or stolen.
pub async fn heartbeat(lease: &SessionLease) -> laravel::Result<()> {
    heartbeat_with_routes(lease, None, &[]).await
}

pub(crate) async fn heartbeat_with_routes(
    lease: &SessionLease,
    mode: Option<&str>,
    proxy_ids: &[i64],
) -> laravel::Result<()> {
    let ids = proxy_ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let (id, user, fence, token) = (lease.id, lease.user_id, lease.fence, lease.token.as_str());
    check(
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp(),
            route_mode={mode},active_proxy_ids=string_to_array({ids}, ',')::bigint[]
        WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}
        AND last_heartbeat_at>clock_timestamp()-interval '90 seconds'
        AND state IN ('pending','authorized')"
        )
        .update()
        .await?,
    )
}

#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
pub(crate) async fn check_current(lease: &SessionLease) -> laravel::Result<Option<super::rpc::DcMigrationRequired>> {
    let (id, user, fence, token) = (lease.id, lease.user_id, lease.fence, lease.token.as_str());
    let row = db::query!(
        "SELECT invalid_session_at IS NOT NULL AS invalid,
            COALESCE(fence={fence} AND owner_token::text={token}
                AND last_heartbeat_at>clock_timestamp()-interval '90 seconds'
                AND state IN ('pending','authorized'),FALSE) AS current_owner,
            dc_migration_required_at IS NOT NULL AS migrating, migration_target_dc
         FROM telegram_sessions WHERE id={id} AND user_id={user}"
    )
    .select_one()
    .await?
    .ok_or(SessionError::Unavailable)?;
    if row.try_get::<bool>("invalid")? {
        return Err(super::rpc::InvalidSession.into());
    }
    if !row.try_get::<bool>("current_owner")? {
        return Err(SessionError::Unavailable.into());
    }
    if row.try_get::<bool>("migrating")? {
        return Ok(Some(super::rpc::DcMigrationRequired {
            target: row.try_get("migration_target_dc")?,
        }));
    }
    Ok(None)
}

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    version: u8,
    session_id: i64,
    user_id: i64,
    payload: T,
}

const MAX_CIPHERTEXT: usize = 8 * 1024 * 1024;

#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
fn encrypted_snapshot<T: Serialize>(lease: &SessionLease, payload: T) -> laravel::Result<String> {
    let (id, user) = (lease.id, lease.user_id);
    let encrypted = crypt::encrypt(Envelope {
        version: 1,
        session_id: id,
        user_id: user,
        payload,
    })
    .map_err(|_| SessionError::Corrupt)?;
    if encrypted.len() > MAX_CIPHERTEXT {
        return Err(SessionError::Capacity.into());
    }
    Ok(encrypted)
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn save_login_dc<T: Serialize>(
    lease: &SessionLease,
    payload: T,
    home_dc: i32,
    resume_redirect: bool,
) -> laravel::Result<bool> {
    if lease.state != SessionState::Pending || !(1..=5).contains(&home_dc) {
        return Err(SessionError::Unavailable.into());
    }
    let (id, user, fence, token) = (lease.id, lease.user_id, lease.fence, lease.token.as_str());
    let encrypted = encrypted_snapshot(lease, payload)?;
    // A lease acquired before authorization can outlive the pending state. Recheck it
    // in the same write that checkpoints the route and consumes an explicit retry.
    let changed = db::query!(
        "UPDATE telegram_sessions SET encrypted_snapshot={encrypted}, updated_at=clock_timestamp(),
            dc_migration_required_at=NULL, migration_target_dc=NULL
         WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}
           AND last_heartbeat_at>clock_timestamp()-interval '90 seconds'
           AND state='pending' AND verified_home_dc IS NULL AND invalid_session_at IS NULL
           AND ((NOT {resume_redirect} AND dc_migration_required_at IS NULL)
             OR ({resume_redirect} AND kind='personal' AND telegram_account_id IS NOT NULL
                 AND encrypted_snapshot IS NOT NULL AND dc_migration_required_at IS NOT NULL
                 AND migration_target_dc={home_dc} AND authentication_required_at IS NULL
                 AND (flood_until IS NULL OR flood_until<=clock_timestamp())))"
    )
    .update()
    .await?;
    Ok(changed == 1)
}

#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
pub(crate) async fn save<T: Serialize>(lease: &SessionLease, payload: T) -> laravel::Result<()> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let encrypted = encrypted_snapshot(lease, payload)?;
    let changed=db::query!("UPDATE telegram_sessions SET encrypted_snapshot={encrypted},updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token} AND last_heartbeat_at>clock_timestamp()-interval '90 seconds' AND state IN ('pending','authorized') AND invalid_session_at IS NULL").update().await?;
    check(changed)
}

#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
pub(crate) async fn load<T: serde::de::DeserializeOwned>(lease: &SessionLease) -> laravel::Result<Option<T>> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let row=db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token} AND last_heartbeat_at>clock_timestamp()-interval '90 seconds' AND state IN ('pending','authorized') AND invalid_session_at IS NULL").select_one().await?.ok_or(SessionError::Unavailable)?;
    let Some(encrypted) = row.try_get::<Option<String>>("encrypted_snapshot")? else {
        return Ok(None);
    };
    if encrypted.len() > MAX_CIPHERTEXT {
        return Err(SessionError::Capacity.into());
    }
    let value: Envelope<T> = crypt::decrypt(&encrypted).map_err(|_| SessionError::Corrupt)?;
    if value.version != 1 || value.session_id != id || value.user_id != user {
        return Err(SessionError::Corrupt.into());
    }
    Ok(Some(value.payload))
}

#[cfg(any(test, feature = "grammers-client"))]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct VerifiedAccountProfile<'a> {
    pub display_name: Option<&'a str>,
    pub username: Option<&'a str>,
    pub phone: Option<&'a str>,
}

#[cfg(test)]
pub(crate) async fn authorize(
    lease: &SessionLease,
    account_id: i64,
    is_bot: bool,
    home_dc: i32,
) -> laravel::Result<()> {
    authorize_verified(lease, account_id, is_bot, home_dc, None, None).await
}

#[cfg(test)]
pub(crate) async fn authorize_verified(
    lease: &SessionLease,
    account_id: i64,
    is_bot: bool,
    home_dc: i32,
    phone: Option<&str>,
    replacing: Option<i64>,
) -> laravel::Result<()> {
    let profile = VerifiedAccountProfile {
        phone,
        ..VerifiedAccountProfile::default()
    };
    authorize_verified_with_profile(lease, account_id, is_bot, home_dc, profile, replacing).await
}

#[cfg(any(test, feature = "grammers-client"))]
pub(crate) async fn authorize_verified_with_profile(
    lease: &SessionLease,
    account_id: i64,
    is_bot: bool,
    home_dc: i32,
    profile: VerifiedAccountProfile<'_>,
    replacing: Option<i64>,
) -> laravel::Result<()> {
    let display_name = super::events::sanitize_display_name(profile.display_name);
    let username = super::events::sanitize_username(profile.username);
    if account_id <= 0 || !(1..=5).contains(&home_dc) || is_bot != (lease.kind == ConnectionKind::Bot) {
        return Err(SessionError::Identity.into());
    }
    match replacing {
        Some(previous) => {
            if is_bot || lease.state != SessionState::Pending || lease.account_id != Some(previous) {
                return Err(SessionError::Identity.into());
            }
        }
        None => {
            if let Some(expected_id) = lease.account_id
                && expected_id != account_id
            {
                return Err(SessionError::IdentityMismatch {
                    expected_id,
                    actual_id: account_id,
                    actual_name: display_name,
                    actual_username: username,
                }
                .into());
            }
        }
    }
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let tag = profile
        .phone
        .filter(|v| !is_bot && !v.is_empty())
        .map(super::account_login::phone_tag)
        .transpose()?;
    let masked_phone = profile
        .phone
        .filter(|v| !is_bot && !v.is_empty())
        .and_then(super::events::mask_phone);
    let expected = lease.account_id;
    db::transaction(async |_| {
        if let Some(previous) = replacing {
            super::account_login::require_replaceable(user, id, previous).await?;
        }
        let own_conflict = db::query!(
            "SELECT id, label FROM telegram_sessions
             WHERE telegram_account_id={account_id} AND state='authorized' AND user_id={user} AND id<>{id}
             ORDER BY id ASC LIMIT 1"
        )
        .select_one()
        .await?;
        if let Some(row) = own_conflict {
            let other_id: i64 = row.try_get("id")?;
            let other_label: String = row.try_get("label")?;
            return Err(SessionError::AccountAlreadyLinkedTo {
                account_id,
                actual_name: display_name,
                actual_username: username,
                own_connection: Some((other_id, other_label)),
            }
            .into());
        }
        let changed = match db::query!(
            "UPDATE telegram_sessions SET state='authorized', authentication_required_at=NULL,
                telegram_account_id={account_id}, verified_phone_tag={tag}, verified_home_dc={home_dc},
                account_display_name=COALESCE({display_name}, account_display_name),
                account_username=COALESCE({username}, account_username),
                masked_phone=CASE WHEN {is_bot} THEN NULL ELSE COALESCE({masked_phone}, masked_phone) END,
                first_connected_at=COALESCE(first_connected_at, clock_timestamp()),
                last_authorized_at=clock_timestamp(),
                disconnected_at=NULL, disconnect_reason_code=NULL, disconnect_reason_detail=NULL,
                updated_at=clock_timestamp()
             WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}
               AND last_heartbeat_at>clock_timestamp()-interval '90 seconds'
               AND state IN ('pending','authorized') AND invalid_session_at IS NULL
               AND encrypted_snapshot IS NOT NULL AND telegram_account_id IS NOT DISTINCT FROM {expected}
               AND dc_migration_required_at IS NULL AND (verified_home_dc IS NULL OR verified_home_dc={home_dc})"
        )
        .update()
        .await
        {
            Ok(changed) => changed,
            Err(err)
                if err
                    .to_string()
                    .contains("telegram_sessions_user_authorized_account_idx")
                    || err.to_string().contains("telegram_sessions_authorized_account_idx") =>
            {
                return Err(SessionError::AccountAlreadyLinkedTo {
                    account_id,
                    actual_name: display_name,
                    actual_username: username,
                    own_connection: None,
                }
                .into());
            }
            Err(err) => return Err(err),
        };
        check(changed)?;
        if replacing.is_some() && expected != Some(account_id) {
            crate::domains::identity::record_audit_event(
                Some(user),
                Some(user),
                "telegram_connection_account_changed",
                "Changed Telegram account on an empty connection",
                serde_json::json!({ "session_id": id }),
            )
            .await?;
        }
        Ok(())
    })
    .await
}

/// Reconnect verification is not interactive authentication. Never clear a
/// provider restriction recorded while the replacement handshake was in flight.
#[cfg(all(test, feature = "grammers-client"))]
pub(crate) async fn confirm_reconnect(
    lease: &SessionLease,
    account_id: i64,
    is_bot: bool,
    home_dc: i32,
) -> laravel::Result<()> {
    confirm_reconnect_with_profile(lease, account_id, is_bot, home_dc, VerifiedAccountProfile::default()).await
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn confirm_reconnect_with_profile(
    lease: &SessionLease,
    account_id: i64,
    is_bot: bool,
    home_dc: i32,
    profile: VerifiedAccountProfile<'_>,
) -> laravel::Result<()> {
    if account_id <= 0
        || !(1..=5).contains(&home_dc)
        || is_bot != (lease.kind == ConnectionKind::Bot)
        || lease.account_id != Some(account_id)
    {
        return Err(SessionError::Identity.into());
    }
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let display_name = super::events::sanitize_display_name(profile.display_name);
    let username = super::events::sanitize_username(profile.username);
    let masked_phone = profile
        .phone
        .filter(|v| !is_bot && !v.is_empty())
        .and_then(super::events::mask_phone);
    // Row-level predicate is authoritative even if a restriction is committed
    // after the preceding readiness read. Never clear restrictions on reconnect.
    let changed = db::query!(
        "UPDATE telegram_sessions
         SET account_display_name=COALESCE({display_name}, account_display_name),
             account_username=COALESCE({username}, account_username),
             masked_phone=CASE WHEN {is_bot} THEN masked_phone ELSE COALESCE({masked_phone}, masked_phone) END,
             updated_at=clock_timestamp()
        WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}
        AND last_heartbeat_at>clock_timestamp()-interval '90 seconds'
        AND state='authorized' AND encrypted_snapshot IS NOT NULL
        AND telegram_account_id={account_id} AND verified_home_dc={home_dc}
        AND authentication_required_at IS NULL AND invalid_session_at IS NULL
        AND dc_migration_required_at IS NULL
        AND (flood_until IS NULL OR flood_until<=clock_timestamp())"
    )
    .update()
    .await?;
    check(changed)
}

/// Discard an unverified or rejected pending login checkpoint while preserving
/// any bound `telegram_account_id` identity guard for reconnection.
#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
pub(crate) async fn clear_pending_snapshot(lease: &SessionLease) -> laravel::Result<()> {
    if lease.state != SessionState::Pending {
        return Err(SessionError::Unavailable.into());
    }
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let changed = db::query!(
        "UPDATE telegram_sessions
         SET encrypted_snapshot=NULL,
             verified_home_dc=NULL,
             dc_migration_required_at=NULL,
             migration_target_dc=NULL,
             updated_at=clock_timestamp()
         WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}
           AND last_heartbeat_at>clock_timestamp()-interval '90 seconds'
           AND state='pending' AND invalid_session_at IS NULL"
    )
    .update()
    .await?;
    check(changed)
}

/// Internal callers must prove sender shutdown before releasing ownership.
/// Never expose this as an ordinary HTTP endpoint.
pub async fn release(lease: &SessionLease) -> laravel::Result<()> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let changed=db::query!("UPDATE telegram_sessions SET state=CASE WHEN invalid_session_at IS NOT NULL THEN 'invalidated' ELSE state END,encrypted_snapshot=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE encrypted_snapshot END,verified_home_dc=CASE WHEN invalid_session_at IS NOT NULL THEN NULL ELSE verified_home_dc END,route_mode=NULL,active_proxy_ids=NULL,owner_token=NULL,owner_guard_identity=NULL,acquired_at=NULL,last_heartbeat_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}").update().await?;
    check(changed)
}

/// After verified shutdown/logout, make the stored authorization unusable.
pub async fn invalidate(lease: &SessionLease) -> laravel::Result<()> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let changed=db::query!("UPDATE telegram_sessions SET state='invalidated',verified_home_dc=NULL,encrypted_snapshot=NULL,route_mode=NULL,active_proxy_ids=NULL,owner_token=NULL,owner_guard_identity=NULL,acquired_at=NULL,last_heartbeat_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}").update().await?;
    check(changed)
}

fn check(changed: u64) -> laravel::Result<()> {
    if changed != 1 {
        return Err(SessionError::Unavailable.into());
    }
    Ok(())
}

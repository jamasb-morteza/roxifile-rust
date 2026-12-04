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
    #[error("Telegram operation could not be completed")]
    Remote,
    #[error("Telegram session must be stopped before ownership can be released")]
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: i64,
    pub user_id: i64,
    pub kind: ConnectionKind,
    pub state: SessionState,
    pub account_id: Option<i64>,
    pub owned: bool,
}

pub struct SessionLease {
    id: i64,
    user_id: i64,
    token: String,
    fence: i64,
    kind: ConnectionKind,
    account_id: Option<i64>,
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
    pub fn account_id(&self) -> Option<i64> {
        self.account_id
    }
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
    let row=db::query!("SELECT kind,state,telegram_account_id,owner_token IS NOT NULL AS owned FROM telegram_sessions WHERE id={id} AND user_id={user_id}").select_one().await?.ok_or(SessionError::Unavailable)?;
    let state = match row.try_get::<String>("state")?.as_str() {
        "pending" => SessionState::Pending,
        "authorized" => SessionState::Authorized,
        "invalidated" => SessionState::Invalidated,
        _ => return Err(SessionError::Corrupt.into()),
    };
    Ok(SessionInfo {
        id,
        user_id,
        kind: ConnectionKind::parse(&row.try_get::<String>("kind")?)?,
        state,
        account_id: row.try_get("telegram_account_id")?,
        owned: row.try_get("owned")?,
    })
}

/// No expiry-based takeover: a disconnected database does not prove that the MTProto sender stopped.
pub async fn acquire(user_id: i64, id: i64) -> laravel::Result<SessionLease> {
    let row=db::query!("UPDATE telegram_sessions SET owner_token=gen_random_uuid(),fence=fence+1,acquired_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id={id} AND user_id={user_id} AND state IN ('pending','authorized') AND owner_token IS NULL RETURNING owner_token::text AS token,fence,kind,telegram_account_id").update_returning().await?.ok_or(SessionError::Unavailable)?;
    Ok(SessionLease {
        id,
        user_id,
        token: row.try_get("token")?,
        fence: row.try_get("fence")?,
        kind: ConnectionKind::parse(&row.try_get::<String>("kind")?)?,
        account_id: row.try_get("telegram_account_id")?,
    })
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
pub(crate) async fn save<T: Serialize>(lease: &SessionLease, payload: T) -> laravel::Result<()> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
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
    let changed=db::query!("UPDATE telegram_sessions SET encrypted_snapshot={encrypted},updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token} AND state IN ('pending','authorized')").update().await?;
    check(changed)
}

#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
pub(crate) async fn load<T: serde::de::DeserializeOwned>(lease: &SessionLease) -> laravel::Result<Option<T>> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let row=db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token} AND state IN ('pending','authorized')").select_one().await?.ok_or(SessionError::Unavailable)?;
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

#[cfg_attr(not(feature = "grammers-client"), allow(dead_code))]
pub(crate) async fn authorize(
    lease: &SessionLease,
    account_id: i64,
    is_bot: bool,
    home_dc: i32,
) -> laravel::Result<()> {
    if account_id <= 0
        || !(1..=5).contains(&home_dc)
        || is_bot != (lease.kind == ConnectionKind::Bot)
        || lease.account_id.is_some_and(|id| id != account_id)
    {
        return Err(SessionError::Identity.into());
    }
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let changed=db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account_id},verified_home_dc={home_dc},updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token} AND state IN ('pending','authorized') AND encrypted_snapshot IS NOT NULL AND (telegram_account_id IS NULL OR telegram_account_id={account_id})").update().await?;
    check(changed)
}

/// Internal callers must prove sender shutdown before releasing ownership.
/// Never expose this as an ordinary HTTP endpoint.
pub async fn release(lease: &SessionLease) -> laravel::Result<()> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let changed=db::query!("UPDATE telegram_sessions SET owner_token=NULL,acquired_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}").update().await?;
    check(changed)
}

/// After verified shutdown/logout, make the stored authorization unusable.
pub async fn invalidate(lease: &SessionLease) -> laravel::Result<()> {
    let id = lease.id;
    let user = lease.user_id;
    let fence = lease.fence;
    let token = lease.token.as_str();
    let changed=db::query!("UPDATE telegram_sessions SET state='invalidated',verified_home_dc=NULL,encrypted_snapshot=NULL,owner_token=NULL,acquired_at=NULL,fence=fence+1,updated_at=clock_timestamp() WHERE id={id} AND user_id={user} AND fence={fence} AND owner_token::text={token}").update().await?;
    check(changed)
}

fn check(changed: u64) -> laravel::Result<()> {
    if changed != 1 {
        return Err(SessionError::Unavailable.into());
    }
    Ok(())
}

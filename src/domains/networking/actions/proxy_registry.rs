//! Owner-scoped operator registry. No plaintext credentials in query results or logs.
use super::proxy::ProxyRoute;
use crate::domains::telegram::registry::SessionError;
use laravel::{crypt, db};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Envelope {
    owner: i64,
    id: i64,
    revision: i64,
    route: String,
}

pub struct RouteSnapshot {
    pub id: i64,
    pub user: i64,
    pub revision: i64,
    pub route: ProxyRoute,
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 64
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' ' | '\u{200c}'))
}

fn encode(user: i64, id: i64, revision: i64, route: &ProxyRoute) -> laravel::Result<String> {
    crypt::encrypt(Envelope {
        owner: user,
        id,
        revision,
        route: route.as_str().to_owned(),
    })
    .map_err(|_| SessionError::Corrupt.into())
}

pub async fn create(user: i64, name: &str, route: &ProxyRoute) -> laravel::Result<i64> {
    if !valid_name(name) {
        return Err(SessionError::Unavailable.into());
    }
    db::transaction(async |_| {
        let id = db::query!(
            "INSERT INTO telegram_proxies(user_id,name,encrypted_route) VALUES({user},{name},'') RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or(SessionError::Unavailable)?
        .try_get::<i64>("id")?;
        let encrypted = encode(user, id, 1, route)?;
        db::query!("UPDATE telegram_proxies SET encrypted_route={encrypted} WHERE id={id} AND user_id={user}")
            .update()
            .await?;
        Ok(id)
    })
    .await
}

pub async fn update(user: i64, id: i64, name: &str, route: &ProxyRoute) -> laravel::Result<()> {
    if !valid_name(name) {
        return Err(SessionError::Unavailable.into());
    }
    db::transaction(async |_|{
        let revision=db::query!("SELECT revision FROM telegram_proxies WHERE id={id} AND user_id={user} FOR UPDATE").scalar::<i64>().await?.ok_or(SessionError::Unavailable)?.checked_add(1).ok_or(SessionError::Capacity)?;
        let encrypted=encode(user,id,revision,route)?;
        db::query!("UPDATE telegram_proxies SET name={name},encrypted_route={encrypted},revision={revision},next_probe_at=clock_timestamp(),probe_token=NULL WHERE id={id} AND user_id={user}").update().await?;
        Ok(())
    }).await
}

pub async fn configure(user: i64, id: i64, enabled: bool, scheduled: bool) -> laravel::Result<()> {
    if db::query!("UPDATE telegram_proxies SET enabled={enabled},scheduled={scheduled},next_probe_at=clock_timestamp(),probe_token=NULL WHERE id={id} AND user_id={user}").update().await?!=1{
        return Err(SessionError::Unavailable.into());
    }
    Ok(())
}

pub async fn delete(user: i64, id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::query!("SELECT singleton FROM telegram_proxy_probe_admission WHERE singleton FOR UPDATE")
            .scalar::<bool>()
            .await?
            .ok_or(SessionError::Unavailable)?;
        if db::query!(
            "DELETE FROM telegram_proxies p WHERE id={id} AND user_id={user}
            AND NOT EXISTS(SELECT 1 FROM telegram_sessions s WHERE s.proxy_id=p.id)
            AND NOT EXISTS(SELECT 1 FROM telegram_session_proxy_fallbacks f WHERE f.proxy_id=p.id AND f.user_id=p.user_id)
            AND NOT EXISTS(SELECT 1 FROM telegram_proxy_probe_runs r WHERE r.proxy_id=p.id AND r.state='running')"
        )
        .delete()
        .await?
            != 1
        {
            return Err(SessionError::Unavailable.into());
        }
        Ok(())
    })
    .await
}

pub(super) async fn route_any_state(user: i64, id: i64) -> laravel::Result<RouteSnapshot> {
    let row = db::query!("SELECT revision,encrypted_route FROM telegram_proxies WHERE id={id} AND user_id={user}")
        .select_one()
        .await?
        .ok_or(SessionError::Unavailable)?;
    decode_row(user, id, row.try_get("revision")?, row.try_get("encrypted_route")?)
}

pub const DEFAULT_PROXY_ATTEMPTS: u8 = 3;

pub async fn assign(user: i64, session: i64, proxy: Option<i64>) -> laravel::Result<()> {
    assign_many(user, session, proxy.as_slice(), DEFAULT_PROXY_ATTEMPTS).await
}

pub async fn assign_many(user: i64, session: i64, proxies: &[i64], failure_limit: u8) -> laravel::Result<()> {
    if proxies.len() > 10
        || !(1..=10).contains(&failure_limit)
        || proxies
            .iter()
            .enumerate()
            .any(|(index, id)| *id <= 0 || proxies[..index].contains(id))
    {
        return Err(laravel::abort_with(422, "Invalid Telegram proxy selection."));
    }
    db::transaction(async |_| {
        db::query!("SELECT id FROM telegram_sessions WHERE id={session} AND user_id={user} AND state<>'invalidated' FOR UPDATE")
            .scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;

        // Take locks in a stable order, independent of each user's preferred priority.
        let ids = serde_json::to_string(proxies)?;
        let profiles = db::query!(
            "SELECT enabled FROM telegram_proxies WHERE user_id={user}
             AND id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({ids} AS jsonb)))
             ORDER BY id FOR SHARE"
        ).select().await?;
        if profiles.len() != proxies.len() {
            return Err(laravel::abort(404));
        }
        for profile in profiles {
            if !profile.try_get::<bool>("enabled")? {
                return Err(laravel::abort_with(409, "A selected proxy is unavailable or the Telegram connection changed."));
            }
        }
        let primary = proxies.first().copied();
        let failure_limit = i16::from(failure_limit);
        db::query!("UPDATE telegram_sessions SET proxy_id={primary},proxy_failure_limit={failure_limit},updated_at=clock_timestamp()
            WHERE id={session} AND user_id={user}").update().await?;
        db::query!("DELETE FROM telegram_session_proxy_fallbacks WHERE session_id={session} AND user_id={user}")
            .delete().await?;
        if proxies.len() > 1 {
            db::query!("INSERT INTO telegram_session_proxy_fallbacks(user_id,session_id,proxy_id,position)
                SELECT {user},{session},value::bigint,(ordinality-1)::smallint
                FROM jsonb_array_elements_text(CAST({ids} AS jsonb)) WITH ORDINALITY WHERE ordinality>1")
                .insert().await?;
        }
        Ok(())
    }).await
}

async fn decode(user: i64, id: i64) -> laravel::Result<RouteSnapshot> {
    let row = db::query!(
        "SELECT revision,encrypted_route FROM telegram_proxies WHERE id={id} AND user_id={user} AND enabled"
    )
    .select_one()
    .await?
    .ok_or(SessionError::Unavailable)?;
    decode_row(user, id, row.try_get("revision")?, row.try_get("encrypted_route")?)
}

pub(crate) fn decode_row(user: i64, id: i64, revision: i64, encrypted: String) -> laravel::Result<RouteSnapshot> {
    if encrypted.len() > 16384 {
        return Err(SessionError::Corrupt.into());
    }
    let value: Envelope = crypt::decrypt(&encrypted).map_err(|_| SessionError::Corrupt)?;
    if (value.owner, value.id, value.revision) != (user, id, revision) {
        return Err(SessionError::Corrupt.into());
    }
    Ok(RouteSnapshot {
        id,
        user,
        revision,
        route: ProxyRoute::parse(&value.route)?.with_profile_id(id),
    })
}

pub async fn route(user: i64, id: i64) -> laravel::Result<RouteSnapshot> {
    decode(user, id).await
}

pub async fn assigned(user: i64, session: i64) -> laravel::Result<RouteSnapshot> {
    optional_assigned(user, session)
        .await?
        .ok_or(SessionError::Unavailable.into())
}

pub async fn optional_assigned(user: i64, session: i64) -> laravel::Result<Option<RouteSnapshot>> {
    let rows = db::query!(
        "SELECT s.proxy_id AS primary_id,s.proxy_failure_limit,p.id,p.revision,p.encrypted_route
        FROM telegram_sessions s
        LEFT JOIN telegram_session_enabled_proxies e ON e.session_id=s.id AND e.user_id=s.user_id
        LEFT JOIN telegram_proxies p ON p.id=e.proxy_id AND p.user_id=s.user_id
        WHERE s.id={session} AND s.user_id={user} AND s.state<>'invalidated'
        ORDER BY e.position"
    )
    .select()
    .await?;
    let (first, backups) = rows.split_first().ok_or(SessionError::Unavailable)?;
    if first.try_get::<Option<i64>>("primary_id")?.is_none() {
        return Ok(None);
    }
    let decode = |row: &db::Row| {
        let id = row.try_get::<Option<i64>>("id")?.ok_or(SessionError::Unavailable)?;
        decode_row(user, id, row.try_get("revision")?, row.try_get("encrypted_route")?)
    };
    let failure_limit = u8::try_from(first.try_get::<i16>("proxy_failure_limit")?)?;
    let mut primary = decode(first)?;
    let backups = backups
        .iter()
        .map(|row| decode(row).map(|item| item.route))
        .collect::<laravel::Result<Vec<_>>>()?;
    primary.route = primary.route.with_fallbacks(backups, failure_limit);
    Ok(Some(primary))
}

#[derive(Debug)]
pub struct ProxyStatus {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub scheduled: bool,
    pub revision: i64,
    pub latest: Option<String>,
    pub mtproto: Option<String>,
}
pub async fn list(user: i64, after: i64) -> laravel::Result<Vec<ProxyStatus>> {
    let rows=db::query!("SELECT p.id,p.name,p.enabled,p.scheduled,p.revision,
        (SELECT h.outcome FROM telegram_proxy_probes h WHERE h.proxy_id=p.id AND h.revision=p.revision AND h.layer='dc2' ORDER BY h.id DESC LIMIT 1) AS latest,
        (SELECT h.outcome FROM telegram_proxy_probes h WHERE h.proxy_id=p.id AND h.revision=p.revision AND h.layer='mtproto' ORDER BY h.id DESC LIMIT 1) AS mtproto
        FROM telegram_proxies p WHERE p.user_id={user} AND p.id>{after} ORDER BY p.id LIMIT 100").select().await?;
    rows.into_iter()
        .map(|r| {
            Ok(ProxyStatus {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                enabled: r.try_get("enabled")?,
                scheduled: r.try_get("scheduled")?,
                revision: r.try_get("revision")?,
                latest: r.try_get("latest")?,
                mtproto: r.try_get("mtproto")?,
            })
        })
        .collect()
}

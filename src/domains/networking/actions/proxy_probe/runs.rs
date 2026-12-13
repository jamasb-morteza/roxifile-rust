//! Durable run admission and evidence. No database lock spans network I/O.
use super::{RouteSnapshot, Sample};
use crate::domains::{networking::proxy_registry, telegram::registry::SessionError};
use laravel::db;

pub(super) struct Claim {
    pub token: String,
    pub user: i64,
    pub id: i64,
    pub revision: i64,
    pub encrypted: String,
}

async fn gate() -> laravel::Result<()> {
    db::query!("SELECT singleton FROM telegram_proxy_probe_admission WHERE singleton FOR UPDATE")
        .scalar::<bool>()
        .await?
        .ok_or(SessionError::Unavailable)?;
    Ok(())
}

// The gate serializes admission/recovery/finish, not socket operations.
// Expired claims are unknown measurements, never connectivity failures.
async fn recover_locked() -> laravel::Result<u64> {
    let rows = db::query!(
        "UPDATE telegram_proxy_probe_runs SET state='interrupted',finished_at=clock_timestamp()
        WHERE state='running' AND deadline_at<=clock_timestamp() RETURNING proxy_id"
    )
    .update_returning_all()
    .await?;
    db::query!(
        "UPDATE telegram_proxies p SET probe_token=NULL
        WHERE EXISTS(SELECT 1 FROM telegram_proxy_probe_runs r WHERE r.token=p.probe_token AND r.state='interrupted')"
    )
    .update()
    .await?;
    for row in &rows {
        prune(row.try_get("proxy_id")?).await?;
    }
    Ok(rows.len() as u64)
}

pub async fn recover_expired() -> laravel::Result<u64> {
    db::transaction(async |_| {
        gate().await?;
        recover_locked().await
    })
    .await
}

pub(super) async fn claim(user: i64, id: i64, scheduled: bool, extended: bool) -> laravel::Result<Option<Claim>> {
    db::transaction(async |_| {
        gate().await?;
        recover_locked().await?;
        let row=db::query!("SELECT revision,encrypted_route,enabled,scheduled, next_probe_at<=clock_timestamp() AS due
            FROM telegram_proxies WHERE id={id} AND user_id={user} FOR UPDATE").select_one().await?.ok_or(SessionError::Unavailable)?;
        if !row.try_get::<bool>("enabled")? {return Err(SessionError::Unavailable.into());}
        if !row.try_get::<bool>("due")? || (scheduled && !row.try_get::<bool>("scheduled")?) {return Ok(None);}
        let active=db::query!("SELECT count(*) FROM telegram_proxy_probe_runs WHERE state='running'").scalar::<i64>().await?.unwrap_or(0);
        if active>=2 || db::query!("SELECT EXISTS(SELECT 1 FROM telegram_proxy_probe_runs WHERE proxy_id={id} AND state='running')").scalar::<bool>().await?==Some(true) {
            return Ok(None);
        }
        let revision=row.try_get::<i64>("revision")?;
        let encrypted=row.try_get::<String>("encrypted_route")?;
        let token=db::query!("UPDATE telegram_proxies SET next_probe_at=clock_timestamp()+interval '5 minutes',probe_token=gen_random_uuid()
            WHERE id={id} AND user_id={user} RETURNING probe_token::text AS token").update_returning().await?.ok_or(SessionError::Unavailable)?.try_get::<String>("token")?;
        let source=if scheduled{"scheduled"}else{"manual"};
        let mode=if extended{"extended"}else{"basic"};
        db::query!("INSERT INTO telegram_proxy_probe_runs(token,proxy_id,user_id,revision,source,mode,state,started_at,deadline_at)
            VALUES(CAST({token} AS uuid),{id},{user},{revision},{source},{mode},'running',clock_timestamp(),clock_timestamp()+interval '90 seconds')").insert().await?;
        Ok(Some(Claim{token,user,id,revision,encrypted}))
    }).await
}

impl Claim {
    pub fn snapshot(&self) -> laravel::Result<RouteSnapshot> {
        proxy_registry::decode_row(self.user, self.id, self.revision, self.encrypted.clone())
    }
}

fn classify(samples: &[Sample]) -> (&'static str, Option<&'static str>, Option<&'static str>) {
    if samples.iter().any(|s| s.layer == "mtproto" && s.outcome == "ok") {
        return ("reachable", None, None);
    }
    for layer in ["dns", "tcp", "socks5", "http_connect", "dc2", "mtproto"] {
        if let Some(s) = samples
            .iter()
            .find(|s| s.layer == layer && matches!(s.outcome, "failed" | "timeout" | "auth_rejected"))
        {
            return ("unreachable", Some(layer), Some(s.outcome));
        }
    }
    ("unknown", None, None)
}

pub(super) async fn finish(
    claim: &Claim,
    samples: Option<&[Sample]>,
    error_state: &str,
    elapsed: i64,
) -> laravel::Result<bool> {
    let id = claim.id;
    let user = claim.user;
    let revision = claim.revision;
    let token = claim.token.as_str();
    db::transaction(async |_| {
        gate().await?;
        let current=db::query!("SELECT revision,enabled,probe_token::text AS token FROM telegram_proxies WHERE id={id} AND user_id={user} FOR UPDATE").select_one().await?;
        let valid=match current {
            Some(row)=>row.try_get::<i64>("revision")?==revision && row.try_get::<bool>("enabled")? && row.try_get::<Option<String>>("token")?.as_deref()==Some(token),
            None=>false,
        };
        let active=db::query!("SELECT state='running' AS active,deadline_at>clock_timestamp() AS fresh
            FROM telegram_proxy_probe_runs WHERE token::text={token} AND proxy_id={id} AND user_id={user} AND revision={revision} FOR UPDATE").select_one().await?;
        let Some(active)=active else{return Ok(false);};
        if !active.try_get::<bool>("active")? {return Ok(false);}
        let state=if !active.try_get::<bool>("fresh")? {"interrupted"}else if !valid{"superseded"}else if samples.is_some(){"completed"}else{error_state};
        let (result,layer,code)=if state=="completed"{
            let samples=samples.unwrap();
            super::persist_samples(id,user,revision,token,samples).await?;
            let (result,layer,code)=classify(samples);
            (Some(result),layer,code)
        }else{(None,None,None)};
        db::query!("UPDATE telegram_proxy_probe_runs SET state={state},result={result},failure_layer={layer},failure_code={code},
            finished_at=clock_timestamp(),duration_ms={elapsed} WHERE token::text={token} AND state='running'").update().await?;
        db::query!("UPDATE telegram_proxies SET probe_token=NULL WHERE id={id} AND user_id={user} AND probe_token::text={token}").update().await?;
        prune(id).await?;
        Ok(state=="completed")
    }).await
}

// 300 groups cover a full day at the normal five-minute cadence.
async fn prune(id: i64) -> laravel::Result<()> {
    db::query!("DELETE FROM telegram_proxy_probes h WHERE h.proxy_id={id} AND h.probe_token IN
        (SELECT token FROM telegram_proxy_probe_runs WHERE proxy_id={id} AND state<>'running' ORDER BY started_at DESC,token DESC OFFSET 300)").delete().await?;
    db::query!("DELETE FROM telegram_proxy_probe_runs WHERE proxy_id={id} AND state<>'running' AND token IN
        (SELECT token FROM telegram_proxy_probe_runs WHERE proxy_id={id} AND state<>'running' ORDER BY started_at DESC,token DESC OFFSET 300)").delete().await?;
    Ok(())
}

#[derive(Debug)]
pub struct RunEvidence {
    pub token: String,
    pub revision: i64,
    pub source: String,
    pub mode: String,
    pub state: String,
    pub result: Option<String>,
    pub failure_layer: Option<String>,
    pub failure_code: Option<String>,
    pub started_ms: i64,
    pub finished_ms: Option<i64>,
    pub duration_ms: Option<i64>,
}

pub async fn history(user: i64, id: i64) -> laravel::Result<Vec<RunEvidence>> {
    let rows=db::query!("SELECT r.token::text AS token,r.revision,r.source,r.mode,r.state,r.result,r.failure_layer,r.failure_code,
        (extract(epoch FROM r.started_at)*1000)::bigint AS started_ms,(extract(epoch FROM r.finished_at)*1000)::bigint AS finished_ms,r.duration_ms
        FROM telegram_proxy_probe_runs r JOIN telegram_proxies p ON p.id=r.proxy_id AND p.user_id=r.user_id AND p.revision=r.revision
        WHERE r.proxy_id={id} AND r.user_id={user} ORDER BY r.started_at DESC,r.token DESC LIMIT 40").select().await?;
    rows.into_iter()
        .map(|r| {
            Ok(RunEvidence {
                token: r.try_get("token")?,
                revision: r.try_get("revision")?,
                source: r.try_get("source")?,
                mode: r.try_get("mode")?,
                state: r.try_get("state")?,
                result: r.try_get("result")?,
                failure_layer: r.try_get("failure_layer")?,
                failure_code: r.try_get("failure_code")?,
                started_ms: r.try_get("started_ms")?,
                finished_ms: r.try_get("finished_ms")?,
                duration_ms: r.try_get("duration_ms")?,
            })
        })
        .collect()
}

#[derive(Debug)]
pub struct Availability {
    pub revision: i64,
    pub enabled: bool,
    pub scheduled: bool,
    pub next_due_ms: i64,
    pub reachable: i64,
    pub unreachable: i64,
    pub unknown: i64,
    pub running: i64,
    pub latest_ms: Option<i64>,
}
impl Availability {
    pub fn percent(&self) -> Option<f64> {
        let measured = self.reachable + self.unreachable;
        (measured > 0).then(|| 100.0 * self.reachable as f64 / measured as f64)
    }
}

/// 24-hour observed reachability, restricted to retained runs and current
/// revision. Interrupted/superseded/configuration failures are unknown.
pub async fn availability(user: i64, id: i64) -> laravel::Result<Availability> {
    let row=db::query!("SELECT p.revision,p.enabled,p.scheduled,(extract(epoch FROM p.next_probe_at)*1000)::bigint AS next_due_ms,
        count(r.token) FILTER(WHERE r.result='reachable') AS reachable,
        count(r.token) FILTER(WHERE r.result='unreachable') AS unreachable,
        count(r.token) FILTER(WHERE r.state<>'running' AND (r.result IS NULL OR r.result='unknown')) AS unknown,
        count(r.token) FILTER(WHERE r.state='running') AS running,
        (extract(epoch FROM max(r.finished_at) FILTER(WHERE r.result IN ('reachable','unreachable')))*1000)::bigint AS latest_ms
        FROM telegram_proxies p LEFT JOIN telegram_proxy_probe_runs r ON r.proxy_id=p.id AND r.user_id=p.user_id AND r.revision=p.revision
        AND r.started_at>=clock_timestamp()-interval '24 hours'
        WHERE p.id={id} AND p.user_id={user} GROUP BY p.id").select_one().await?.ok_or(SessionError::Unavailable)?;
    Ok(Availability {
        revision: row.try_get("revision")?,
        enabled: row.try_get("enabled")?,
        scheduled: row.try_get("scheduled")?,
        next_due_ms: row.try_get("next_due_ms")?,
        reachable: row.try_get("reachable")?,
        unreachable: row.try_get("unreachable")?,
        unknown: row.try_get("unknown")?,
        running: row.try_get("running")?,
        latest_ms: row.try_get("latest_ms")?,
    })
}

use super::{
    proxy::ProxyRoute,
    proxy_registry::{self, RouteSnapshot},
};
use laravel::db;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, lookup_host},
    time::timeout,
};

const LIMIT: Duration = Duration::from_secs(5);
const DC2: [u8; 4] = [149, 154, 167, 51];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub layer: &'static str,
    pub outcome: &'static str,
    pub duration_ms: i64,
    pub finished_ms: i64,
}

fn sample(layer: &'static str, outcome: &'static str, started: Instant) -> Sample {
    Sample {
        layer,
        outcome,
        duration_ms: started.elapsed().as_millis() as i64,
        finished_ms: now_ms(),
    }
}
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
fn skipped(layer: &'static str) -> Sample {
    Sample {
        layer,
        outcome: "skipped",
        duration_ms: 0,
        finished_ms: now_ms(),
    }
}

async fn negotiate(stream: &mut TcpStream, url: &url::Url) -> std::io::Result<bool> {
    let username = url.username().as_bytes();
    let password = url.password().unwrap_or("").as_bytes();
    let method = if username.is_empty() { 0 } else { 2 };
    stream.write_all(&[5, 1, method]).await?;
    let mut reply = [0; 2];
    stream.read_exact(&mut reply).await?;
    if reply != [5, method] {
        return Ok(false);
    }
    if method == 2 {
        let mut request = vec![1, username.len() as u8];
        request.extend_from_slice(username);
        request.push(password.len() as u8);
        request.extend_from_slice(password);
        stream.write_all(&request).await?;
        stream.read_exact(&mut reply).await?;
        if reply != [1, 0] {
            return Ok(false);
        }
    }
    Ok(true)
}
async fn tunnel(stream: &mut TcpStream) -> std::io::Result<bool> {
    let mut request = vec![5, 1, 0, 1];
    request.extend_from_slice(&DC2);
    request.extend_from_slice(&443u16.to_be_bytes());
    stream.write_all(&request).await?;
    let mut reply = [0; 4];
    stream.read_exact(&mut reply).await?;
    if reply[..3] != [5, 0, 0] {
        return Ok(false);
    }
    let length = match reply[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(stream.read_u8().await?),
        _ => return Ok(false),
    };
    let mut rest = vec![0; length + 2];
    stream.read_exact(&mut rest).await?;
    Ok(true)
}

/// Unauthenticated, bounded req_pq_multi / resPQ reachability check.
/// No key generation, account login, message, or session access.
async fn mtproto(stream: &mut TcpStream) -> std::io::Result<bool> {
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(std::io::Error::other)?;
    let message_id = ((now.as_secs() << 32) | ((u64::from(now.subsec_nanos()) << 32) / 1_000_000_000)) & !3;
    let mut packet = vec![0xef, 10];
    packet.extend_from_slice(&[0; 8]);
    packet.extend_from_slice(&message_id.to_le_bytes());
    packet.extend_from_slice(&20u32.to_le_bytes());
    packet.extend_from_slice(&0xbe7e8ef1u32.to_le_bytes());
    packet.extend_from_slice(&nonce);
    stream.write_all(&packet).await?;
    let prefix = stream.read_u8().await?;
    let words = if prefix == 127 {
        let mut extended = [0; 4];
        stream.read_exact(&mut extended[..3]).await?;
        let words = u32::from_le_bytes(extended);
        if words < 127 {
            return Ok(false);
        }
        words
    } else if prefix < 127 {
        u32::from(prefix)
    } else {
        return Ok(false);
    };
    if !(16..=1024).contains(&words) {
        return Ok(false);
    }
    let mut response = vec![0; words as usize * 4];
    stream.read_exact(&mut response).await?;
    Ok(valid_respq(&response, &nonce))
}

fn valid_respq(response: &[u8], nonce: &[u8; 16]) -> bool {
    if !(64..=4096).contains(&response.len())
        || response[..8] != [0; 8]
        || u32::from_le_bytes(response[16..20].try_into().unwrap()) as usize != response.len() - 20
        || u32::from_le_bytes(response[20..24].try_into().unwrap()) != 0x05162463
        || &response[24..40] != nonce
    {
        return false;
    }
    let pq_len = response[56] as usize;
    if !(1..=8).contains(&pq_len) {
        return false;
    }
    let vector = 56 + (1 + pq_len).div_ceil(4) * 4;
    if vector + 8 > response.len() || u32::from_le_bytes(response[vector..vector + 4].try_into().unwrap()) != 0x1cb5c415
    {
        return false;
    }
    let count = u32::from_le_bytes(response[vector + 4..vector + 8].try_into().unwrap()) as usize;
    (1..=32).contains(&count) && vector + 8 + 8 * count == response.len()
}

/// Measure independent layers; only a matching resPQ verifies protocol reachability.
pub async fn measure(route: &ProxyRoute) -> Vec<Sample> {
    let Ok(url) = url::Url::parse(route.as_str()) else {
        return vec![
            skipped("dns"),
            skipped("tcp"),
            skipped("socks5"),
            skipped("dc2"),
            skipped("mtproto"),
        ];
    };
    let mut result = Vec::with_capacity(5);
    let now = Instant::now();
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    let port = url.port().unwrap_or(0);
    let address = match timeout(LIMIT, async {
        if let Ok(ip) = host.parse::<std::net::IpAddr>() {
            return Ok(Some(SocketAddr::new(ip, port)));
        }
        Ok::<_, std::io::Error>(lookup_host((host, port)).await?.next())
    })
    .await
    {
        Ok(Ok(Some(address))) => {
            result.push(if host.parse::<std::net::IpAddr>().is_ok() {
                skipped("dns")
            } else {
                sample("dns", "ok", now)
            });
            address
        }
        other => {
            result.push(sample("dns", if other.is_err() { "timeout" } else { "failed" }, now));
            result.extend([skipped("tcp"), skipped("socks5"), skipped("dc2"), skipped("mtproto")]);
            return result;
        }
    };
    let now = Instant::now();
    let mut stream = match timeout(LIMIT, TcpStream::connect(address)).await {
        Ok(Ok(stream)) => {
            result.push(sample("tcp", "ok", now));
            stream
        }
        other => {
            result.push(sample("tcp", if other.is_err() { "timeout" } else { "failed" }, now));
            result.extend([skipped("socks5"), skipped("dc2"), skipped("mtproto")]);
            return result;
        }
    };
    let now = Instant::now();
    let outcome = match timeout(LIMIT, negotiate(&mut stream, &url)).await {
        Ok(Ok(true)) => "ok",
        Ok(Ok(false)) => "auth_rejected",
        Ok(Err(_)) => "failed",
        Err(_) => "timeout",
    };
    result.push(sample("socks5", outcome, now));
    if outcome != "ok" {
        result.extend([skipped("dc2"), skipped("mtproto")]);
        return result;
    }
    let now = Instant::now();
    let outcome = match timeout(LIMIT, tunnel(&mut stream)).await {
        Ok(Ok(true)) => "ok",
        Ok(_) => "failed",
        Err(_) => "timeout",
    };
    result.push(sample("dc2", outcome, now));
    if outcome != "ok" {
        result.push(skipped("mtproto"));
        return result;
    }
    let now = Instant::now();
    let outcome = match timeout(LIMIT, mtproto(&mut stream)).await {
        Ok(Ok(true)) => "ok",
        Ok(_) => "failed",
        Err(_) => "timeout",
    };
    result.push(sample("mtproto", outcome, now));
    result
}

/// Claim a five-minute interval before network I/O. A crashed probe never
/// holds a database transaction across a socket operation.
pub async fn run(user: i64, id: i64) -> laravel::Result<Vec<Sample>> {
    run_inner(user, id, false).await
}
async fn run_inner(user: i64, id: i64, scheduled: bool) -> laravel::Result<Vec<Sample>> {
    let snapshot = proxy_registry::route(user, id).await?;
    let revision = snapshot.revision;
    let token = db::query!(
        "UPDATE telegram_proxies SET next_probe_at=clock_timestamp()+interval '5 minutes',probe_token=gen_random_uuid()
        WHERE id={id} AND user_id={user} AND enabled AND revision={revision} AND next_probe_at<=clock_timestamp()
        AND (NOT {scheduled} OR telegram_proxies.scheduled) RETURNING probe_token::text AS token"
    )
    .update_returning()
    .await?;
    let Some(row) = token else { return Ok(vec![]) };
    let token: String = row.try_get("token")?;
    let result = measure(&snapshot.route).await;
    if !persist(&snapshot, &token, &result).await? {
        return Err(super::registry::SessionError::Unavailable.into());
    }
    Ok(result)
}
async fn persist(snapshot: &RouteSnapshot, token: &str, samples: &[Sample]) -> laravel::Result<bool> {
    let id = snapshot.id;
    let user = snapshot.user;
    let revision = snapshot.revision;
    db::transaction(async |_| {
        let current=db::query!("SELECT revision FROM telegram_proxies WHERE id={id} AND user_id={user} AND enabled AND probe_token::text={token} FOR UPDATE").scalar::<i64>().await?;
        if current!=Some(revision){return Ok(false);}
        for sample in samples {
            let Sample{layer,outcome,duration_ms,finished_ms}=*sample;
            db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at,finished_at)
                VALUES({id},{user},{revision},CAST({token} AS uuid),{layer},{outcome},{duration_ms},to_timestamp(CAST({finished_ms} AS double precision)/1000)-({duration_ms}*interval '1 millisecond'),to_timestamp(CAST({finished_ms} AS double precision)/1000))").insert().await?;
        }
        db::query!("DELETE FROM telegram_proxy_probes WHERE proxy_id={id} AND id NOT IN
            (SELECT id FROM telegram_proxy_probes WHERE proxy_id={id} ORDER BY id DESC LIMIT 400)").delete().await?;
        db::query!("UPDATE telegram_proxies SET probe_token=NULL WHERE id={id} AND probe_token::text={token}").update().await?;
        Ok(true)
    }).await
}
pub async fn scheduled() -> laravel::Result<()> {
    let rows=db::query!("SELECT id,user_id FROM telegram_proxies WHERE enabled AND scheduled AND next_probe_at<=clock_timestamp() ORDER BY next_probe_at,id LIMIT 2").select().await?;
    for row in rows {
        let id = row.try_get::<i64>("id")?;
        let user = row.try_get::<i64>("user_id")?;
        if run_inner(user, id, true).await.is_err() {
            tracing::warn!(proxy_id = id, "Proxy probe deferred");
        }
    }
    Ok(())
}
pub async fn history(user: i64, id: i64) -> laravel::Result<Vec<Sample>> {
    let rows=db::query!("SELECT h.layer,h.outcome,h.duration_ms,(extract(epoch FROM h.finished_at)*1000)::bigint AS finished_ms FROM telegram_proxy_probes h JOIN telegram_proxies p ON p.id=h.proxy_id AND p.user_id=h.user_id AND p.revision=h.revision WHERE h.proxy_id={id} AND h.user_id={user} ORDER BY h.id DESC LIMIT 40").select().await?;
    rows.into_iter()
        .map(|row| {
            let layer = match row.try_get::<String>("layer")?.as_str() {
                "dns" => "dns",
                "tcp" => "tcp",
                "socks5" => "socks5",
                "dc2" => "dc2",
                "mtproto" => "mtproto",
                _ => return Err(super::registry::SessionError::Corrupt.into()),
            };
            let outcome = match row.try_get::<String>("outcome")?.as_str() {
                "ok" => "ok",
                "failed" => "failed",
                "timeout" => "timeout",
                "skipped" => "skipped",
                "auth_rejected" => "auth_rejected",
                _ => return Err(super::registry::SessionError::Corrupt.into()),
            };
            Ok(Sample {
                layer,
                outcome,
                duration_ms: row.try_get("duration_ms")?,
                finished_ms: row.try_get("finished_ms")?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respq_rejects_wrong_nonce_truncation_and_invalid_vector() {
        let nonce = [9; 16];
        let mut response = vec![0; 76];
        response[16..20].copy_from_slice(&56u32.to_le_bytes());
        response[20..24].copy_from_slice(&0x05162463u32.to_le_bytes());
        response[24..40].copy_from_slice(&nonce);
        response[56] = 1;
        response[57] = 15;
        response[60..64].copy_from_slice(&0x1cb5c415u32.to_le_bytes());
        response[64..68].copy_from_slice(&1u32.to_le_bytes());
        assert!(valid_respq(&response, &nonce));
        assert!(!valid_respq(&response, &[8; 16]));
        for end in 0..response.len() {
            assert!(!valid_respq(&response[..end], &nonce));
        }
        response[64..68].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!valid_respq(&response, &nonce));
    }
}

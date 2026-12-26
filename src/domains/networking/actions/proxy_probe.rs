mod extended;
mod runs;
use super::{
    proxy::{HttpConnectOutcome, ProxyRoute, ProxyScheme, http_connect_tunnel},
    proxy_registry::RouteSnapshot,
};
use crate::domains::networking::services::proxy_tunnel::{negotiate, tunnel};
pub use extended::probe_gateway_ip;
use laravel::db;
pub use runs::{Availability, RunEvidence, availability, history as run_history, recover_expired};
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
    pub http_status: Option<i16>,
    pub answer_count: Option<i32>,
    pub out_segments: Option<i64>,
    pub retransmitted_segments: Option<i64>,
}

impl Sample {
    pub fn destination(&self) -> &'static str {
        match self.layer {
            "dns" | "tcp" | "socks5" | "http_connect" => "configured_proxy",
            "dc2" | "mtproto" => "telegram_dc2",
            "telegram_api" | "destination_dns" => "api.telegram.org",
            "telegram_web" => "web.telegram.org",
            "google" => "www.google.com",
            "cloudflare" => "www.cloudflare.com",
            "cloudflare_ip" | "doh" => "1.1.1.1",
            "gateway" => "local_default_gateway",
            "tcp_retransmissions" => "local_network_namespace",
            _ => "unknown",
        }
    }
}

fn sample(layer: &'static str, outcome: &'static str, started: Instant) -> Sample {
    Sample {
        layer,
        outcome,
        duration_ms: started.elapsed().as_millis() as i64,
        finished_ms: now_ms(),
        http_status: None,
        answer_count: None,
        out_segments: None,
        retransmitted_segments: None,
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
        http_status: None,
        answer_count: None,
        out_segments: None,
        retransmitted_segments: None,
    }
}

/// Operator check using Grammers' bootstrap address for the verified home DC.
/// Never reads the session checkpoint or changes scheduled DC2 health samples.
#[cfg(feature = "grammers-client")]
pub(crate) async fn check_session_route(user: i64, session: i64) -> laravel::Result<i32> {
    let missing = || laravel::abort_with(422, "No verified Telegram data center for this connection.");
    let dc = db::query!(
        "SELECT verified_home_dc FROM telegram_sessions WHERE user_id={user} AND id={session}
         AND state='authorized' AND invalid_session_at IS NULL AND verified_home_dc IS NOT NULL"
    )
    .scalar::<i32>()
    .await?
    .ok_or_else(missing)?;
    let target = grammers_session::SessionData::default()
        .dc_options
        .get(&dc)
        .ok_or_else(missing)?
        .ipv4;
    let assigned = super::proxy_registry::assigned(user, session).await?;
    let (mut stream, _) = assigned
        .route
        .open_tunnel(&target.ip().to_string(), target.port())
        .await
        .ok_or_else(|| laravel::abort_with(502, "Could not connect to Telegram through the assigned proxy route."))?;
    if !matches!(timeout(LIMIT, mtproto(&mut stream)).await, Ok(Ok(true))) {
        return Err(laravel::abort_with(
            504,
            "The proxy tunnel opened but Telegram did not return a valid response.",
        ));
    }
    Ok(dc)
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
    let connect_layer = match route.scheme() {
        ProxyScheme::Socks5 => "socks5",
        ProxyScheme::HttpConnect => "http_connect",
    };
    let Ok(url) = url::Url::parse(route.as_str()) else {
        return vec![
            skipped("dns"),
            skipped("tcp"),
            skipped(connect_layer),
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
            result.extend([
                skipped("tcp"),
                skipped(connect_layer),
                skipped("dc2"),
                skipped("mtproto"),
            ]);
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
            result.extend([skipped(connect_layer), skipped("dc2"), skipped("mtproto")]);
            return result;
        }
    };

    let target_ip = std::net::Ipv4Addr::from(DC2).to_string();
    if route.scheme() == ProxyScheme::HttpConnect {
        let now = Instant::now();
        let outcome = match timeout(LIMIT, http_connect_tunnel(&mut stream, &url, &target_ip, 443)).await {
            Ok(Ok(HttpConnectOutcome::Connected)) => "ok",
            Ok(Ok(HttpConnectOutcome::AuthRejected)) => "auth_rejected",
            Ok(Ok(HttpConnectOutcome::Failed)) | Ok(Err(_)) => "failed",
            Err(_) => "timeout",
        };
        result.push(sample("http_connect", outcome, now));
        if outcome != "ok" {
            result.extend([skipped("dc2"), skipped("mtproto")]);
            return result;
        }
        result.push(sample("dc2", "ok", now));
    } else {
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
        let outcome = match timeout(LIMIT, tunnel(&mut stream, &target_ip, 443)).await {
            Ok(Ok(true)) => "ok",
            Ok(_) => "failed",
            Err(_) => "timeout",
        };
        result.push(sample("dc2", outcome, now));
        if outcome != "ok" {
            result.push(skipped("mtproto"));
            return result;
        }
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
    run_inner(user, id, false, false).await
}
pub async fn run_extended(user: i64, id: i64) -> laravel::Result<Vec<Sample>> {
    run_inner(user, id, false, true).await
}
async fn run_inner(user: i64, id: i64, scheduled: bool, include_extended: bool) -> laravel::Result<Vec<Sample>> {
    let Some(claim) = runs::claim(user, id, scheduled, include_extended).await? else {
        return Ok(vec![]);
    };
    let started = Instant::now();
    let snapshot = match claim.snapshot() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            runs::finish(
                &claim,
                None,
                "configuration_error",
                started.elapsed().as_millis() as i64,
            )
            .await?;
            return Err(error);
        }
    };
    let result = timeout(Duration::from_secs(60), async {
        let mut result = measure(&snapshot.route).await;
        if include_extended {
            result.extend(extended::measure(&snapshot.route).await);
        }
        result
    })
    .await;
    let elapsed = started.elapsed().as_millis() as i64;
    let Ok(result) = result else {
        runs::finish(&claim, None, "interrupted", elapsed).await?;
        return Err(crate::domains::telegram::registry::SessionError::Unavailable.into());
    };
    if !runs::finish(&claim, Some(&result), "interrupted", elapsed).await? {
        return Err(crate::domains::telegram::registry::SessionError::Unavailable.into());
    }
    Ok(result)
}
async fn persist_samples(id: i64, user: i64, revision: i64, token: &str, samples: &[Sample]) -> laravel::Result<()> {
    for sample in samples {
        let Sample {
            layer,
            outcome,
            duration_ms,
            finished_ms,
            http_status,
            answer_count,
            out_segments,
            retransmitted_segments,
        } = *sample;
        db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at,finished_at,http_status,answer_count,out_segments,retransmitted_segments)
            VALUES({id},{user},{revision},CAST({token} AS uuid),{layer},{outcome},{duration_ms},to_timestamp(CAST({finished_ms} AS double precision)/1000)-({duration_ms}*interval '1 millisecond'),to_timestamp(CAST({finished_ms} AS double precision)/1000),{http_status},{answer_count},{out_segments},{retransmitted_segments})").insert().await?;
    }
    Ok(())
}
pub async fn scheduled() -> laravel::Result<()> {
    recover_expired().await?;
    let rows=db::query!("SELECT id,user_id FROM telegram_proxies WHERE enabled AND scheduled AND next_probe_at<=clock_timestamp() AND NOT EXISTS(SELECT 1 FROM telegram_proxy_probe_runs r WHERE r.proxy_id=telegram_proxies.id AND r.state='running') ORDER BY next_probe_at,id LIMIT 2").select().await?;
    for row in rows {
        let id = row.try_get::<i64>("id")?;
        let user = row.try_get::<i64>("user_id")?;
        if run_inner(user, id, true, false).await.is_err() {
            tracing::warn!(proxy_id = id, "Proxy probe deferred");
        }
    }
    Ok(())
}
pub async fn history(user: i64, id: i64) -> laravel::Result<Vec<Sample>> {
    let rows=db::query!("SELECT h.layer,h.outcome,h.duration_ms,h.http_status,h.answer_count,h.out_segments,h.retransmitted_segments,(extract(epoch FROM h.finished_at)*1000)::bigint AS finished_ms FROM telegram_proxy_probes h JOIN telegram_proxies p ON p.id=h.proxy_id AND p.user_id=h.user_id AND p.revision=h.revision WHERE h.proxy_id={id} AND h.user_id={user} ORDER BY h.id DESC LIMIT 40").select().await?;
    rows.into_iter()
        .map(|row| {
            let layer = match row.try_get::<String>("layer")?.as_str() {
                "dns" => "dns",
                "tcp" => "tcp",
                "socks5" => "socks5",
                "http_connect" => "http_connect",
                "dc2" => "dc2",
                "mtproto" => "mtproto",
                "telegram_api" => "telegram_api",
                "telegram_web" => "telegram_web",
                "google" => "google",
                "cloudflare" => "cloudflare",
                "cloudflare_ip" => "cloudflare_ip",
                "destination_dns" => "destination_dns",
                "doh" => "doh",
                "gateway" => "gateway",
                "tcp_retransmissions" => "tcp_retransmissions",

                _ => return Err(crate::domains::telegram::registry::SessionError::Corrupt.into()),
            };
            let outcome = match row.try_get::<String>("outcome")?.as_str() {
                "ok" => "ok",
                "failed" => "failed",
                "timeout" => "timeout",
                "skipped" => "skipped",
                "auth_rejected" => "auth_rejected",
                _ => return Err(crate::domains::telegram::registry::SessionError::Corrupt.into()),
            };
            Ok(Sample {
                layer,
                outcome,
                duration_ms: row.try_get("duration_ms")?,
                finished_ms: row.try_get("finished_ms")?,
                http_status: row.try_get("http_status")?,
                answer_count: row.try_get("answer_count")?,
                out_segments: row.try_get("out_segments")?,
                retransmitted_segments: row.try_get("retransmitted_segments")?,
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

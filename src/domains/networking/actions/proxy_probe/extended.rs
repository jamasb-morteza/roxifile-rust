//! Explicit, bounded extended diagnostics. Fixed destinations only.
//! Host observations describe the local network namespace, not proxy quality.
use super::{LIMIT, Sample, sample, skipped};
use crate::domains::networking::proxy::{ProxyRoute, ProxyScheme};
use std::{net::Ipv4Addr, time::Instant};
use tokio::time::timeout;

const DESTINATIONS: [(&str, &str); 5] = [
    ("telegram_api", "https://api.telegram.org/"),
    ("telegram_web", "https://web.telegram.org/"),
    ("google", "https://www.google.com/generate_204"),
    ("cloudflare", "https://www.cloudflare.com/cdn-cgi/trace"),
    ("cloudflare_ip", "https://1.1.1.1/"),
];
const DOH: &str = "https://1.1.1.1/dns-query?name=api.telegram.org&type=A";
const MAX_DNS_BODY: usize = 16_384;

// Grammers uses the raw URL username/password fields, without percent decoding.
// Reqwest's matcher decodes percent escapes. Escape every percent a second
// time to preserve the same bytes rather than probe a different credential.
fn http_proxy(route: &ProxyRoute) -> Option<reqwest::Proxy> {
    let url = url::Url::parse(route.as_str()).ok()?;
    let host = url.host_str()?;
    let port = url.port()?;
    let auth = if url.username().is_empty() {
        String::new()
    } else {
        format!(
            "{}:{}@",
            url.username().replace('%', "%25"),
            url.password().unwrap_or("").replace('%', "%25")
        )
    };
    let scheme = match route.scheme() {
        ProxyScheme::Socks5 => "socks5h",
        ProxyScheme::HttpConnect => "http",
    };
    let proxy_url = url::Url::parse(&format!("{scheme}://{auth}{host}:{port}")).ok()?;
    // Reqwest accepts a URL before Hyper's HTTP-URI matcher parses it.
    // That matcher silently drops invalid authorities, which otherwise
    // permits direct requests. Check the actual matcher and auth bytes.
    let matcher = hyper_util::client::proxy::matcher::Matcher::builder()
        .all(proxy_url.as_str())
        .build();
    let matched = matcher.intercept(&DESTINATIONS[0].1.parse().ok()?)?;
    let expected_auth = (!url.username().is_empty()).then(|| (url.username(), url.password().unwrap_or("")));
    if matched.uri().scheme_str() != Some(scheme)
        || matched.uri().host() != Some(host)
        || matched.uri().port_u16() != Some(port)
        || matched.raw_auth() != expected_auth
    {
        return None;
    }
    reqwest::Proxy::all(proxy_url).ok()
}

fn client(route: &ProxyRoute) -> Option<reqwest::Client> {
    client_builder(route)?.build().ok()
}

fn client_builder(route: &ProxyRoute) -> Option<reqwest::ClientBuilder> {
    // Match Laravel's ring provider; tolerate an already installed provider.
    let _ = rustls::crypto::ring::default_provider().install_default();
    Some(
        reqwest::Client::builder()
            .no_proxy()
            .proxy(http_proxy(route)?)
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(LIMIT)
            .timeout(LIMIT)
            .pool_max_idle_per_host(0),
    )
}

async fn https(client: &reqwest::Client, layer: &'static str, target: &'static str) -> Sample {
    let start = Instant::now();
    match timeout(LIMIT, client.head(target).send()).await {
        Ok(Ok(response)) => {
            // HTTP response proves TLS/HTTP reachability, not API authorization.
            let status = response.status().as_u16();
            let mut s = sample(layer, if status == 407 { "failed" } else { "ok" }, start);
            s.http_status = Some(status as i16);
            s
        }
        Ok(Err(e)) => sample(layer, if e.is_timeout() { "timeout" } else { "failed" }, start),
        Err(_) => sample(layer, "timeout", start),
    }
}

fn dns_answers(body: &[u8]) -> Option<i32> {
    if body.len() > MAX_DNS_BODY {
        return None;
    }
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    if body.get("Status")?.as_u64()? != 0 || body.get("TC")?.as_bool()? {
        return None;
    }
    let questions = body.get("Question")?.as_array()?;
    if questions.len() != 1
        || questions[0].get("type")?.as_u64() != Some(1)
        || !questions[0]
            .get("name")?
            .as_str()?
            .trim_end_matches('.')
            .eq_ignore_ascii_case("api.telegram.org")
    {
        return None;
    }
    // Count only A records for the requested name. A CNAME-only answer is
    // deliberately not sufficient evidence for this fixed A-record probe.
    let count = body
        .get("Answer")?
        .as_array()?
        .iter()
        .filter(|a| {
            a.get("type").and_then(|v| v.as_u64()) == Some(1)
                && a.get("name")
                    .and_then(|v| v.as_str())
                    .is_some_and(|n| n.trim_end_matches('.').eq_ignore_ascii_case("api.telegram.org"))
                && a.get("data")
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.parse::<Ipv4Addr>().ok())
                    .is_some()
        })
        .count();
    if count == 0 { None } else { i32::try_from(count).ok() }
}

async fn doh(client: &reqwest::Client) -> Sample {
    let start = Instant::now();
    let mut status = None;
    let result = timeout(LIMIT, async {
        let mut response = client.get(DOH).header("Accept", "application/dns-json").send().await?;
        status = Some(response.status().as_u16() as i16);
        if status != Some(200) || response.content_length().is_some_and(|n| n > MAX_DNS_BODY as u64) {
            return Ok::<Option<i32>, reqwest::Error>(None);
        }
        if !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(';')
                    .next()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/dns-json"))
            })
        {
            return Ok(None);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if chunk.len() > MAX_DNS_BODY - body.len() {
                return Ok(None);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(dns_answers(&body))
    })
    .await;
    let (outcome, answers) = match result {
        Ok(Ok(Some(count))) => ("ok", Some(count)),
        Ok(Err(e)) if e.is_timeout() => ("timeout", None),
        Err(_) => ("timeout", None),
        _ => ("failed", None),
    };
    let mut s = sample("doh", outcome, start);
    s.http_status = status;
    s.answer_count = answers;
    s
}

async fn destination_dns() -> Sample {
    let start = Instant::now();
    let result = timeout(LIMIT, tokio::net::lookup_host(("api.telegram.org", 443))).await;
    match result {
        Ok(Ok(addresses)) => {
            let count = addresses
                .map(|a| a.ip())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            let mut s = sample("destination_dns", if count > 0 { "ok" } else { "failed" }, start);
            s.answer_count = i32::try_from(count).ok();
            s
        }
        Ok(Err(_)) => sample("destination_dns", "failed", start),
        Err(_) => sample("destination_dns", "timeout", start),
    }
}

fn default_gateway(routes: &str) -> Option<Ipv4Addr> {
    routes
        .lines()
        .filter_map(|line| {
            let f = line.split_whitespace().collect::<Vec<_>>();
            if f.len() < 8 || f[1] != "00000000" || f[7] != "00000000" || f[2].len() != 8 {
                return None;
            }
            let flags = u16::from_str_radix(f[3], 16).ok()?;
            if flags & 3 != 3 || flags & 0x200 != 0 {
                return None;
            }
            let ip = Ipv4Addr::from(u32::from_str_radix(f[2], 16).ok()?.to_le_bytes());
            if ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_multicast()
                || ip.is_broadcast()
                || ip.octets()[0] >= 240
            {
                return None;
            }
            Some((f[6].parse::<u64>().ok()?, ip))
        })
        .min_by_key(|(metric, _)| *metric)
        .map(|(_, ip)| ip)
}

pub async fn probe_gateway_ip(ip: Ipv4Addr) -> Sample {
    let start = Instant::now();
    let ip_str = ip.to_string();
    // No shell, no request-supplied target, no privilege escalation.
    let result =
        laravel::process::Process::new(["/usr/bin/ping", "-n", "-q", "-c", "2", "-W", "1", "-w", "3", &ip_str])
            .without_inheriting_env()
            .env("LC_ALL", "C")
            .quietly()
            .timeout(LIMIT)
            .run()
            .await;
    match result {
        Ok(output) if output.successful() => sample("gateway", "ok", start),
        Ok(output) if output.exit_code() == Some(1) => sample("gateway", "failed", start),
        Ok(_) => skipped("gateway"),
        Err(err) if err.downcast_ref::<laravel::process::ProcessTimedOut>().is_some() => {
            sample("gateway", "timeout", start)
        }
        Err(_) => skipped("gateway"),
    }
}

async fn gateway() -> Sample {
    let Some(ip) = tokio::fs::read_to_string("/proc/net/route")
        .await
        .ok()
        .and_then(|text| default_gateway(&text))
    else {
        return skipped("gateway");
    };
    probe_gateway_ip(ip).await
}

fn counters(text: &str) -> Option<(u64, u64)> {
    let mut lines = text.lines().filter_map(|l| l.strip_prefix("Tcp:"));
    let keys = lines.next()?.split_whitespace().collect::<Vec<_>>();
    let values = lines.next()?.split_whitespace().collect::<Vec<_>>();
    if lines.next().is_some() || keys.len() != values.len() {
        return None;
    }
    let read = |name| {
        values
            .get(keys.iter().position(|k| *k == name)?)
            .and_then(|v| v.parse().ok())
    };
    Some((read("OutSegs")?, read("RetransSegs")?))
}
async fn host_counters() -> Option<(u64, u64)> {
    counters(&tokio::fs::read_to_string("/proc/net/snmp").await.ok()?)
}
fn delta(before: Option<(u64, u64)>, after: Option<(u64, u64)>) -> Option<(i64, i64)> {
    let (a, b) = before?;
    let (c, d) = after?;
    Some((
        i64::try_from(c.checked_sub(a)?).ok()?,
        i64::try_from(d.checked_sub(b)?).ok()?,
    ))
}

pub(super) async fn measure(route: &ProxyRoute) -> Vec<Sample> {
    let before = host_counters().await;
    let start = Instant::now();
    let network = async {
        let Some(client) = client(route) else {
            let mut result = DESTINATIONS.iter().map(|(layer, _)| skipped(layer)).collect::<Vec<_>>();
            result.push(skipped("doh"));
            return result;
        };
        let mut result = Vec::with_capacity(6);
        for batch in DESTINATIONS.chunks(2) {
            let a = https(&client, batch[0].0, batch[0].1);
            if let Some(b) = batch.get(1) {
                let (a, b) = tokio::join!(a, https(&client, b.0, b.1));
                result.extend([a, b]);
            } else {
                result.push(a.await);
            }
        }
        result.push(doh(&client).await);
        result
    };
    let (mut samples, dns, gw) = tokio::join!(network, destination_dns(), gateway());
    samples.extend([dns, gw]);
    let mut tcp = skipped("tcp_retransmissions");
    if let Some((out, retrans)) = delta(before, host_counters().await) {
        tcp = sample("tcp_retransmissions", "ok", start);
        tcp.out_segments = Some(out);
        tcp.retransmitted_segments = Some(retrans);
    }
    samples.push(tcp);
    samples
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_proxy_rejects_authorities_the_matcher_would_silently_drop() {
        // URL's non-special host parser permits characters HTTP URI rejects.
        // No network call is needed to reproduce the matcher discrepancy.
        let route = ProxyRoute::parse(r#"socks5://bad"host:1080"#).unwrap();
        let candidate = r#"socks5h://bad"host:1080"#;
        assert!(reqwest::Proxy::all(candidate).is_ok());
        let matcher = hyper_util::client::proxy::matcher::Matcher::builder()
            .all(candidate)
            .build();
        assert!(matcher.intercept(&DESTINATIONS[0].1.parse().unwrap()).is_none());
        assert!(client(&route).is_none());
        for raw in [
            "socks5://127.0.0.1:2080",
            "socks5://[::1]:2080",
            "socks5://user:pass@example.test:1080",
            "socks5://fixture%40user:pass%25word@127.0.0.1:2080",
        ] {
            assert!(client(&ProxyRoute::parse(raw).unwrap()).is_some());
        }
    }

    #[test]
    fn dns_response_requires_matching_question_and_answer_and_is_bounded() {
        let good=br#"{"Status":0,"TC":false,"Question":[{"name":"api.telegram.org.","type":1}],"Answer":[{"name":"api.telegram.org.","type":1,"data":"149.154.167.51"}]}"#;
        assert_eq!(dns_answers(good), Some(1));
        for (old, new) in [
            ("\"Status\":0", "\"Status\":3"),
            ("\"TC\":false", "\"TC\":true"),
            ("api.telegram.org.", "wrong.example."),
            ("149.154.167.51", "::1"),
        ] {
            assert_eq!(
                dns_answers(String::from_utf8_lossy(good).replace(old, new).as_bytes()),
                None
            );
        }
        assert_eq!(dns_answers(&vec![0; MAX_DNS_BODY + 1]), None);
    }
    #[test]
    fn host_observations_reject_bad_routes_and_counter_resets() {
        let routes = "eth0 00000000 0101A8C0 0003 0 0 20 00000000\neth1 00000000 0100000A 0003 0 0 5 00000000\nlo 00000000 0100007F 0003 0 0 1 00000000";
        assert_eq!(default_gateway(routes), Some(Ipv4Addr::new(10, 0, 0, 1)));
        assert_eq!(default_gateway("garbage"), None);
        assert_eq!(counters("Tcp: OutSegs RetransSegs\nTcp: 50 2\n"), Some((50, 2)));
        assert_eq!(counters("Tcp: OutSegs RetransSegs\nTcp: 50 -2\n"), None);
        assert_eq!(delta(Some((40, 1)), Some((50, 2))), Some((10, 1)));
        assert_eq!(delta(Some((50, 2)), Some((40, 1))), None);
    }
    #[tokio::test]
    async fn https_uses_fixed_remote_hostname_and_no_direct_fallback() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr().unwrap())).unwrap();
        let client = client(&route).unwrap();
        let (s, ()) = tokio::join!(https(&client, DESTINATIONS[0].0, DESTINATIONS[0].1), async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut head = [0; 2];
            sock.read_exact(&mut head).await.unwrap();
            assert_eq!(head[0], 5);
            let mut methods = vec![0; head[1] as usize];
            sock.read_exact(&mut methods).await.unwrap();
            assert!(methods.contains(&0));
            sock.write_all(&[5, 0]).await.unwrap();
            let mut header = [0; 5];
            sock.read_exact(&mut header).await.unwrap();
            assert_eq!(&header[..4], &[5, 1, 0, 3]);
            let mut domain = vec![0; header[4] as usize];
            sock.read_exact(&mut domain).await.unwrap();
            assert_eq!(domain, b"api.telegram.org");
            assert_eq!(sock.read_u16().await.unwrap(), 443);
            sock.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
        });
        assert_eq!(s.outcome, "failed");
        assert_eq!(s.http_status, None);
    }
}

#[cfg(test)]
mod tls_tests;

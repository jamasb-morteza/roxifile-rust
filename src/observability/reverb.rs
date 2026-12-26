//! Reverb broadcaster TCP reachability probe without secret exposure (`ROXI-19A.11`).
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

pub async fn probe_reverb_endpoint(host: &str, port: u16) -> (bool, Option<u64>) {
    let clean_host = host.trim();
    if clean_host.is_empty() || port == 0 {
        return (false, None);
    }
    let addr = format!("{clean_host}:{port}");
    let start = Instant::now();
    match laravel::task::timeout(Duration::from_millis(500), TcpStream::connect(&addr)).await {
        Ok(Ok(_stream)) => {
            let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            (true, Some(ms))
        }
        _ => (false, None),
    }
}

pub async fn probe_reverb_health() -> (bool, bool, Option<u64>) {
    let conn = std::env::var("BROADCAST_CONNECTION").unwrap_or_default();
    let host = std::env::var("REVERB_HOST").unwrap_or_default();
    if !conn.trim().eq_ignore_ascii_case("reverb") || host.trim().is_empty() {
        return (false, false, None);
    }
    let scheme = std::env::var("REVERB_SCHEME").unwrap_or_default();
    let default_port = if scheme.trim().eq_ignore_ascii_case("https") {
        443
    } else {
        8080
    };
    let port = std::env::var("REVERB_PORT")
        .ok()
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .filter(|p| *p > 0)
        .unwrap_or(default_port);

    let (ok, latency) = probe_reverb_endpoint(&host, port).await;
    (true, ok, latency)
}

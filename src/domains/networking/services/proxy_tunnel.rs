//! Only establish a proxy tunnel. Never read or replay Telegram payloads here.
use super::proxy::{HttpConnectOutcome, ProxyRoute, http_connect_tunnel};
use std::{net::IpAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{Instant, timeout},
};

const CONNECT_BUDGET: Duration = Duration::from_secs(12);
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);

impl ProxyRoute {
    pub(crate) async fn open_tunnel(&self, host: &str, port: u16) -> Option<(TcpStream, Option<i64>)> {
        if port == 0 || host.is_empty() || host.bytes().any(|c| c.is_ascii_control() || c.is_ascii_whitespace()) {
            return None;
        }
        let deadline = Instant::now() + CONNECT_BUDGET;
        let profiles = self.endpoints().count();
        for (position, (proxy, id)) in self.endpoints().enumerate() {
            // Give each profile a share of the remaining budget. Immediate failures
            // leave the time available to slower profiles later in the order.
            let now = Instant::now();
            let profile_deadline = now + deadline.checked_duration_since(now)? / (profiles - position) as u32;
            for attempt in 1..=self.attempts() {
                let Some(remaining) = profile_deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                let attempts_left = u32::from(self.attempts() - attempt + 1);
                // A high retry setting must still leave enough time for a first handshake.
                let mut budget = remaining / attempts_left;
                if attempt == 1 {
                    budget = budget.max((remaining * 3 / 4).min(Duration::from_millis(1500)));
                }
                let budget = budget.min(ATTEMPT_TIMEOUT);
                if let Ok(Some(stream)) = timeout(budget, dial(proxy, host, port)).await {
                    if position != 0 {
                        tracing::info!(position, attempt, "Connected through a fallback proxy");
                    }
                    return Some((stream, id));
                }
                if attempts_left > 1 {
                    let left = profile_deadline.saturating_duration_since(Instant::now());
                    tokio::time::sleep((left / (attempts_left * 4)).min(Duration::from_millis(75))).await;
                }
            }
        }
        None
    }
}

async fn dial(proxy: &url::Url, host: &str, port: u16) -> Option<TcpStream> {
    let address = (proxy.host_str()?.trim_matches(['[', ']']), proxy.port()?);
    let mut stream = TcpStream::connect(address).await.ok()?;
    stream.set_nodelay(true).ok()?;
    let connected = match proxy.scheme() {
        "socks5" => negotiate(&mut stream, proxy).await.ok()? && tunnel(&mut stream, host, port).await.ok()?,
        "http" => matches!(
            http_connect_tunnel(&mut stream, proxy, host, port).await,
            Ok(HttpConnectOutcome::Connected)
        ),
        _ => false,
    };
    connected.then_some(stream)
}

pub(crate) async fn negotiate(stream: &mut TcpStream, url: &url::Url) -> std::io::Result<bool> {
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

pub(crate) async fn tunnel(stream: &mut TcpStream, host: &str, port: u16) -> std::io::Result<bool> {
    let mut request = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend_from_slice(&ip.octets());
        }
        Err(_) if (1..=255).contains(&host.len()) => {
            request.extend_from_slice(&[3, host.len() as u8]);
            request.extend_from_slice(host.as_bytes());
        }
        _ => return Ok(false),
    }
    request.extend_from_slice(&port.to_be_bytes());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::networking::services::http_connect_bridge::HttpConnectBridge;
    use tokio::net::TcpListener;
    use tokio_socks::tcp::Socks5Stream;

    async fn listener() -> TcpListener {
        TcpListener::bind("127.0.0.1:0").await.unwrap()
    }

    fn route(listener: &TcpListener, scheme: &str) -> ProxyRoute {
        ProxyRoute::parse(&format!("{scheme}://{}", listener.local_addr().unwrap())).unwrap()
    }

    async fn connect(
        bridge: &HttpConnectBridge,
        target: &TcpListener,
    ) -> Result<Socks5Stream<TcpStream>, tokio_socks::Error> {
        let url = url::Url::parse(&bridge.socks5_url()).unwrap();
        Socks5Stream::connect_with_password(
            ("127.0.0.1", url.port().unwrap()),
            target.local_addr().unwrap(),
            url.username(),
            url.password().unwrap(),
        )
        .await
    }

    #[tokio::test]
    async fn three_socks_failures_then_one_http_tunnel_without_replaying_payload() {
        let primary = listener().await;
        let backup = listener().await;
        let unused = listener().await;
        let target = listener().await;
        let policy = route(&primary, "socks5").with_fallbacks(vec![route(&backup, "http"), route(&unused, "http")], 3);
        let bridge = HttpConnectBridge::start(&policy).await.unwrap();
        let check = async {
            let upstream = async {
                for _ in 0..3 {
                    let (mut socket, _) = primary.accept().await.unwrap();
                    let mut greeting = [0; 3];
                    socket.read_exact(&mut greeting).await.unwrap();
                    assert_eq!(greeting, [5, 1, 0]);
                    socket.write_all(&[5, 255]).await.unwrap();
                }
                let (mut socket, _) = backup.accept().await.unwrap();
                let destination = target.local_addr().unwrap();
                let expected = format!("CONNECT {destination} HTTP/1.1\r\nHost: {destination}\r\n\r\n");
                let mut request = vec![0; expected.len()];
                socket.read_exact(&mut request).await.unwrap();
                assert_eq!(request, expected.as_bytes());
                socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
                let mut payload = [0; 4];
                socket.read_exact(&mut payload).await.unwrap();
                assert_eq!(&payload, b"once");
                // A failure after dispatch must reach the caller, with no second tunnel.
                drop(socket);
            };
            let client = async {
                let mut client = connect(&bridge, &target).await.unwrap();
                client.write_all(b"once").await.unwrap();
                assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
            };
            tokio::join!(upstream, client);
        };
        timeout(Duration::from_secs(3), check).await.unwrap();
        for endpoint in [&primary, &backup, &unused, &target] {
            assert!(timeout(Duration::from_millis(30), endpoint.accept()).await.is_err());
        }
    }

    #[tokio::test]
    async fn exhausted_list_stops_at_configured_attempt_limit_without_dialing_directly() {
        let primary = listener().await;
        let backup = listener().await;
        let target = listener().await;
        let policy = route(&primary, "http").with_fallbacks(vec![route(&backup, "socks5")], 2);
        let bridge = HttpConnectBridge::start(&policy).await.unwrap();
        let reject = async {
            for endpoint in [&primary, &backup] {
                for _ in 0..2 {
                    let (socket, _) = endpoint.accept().await.unwrap();
                    drop(socket);
                }
            }
        };
        timeout(Duration::from_secs(3), async {
            let ((), result) = tokio::join!(reject, connect(&bridge, &target));
            assert!(result.is_err());
        })
        .await
        .unwrap();
        assert!(timeout(Duration::from_millis(40), target.accept()).await.is_err());
    }

    #[tokio::test]
    async fn high_attempt_count_still_allows_a_slow_first_handshake() {
        let primary = listener().await;
        let backups = listener().await;
        let policy = route(&primary, "http").with_fallbacks(vec![route(&backups, "http"); 9], 10);
        let server = async {
            let (mut socket, _) = primary.accept().await.unwrap();
            let mut req = [0; 256];
            assert_ne!(socket.read(&mut req).await.unwrap(), 0);
            tokio::time::sleep(Duration::from_millis(260)).await;
            socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
        };
        timeout(Duration::from_secs(2), async {
            let ((), tunnel) = tokio::join!(server, policy.open_tunnel("127.0.0.1", 443));
            assert!(tunnel.is_some());
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn stalled_http_proxy_cannot_consume_the_backup_connection_budget() {
        let primary = listener().await;
        let backup = listener().await;
        let target = listener().await;
        let policy = route(&primary, "http").with_fallbacks(vec![route(&backup, "socks5")], 1);
        let destination = target.local_addr().unwrap();
        let server = async {
            let (_stalled, _) = primary.accept().await.unwrap();
            let (mut socket, _) = backup.accept().await.unwrap();
            let mut hello = [0; 3];
            socket.read_exact(&mut hello).await.unwrap();
            assert_eq!(hello, [5, 1, 0]);
            socket.write_all(&[5, 0]).await.unwrap();
            let mut request = [0; 10];
            socket.read_exact(&mut request).await.unwrap();
            assert_eq!(&request[..8], &[5, 1, 0, 1, 127, 0, 0, 1]);
            assert_eq!(request[8..], destination.port().to_be_bytes());
            socket.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await.unwrap();
        };
        timeout(Duration::from_secs(7), async {
            let ((), tunnel) = tokio::join!(server, policy.open_tunnel("127.0.0.1", destination.port()));
            assert!(tunnel.is_some());
        })
        .await
        .unwrap();
    }
}

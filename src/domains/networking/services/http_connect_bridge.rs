//! Fail-closed local SOCKS5-to-HTTP-CONNECT loopback bridge so Grammers 0.12.0
//! (which only dials `socks5://` URLs directly) can tunnel exclusively through
//! an upstream HTTP/1.1 CONNECT proxy with optional Basic authentication.
use super::proxy::{HttpConnectOutcome, ProxyRoute, ProxyScheme, http_connect_tunnel};
use crate::domains::telegram::registry::SessionError;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, lookup_host},
    task::JoinHandle,
    time::timeout,
};

const BRIDGE_TIMEOUT: Duration = Duration::from_secs(15);

pub struct HttpConnectBridge {
    socks5_url: String,
    task: JoinHandle<()>,
}

impl HttpConnectBridge {
    pub async fn start(route: &ProxyRoute) -> laravel::Result<Self> {
        if route.scheme() != ProxyScheme::HttpConnect {
            return Err(SessionError::Unavailable.into());
        }
        let upstream_url = url::Url::parse(route.as_str()).map_err(|_| SessionError::Unavailable)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| SessionError::Unavailable)?;
        let local_addr = listener.local_addr().map_err(|_| SessionError::Unavailable)?;

        let mut token = [0u8; 24];
        SystemRandom::new()
            .fill(&mut token)
            .map_err(|_| SessionError::Unavailable)?;
        let username: String = token[..12].iter().map(|b| format!("{b:02x}")).collect();
        let password: String = token[12..].iter().map(|b| format!("{b:02x}")).collect();
        let socks5_url = format!("socks5://{username}:{password}@{local_addr}");

        let task = tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    break;
                };
                let user_expected = username.clone();
                let pass_expected = password.clone();
                let upstream = upstream_url.clone();
                tokio::spawn(async move {
                    let _ = handle_socks_client(client, &user_expected, &pass_expected, &upstream).await;
                });
            }
        });

        Ok(Self { socks5_url, task })
    }

    pub fn socks5_url(&self) -> String {
        self.socks5_url.clone()
    }
}

impl Drop for HttpConnectBridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_socks_client(
    mut client: TcpStream,
    expected_user: &str,
    expected_pass: &str,
    upstream_url: &url::Url,
) -> std::io::Result<()> {
    // 1. SOCKS5 greeting requiring RFC 1929 username/password auth (method 0x02).
    let mut header = [0u8; 2];
    timeout(BRIDGE_TIMEOUT, client.read_exact(&mut header)).await??;
    if header[0] != 5 || header[1] == 0 {
        return Ok(());
    }
    let mut methods = vec![0u8; usize::from(header[1])];
    timeout(BRIDGE_TIMEOUT, client.read_exact(&mut methods)).await??;
    if !methods.contains(&2) {
        let _ = client.write_all(&[5, 0xff]).await;
        return Ok(());
    }
    client.write_all(&[5, 2]).await?;

    // 2. Verify ephemeral per-bridge credentials (prevents unauthenticated local socket use).
    let auth_ver = timeout(BRIDGE_TIMEOUT, client.read_u8()).await??;
    if auth_ver != 1 {
        let _ = client.write_all(&[1, 1]).await;
        return Ok(());
    }
    let ulen = usize::from(timeout(BRIDGE_TIMEOUT, client.read_u8()).await??);
    let mut user = vec![0u8; ulen];
    timeout(BRIDGE_TIMEOUT, client.read_exact(&mut user)).await??;
    let plen = usize::from(timeout(BRIDGE_TIMEOUT, client.read_u8()).await??);
    let mut pass = vec![0u8; plen];
    timeout(BRIDGE_TIMEOUT, client.read_exact(&mut pass)).await??;

    if user != expected_user.as_bytes() || pass != expected_pass.as_bytes() {
        let _ = client.write_all(&[1, 1]).await;
        return Ok(());
    }
    client.write_all(&[1, 0]).await?;

    // 3. Parse SOCKS5 CONNECT command target.
    let mut req = [0u8; 4];
    timeout(BRIDGE_TIMEOUT, client.read_exact(&mut req)).await??;
    if req[0] != 5 || req[1] != 1 {
        let _ = client.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return Ok(());
    }
    let target_host = match req[3] {
        1 => {
            let mut ip = [0u8; 4];
            timeout(BRIDGE_TIMEOUT, client.read_exact(&mut ip)).await??;
            Ipv4Addr::from(ip).to_string()
        }
        4 => {
            let mut ip = [0u8; 16];
            timeout(BRIDGE_TIMEOUT, client.read_exact(&mut ip)).await??;
            Ipv6Addr::from(ip).to_string()
        }
        3 => {
            let dlen = usize::from(timeout(BRIDGE_TIMEOUT, client.read_u8()).await??);
            let mut domain = vec![0u8; dlen];
            timeout(BRIDGE_TIMEOUT, client.read_exact(&mut domain)).await??;
            String::from_utf8(domain).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad host"))?
        }
        _ => {
            let _ = client.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Ok(());
        }
    };
    let target_port = timeout(BRIDGE_TIMEOUT, client.read_u16()).await??;

    // 4. Dial upstream HTTP proxy strictly (zero direct fallback!) and issue CONNECT.
    let upstream_host = upstream_url
        .host_str()
        .unwrap_or("")
        .trim_matches(['[', ']'])
        .to_owned();
    let upstream_port = upstream_url.port().unwrap_or(0);
    let upstream_addr = match upstream_host.parse::<std::net::IpAddr>() {
        Ok(ip) => SocketAddr::new(ip, upstream_port),
        Err(_) => timeout(BRIDGE_TIMEOUT, lookup_host((upstream_host.as_str(), upstream_port)))
            .await??
            .next()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::AddrNotAvailable, "proxy dns failed"))?,
    };
    let mut upstream = match timeout(BRIDGE_TIMEOUT, TcpStream::connect(upstream_addr)).await {
        Ok(Ok(stream)) => stream,
        _ => {
            let _ = client.write_all(&[5, 1, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Ok(());
        }
    };

    match timeout(
        BRIDGE_TIMEOUT,
        http_connect_tunnel(&mut upstream, upstream_url, &target_host, target_port),
    )
    .await
    {
        Ok(Ok(HttpConnectOutcome::Connected)) => {
            client.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
            let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            Ok(())
        }
        _ => {
            let _ = client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            Ok(())
        }
    }
}

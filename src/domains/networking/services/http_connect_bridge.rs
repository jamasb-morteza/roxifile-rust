//! Authenticated loopback SOCKS5 bridge for Grammers. HTTP CONNECT and ordered
//! proxy lists share a single pre-dispatch tunnel negotiation per DC socket.
use super::{
    proxy::ProxyRoute,
    tunnel_activity::{ActivitySender, TunnelActivity},
};
use crate::domains::telegram::registry::SessionError;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    net::{Ipv4Addr, Ipv6Addr},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

const BRIDGE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Negotiation {
    attempted: AtomicBool,
    established: AtomicBool,
}

pub struct HttpConnectBridge {
    negotiation: Arc<Negotiation>,
    socks5_url: String,
    task: JoinHandle<()>,
}

impl HttpConnectBridge {
    pub async fn start(route: &ProxyRoute) -> laravel::Result<Self> {
        Self::start_observed(route, TunnelActivity::channel(false).0).await
    }

    pub(crate) async fn start_observed(route: &ProxyRoute, activity: ActivitySender) -> laravel::Result<Self> {
        let upstream = Arc::new(route.clone());
        let negotiation = Arc::new(Negotiation::default());
        let progress = negotiation.clone();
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

        TunnelActivity::use_proxy(&activity);
        let task = tokio::spawn(async move {
            let mut clients = JoinSet::new();
            loop {
                tokio::select! {
                    _ = clients.join_next(), if !clients.is_empty() => {},
                    incoming = listener.accept() => {
                        let Ok((client, _)) = incoming else {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue;
                        };
                        if clients.len() >= 64 {
                            drop(client);
                            continue;
                        }
                        let progress = progress.clone();
                        let activity = activity.clone();
                        let user_expected = username.clone();
                        let pass_expected = password.clone();
                        let upstream = upstream.clone();
                        clients.spawn(async move {
                            let _ = handle_socks_client(client, &user_expected, &pass_expected, &upstream, &activity, &progress).await;
                        });
                    }
                }
            }
        });

        Ok(Self {
            socks5_url,
            task,
            negotiation,
        })
    }

    pub fn attempted_without_tunnel(&self) -> bool {
        self.negotiation.attempted.load(Ordering::Acquire) && !self.negotiation.established.load(Ordering::Acquire)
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
    route: &ProxyRoute,
    activity: &ActivitySender,
    progress: &Negotiation,
) -> std::io::Result<()> {
    client.set_nodelay(true)?;
    let Some((host, port)) = timeout(BRIDGE_TIMEOUT, read_target(&mut client, expected_user, expected_pass)).await??
    else {
        return Ok(());
    };
    progress.attempted.store(true, Ordering::Release);
    // A cancelled Grammers request must not keep retrying upstream proxies.
    let mut byte = [0];
    let dial = route.open_tunnel(&host, port);
    tokio::pin!(dial);
    let opened = tokio::select! {
        result = &mut dial => result,
        ready = client.peek(&mut byte) => {
            if ready? == 0 { return Ok(()) }
            dial.await
        }
    };
    let Some((mut upstream, id)) = opened else {
        client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(());
    };
    progress.established.store(true, Ordering::Release);
    client.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
    let _active = TunnelActivity::opened(activity, id);
    // Grammers uses full-duplex streams. EOF from either peer ends this tunnel.
    let (mut from_client, mut to_client) = client.split();
    let (mut from_proxy, mut to_proxy) = upstream.split();
    tokio::select! {
        result = tokio::io::copy(&mut from_client, &mut to_proxy) => result?,
        result = tokio::io::copy(&mut from_proxy, &mut to_client) => result?,
    };
    Ok(())
}

async fn read_target(
    client: &mut TcpStream,
    expected_user: &str,
    expected_pass: &str,
) -> std::io::Result<Option<(String, u16)>> {
    // 1. SOCKS5 greeting requiring RFC 1929 username/password auth (method 0x02).
    let mut header = [0u8; 2];
    client.read_exact(&mut header).await?;
    if header[0] != 5 || header[1] == 0 {
        return Ok(None);
    }
    let mut methods = vec![0u8; usize::from(header[1])];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&2) {
        let _ = client.write_all(&[5, 0xff]).await;
        return Ok(None);
    }
    client.write_all(&[5, 2]).await?;

    // 2. Verify ephemeral per-bridge credentials (prevents unauthenticated local socket use).
    let auth_ver = client.read_u8().await?;
    if auth_ver != 1 {
        let _ = client.write_all(&[1, 1]).await;
        return Ok(None);
    }
    let ulen = usize::from(client.read_u8().await?);
    let mut user = vec![0u8; ulen];
    client.read_exact(&mut user).await?;
    let plen = usize::from(client.read_u8().await?);
    let mut pass = vec![0u8; plen];
    client.read_exact(&mut pass).await?;

    if user != expected_user.as_bytes() || pass != expected_pass.as_bytes() {
        let _ = client.write_all(&[1, 1]).await;
        return Ok(None);
    }
    client.write_all(&[1, 0]).await?;

    // 3. Parse SOCKS5 CONNECT command target.
    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 5 || req[1] != 1 {
        let _ = client.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return Ok(None);
    }
    let target_host = match req[3] {
        1 => {
            let mut ip = [0u8; 4];
            client.read_exact(&mut ip).await?;
            Ipv4Addr::from(ip).to_string()
        }
        4 => {
            let mut ip = [0u8; 16];
            client.read_exact(&mut ip).await?;
            Ipv6Addr::from(ip).to_string()
        }
        3 => {
            let dlen = usize::from(client.read_u8().await?);
            let mut domain = vec![0u8; dlen];
            client.read_exact(&mut domain).await?;
            String::from_utf8(domain).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad host"))?
        }
        _ => {
            let _ = client.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Ok(None);
        }
    };
    let target_port = client.read_u16().await?;

    Ok(Some((target_host, target_port)))
}

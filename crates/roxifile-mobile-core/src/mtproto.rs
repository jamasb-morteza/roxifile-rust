use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;
use url::Url;
use zeroize::Zeroize;

use crate::error::{MobileCoreError, MobileResult};

pub const MOBILE_DEVICE_MODEL: &str = "RoxiFile Mobile";
pub const MOBILE_SESSION_FORMAT: &str = "roxifile-mobile-session-v1";
const BRIDGE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileMtprotoMode {
    PersonalAccount,
    BotToken,
    PrivateChannel { peer_id: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileDisconnectOutcome {
    RemotelySignedOut,
    LocalOnlyUnconfirmed,
}

fn validate_keystore_alias(alias: &str) -> MobileResult<()> {
    let valid = !alias.is_empty()
        && alias.len() <= 128
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
    if !valid {
        return Err(MobileCoreError::InvalidInput(
            "Invalid keystore alias: allowed [A-Za-z0-9._:-], length 1..=128".to_owned(),
        ));
    }
    Ok(())
}

fn fill_random(dest: &mut [u8]) -> MobileResult<()> {
    getrandom::fill(dest).map_err(|err| MobileCoreError::Crypto(format!("random source failed: {err}")))
}

fn alias_filename(alias: &str) -> String {
    let digest = Sha256::digest(alias.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{hex}.session")
}

/// Abstract OS-private credential store (Android Keystore / iOS Keychain in production).
pub trait SessionKeystore: Send + Sync {
    fn load_blob(&self, alias: &str) -> MobileResult<Option<Vec<u8>>>;
    fn save_blob(&self, alias: &str, bytes: &[u8]) -> MobileResult<()>;
    fn delete_blob(&self, alias: &str) -> MobileResult<()>;
}

/// Ephemeral in-memory keystore for tests; zeroizes replaced and deleted blobs.
#[derive(Default)]
pub struct MemoryKeystore {
    entries: RwLock<HashMap<String, Vec<u8>>>,
}

impl MemoryKeystore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SessionKeystore for MemoryKeystore {
    fn load_blob(&self, alias: &str) -> MobileResult<Option<Vec<u8>>> {
        validate_keystore_alias(alias)?;
        let guard = self
            .entries
            .read()
            .map_err(|_| MobileCoreError::Storage("memory keystore poisoned".to_owned()))?;
        Ok(guard.get(alias).cloned())
    }

    fn save_blob(&self, alias: &str, bytes: &[u8]) -> MobileResult<()> {
        validate_keystore_alias(alias)?;
        let mut guard = self
            .entries
            .write()
            .map_err(|_| MobileCoreError::Storage("memory keystore poisoned".to_owned()))?;
        if let Some(mut old) = guard.insert(alias.to_owned(), bytes.to_vec()) {
            old.zeroize();
        }
        Ok(())
    }

    fn delete_blob(&self, alias: &str) -> MobileResult<()> {
        validate_keystore_alias(alias)?;
        let mut guard = self
            .entries
            .write()
            .map_err(|_| MobileCoreError::Storage("memory keystore poisoned".to_owned()))?;
        if let Some(mut old) = guard.remove(alias) {
            old.zeroize();
        }
        Ok(())
    }
}

/// Wrapping key held in OS Keystore / Keychain; zeroized on drop and redacted in Debug.
pub struct SessionSealKey([u8; 32]);

impl SessionSealKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn generate() -> MobileResult<Self> {
        let mut bytes = [0u8; 32];
        fill_random(&mut bytes)?;
        Ok(Self(bytes))
    }
}

impl fmt::Debug for SessionSealKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionSealKey([REDACTED])")
    }
}

impl Drop for SessionSealKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// AES-256-GCM sealed file keystore writing `0600` owner-only blobs atomically.
pub struct SealedFileKeystore {
    dir: PathBuf,
    seal_key: SessionSealKey,
}

impl SealedFileKeystore {
    pub fn open(dir: impl Into<PathBuf>, seal_key: SessionSealKey) -> MobileResult<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir, seal_key })
    }

    fn path_for(&self, alias: &str) -> MobileResult<PathBuf> {
        validate_keystore_alias(alias)?;
        Ok(self.dir.join(alias_filename(alias)))
    }

    fn aes_key(&self) -> MobileResult<LessSafeKey> {
        let unbound = UnboundKey::new(&AES_256_GCM, &self.seal_key.0)
            .map_err(|_| MobileCoreError::Crypto("Failed to initialize session seal key.".to_owned()))?;
        Ok(LessSafeKey::new(unbound))
    }
}

impl SessionKeystore for SealedFileKeystore {
    fn load_blob(&self, alias: &str) -> MobileResult<Option<Vec<u8>>> {
        let path = self.path_for(alias)?;
        if !path.is_file() {
            return Ok(None);
        }
        let sealed = fs::read(&path)?;
        if sealed.len() < 12 + 16 {
            return Err(MobileCoreError::Crypto("Sealed session blob is truncated.".to_owned()));
        }
        let iv: [u8; 12] = sealed[..12].try_into().expect("slice len 12");
        let mut buf = sealed[12..].to_vec();
        let aad = format!("roxifile:mobile-session-seal:1:{alias}");
        let key = self.aes_key()?;
        let plaintext = key
            .open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(aad.as_bytes()), &mut buf)
            .map_err(|_| MobileCoreError::Crypto("Sealed session authentication failed.".to_owned()))?
            .to_vec();
        buf.zeroize();
        Ok(Some(plaintext))
    }

    fn save_blob(&self, alias: &str, bytes: &[u8]) -> MobileResult<()> {
        let dest = self.path_for(alias)?;
        let mut iv = [0u8; 12];
        fill_random(&mut iv)?;
        let mut buf = bytes.to_vec();
        let aad = format!("roxifile:mobile-session-seal:1:{alias}");
        let key = self.aes_key()?;
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::from(aad.as_bytes()), &mut buf)
            .map_err(|_| MobileCoreError::Crypto("Failed to seal session blob.".to_owned()))?;

        let mut rand_suffix = [0u8; 8];
        fill_random(&mut rand_suffix)?;
        let suffix: String = rand_suffix.iter().map(|b| format!("{b:02x}")).collect();
        let tmp_path = self.dir.join(format!(".tmp-{suffix}.session"));

        let mut file = File::create(&tmp_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        let write_res = (|| -> MobileResult<()> {
            file.write_all(&iv)?;
            file.write_all(&buf)?;
            file.sync_all()?;
            Ok(())
        })();
        buf.zeroize();
        drop(file);
        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = fs::rename(&tmp_path, &dest) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    fn delete_blob(&self, alias: &str) -> MobileResult<()> {
        let path = self.path_for(alias)?;
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum MobileProxyRoute {
    DirectOrSystemVpn,
    Socks5 {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<String>,
    },
    HttpConnect {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<String>,
    },
}

impl fmt::Debug for MobileProxyRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DirectOrSystemVpn => f.write_str("DirectOrSystemVpn"),
            Self::Socks5 {
                host,
                port,
                username,
                password,
            } => f
                .debug_struct("Socks5")
                .field("host", host)
                .field("port", port)
                .field("has_username", &username.is_some())
                .field("password", &password.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::HttpConnect {
                host,
                port,
                username,
                password,
            } => f
                .debug_struct("HttpConnect")
                .field("host", host)
                .field("port", port)
                .field("has_username", &username.is_some())
                .field("password", &password.as_ref().map(|_| "[REDACTED]"))
                .finish(),
        }
    }
}

fn percent_encode_userinfo(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl MobileProxyRoute {
    pub fn parse(raw: &str) -> MobileResult<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
            || trimmed.eq_ignore_ascii_case("direct")
        {
            return Err(MobileCoreError::InvalidInput(
                "Invalid proxy URL: use socks5://, socks5h://, or http:// with host and port.".to_owned(),
            ));
        }
        let parsed =
            Url::parse(trimmed).map_err(|_| MobileCoreError::InvalidInput("Malformed proxy URL.".to_owned()))?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        let host = parsed
            .host_str()
            .filter(|h| !h.is_empty())
            .ok_or_else(|| MobileCoreError::InvalidInput("Proxy URL missing host.".to_owned()))?
            .to_owned();
        let port = parsed
            .port()
            .filter(|p| *p > 0)
            .ok_or_else(|| MobileCoreError::InvalidInput("Proxy URL missing port.".to_owned()))?;
        let username = if parsed.username().is_empty() {
            None
        } else {
            Some(parsed.username().to_owned())
        };
        let password = parsed.password().map(ToOwned::to_owned);
        match scheme.as_str() {
            "socks5" | "socks5h" => Ok(Self::Socks5 {
                host,
                port,
                username,
                password,
            }),
            "http" => Ok(Self::HttpConnect {
                host,
                port,
                username,
                password,
            }),
            _ => Err(MobileCoreError::InvalidInput(
                "Unsupported proxy scheme; allowed: socks5, socks5h, http.".to_owned(),
            )),
        }
    }

    pub fn to_socks5_url(&self) -> Option<String> {
        match self {
            Self::Socks5 {
                host,
                port,
                username,
                password,
            } => {
                let auth = match (username, password) {
                    (Some(u), Some(p)) => {
                        format!("{}:{}@", percent_encode_userinfo(u), percent_encode_userinfo(p))
                    }
                    (Some(u), None) => format!("{}@", percent_encode_userinfo(u)),
                    _ => String::new(),
                };
                let formatted_host = if host.contains(':') && !host.starts_with('[') {
                    format!("[{host}]")
                } else {
                    host.clone()
                };
                Some(format!("socks5://{auth}{formatted_host}:{port}"))
            }
            Self::DirectOrSystemVpn | Self::HttpConnect { .. } => None,
        }
    }
}

/// Loopback no-auth SOCKS5 bridge translating Telegram MTProto sockets onto HTTP CONNECT proxies.
pub struct LocalHttpConnectBridge {
    local_addr: SocketAddr,
    task: JoinHandle<()>,
}

impl LocalHttpConnectBridge {
    pub async fn start(route: &MobileProxyRoute) -> MobileResult<Self> {
        let (proxy_host, proxy_port, username, password) = match route {
            MobileProxyRoute::HttpConnect {
                host,
                port,
                username,
                password,
            } => (host.clone(), *port, username.clone(), password.clone()),
            _ => {
                return Err(MobileCoreError::InvalidInput(
                    "LocalHttpConnectBridge requires an HttpConnect route.".to_owned(),
                ));
            }
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let local_addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            let mut clients = JoinSet::new();
            loop {
                tokio::select! {
                    _ = clients.join_next(), if !clients.is_empty() => {},
                    incoming = listener.accept() => {
                        let Ok((client, _)) = incoming else {
                            tokio::time::sleep(Duration::from_millis(50)).await;
                            continue;
                        };
                        if clients.len() >= 32 {
                            drop(client);
                            continue;
                        }
                        let host = proxy_host.clone();
                        let user = username.clone();
                        let pass = password.clone();
                        clients.spawn(async move {
                            let _ = bridge_socks5_to_http_connect(
                                client,
                                &host,
                                proxy_port,
                                user.as_deref(),
                                pass.as_deref(),
                            ).await;
                        });
                    }
                }
            }
        });
        Ok(Self { local_addr, task })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn socks5_url(&self) -> String {
        format!("socks5://{}", self.local_addr)
    }
}

impl Drop for LocalHttpConnectBridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_socks5_connect_target(client: &mut TcpStream) -> std::io::Result<(String, u16)> {
    let mut greeting = [0u8; 2];
    client.read_exact(&mut greeting).await?;
    if greeting[0] != 0x05 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not SOCKS5"));
    }
    let mut methods = vec![0u8; greeting[1] as usize];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        client.write_all(&[0x05, 0xff]).await?;
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "no-auth required",
        ));
    }
    client.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        client.write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "only CONNECT supported",
        ));
    }
    let host = match req[3] {
        0x01 => {
            let mut addr = [0u8; 4];
            client.read_exact(&mut addr).await?;
            Ipv4Addr::from(addr).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut name = vec![0u8; len[0] as usize];
            client.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "bad host"))?
        }
        0x04 => {
            let mut addr = [0u8; 16];
            client.read_exact(&mut addr).await?;
            format!("[{}]", Ipv6Addr::from(addr))
        }
        _ => {
            client.write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "unsupported atyp"));
        }
    };
    let mut port_buf = [0u8; 2];
    client.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);
    Ok((host, port))
}

async fn bridge_socks5_to_http_connect(
    mut client: TcpStream,
    proxy_host: &str,
    proxy_port: u16,
    username: Option<&str>,
    password: Option<&str>,
) -> std::io::Result<()> {
    client.set_nodelay(true)?;
    let (target_host, target_port) = timeout(BRIDGE_TIMEOUT, read_socks5_connect_target(&mut client)).await??;
    let dial_host = proxy_host.trim_matches(['[', ']']);
    let mut upstream = match timeout(BRIDGE_TIMEOUT, TcpStream::connect((dial_host, proxy_port))).await {
        Ok(Ok(stream)) => stream,
        _ => {
            let _ = client.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
            return Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionRefused,
                "upstream proxy unreachable",
            ));
        }
    };
    upstream.set_nodelay(true)?;

    let mut req = format!("CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n");
    if let Some(u) = username {
        let creds = format!("{u}:{}", password.unwrap_or(""));
        req.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            STANDARD.encode(creds.as_bytes())
        ));
    }
    req.push_str("\r\n");

    timeout(BRIDGE_TIMEOUT, async {
        upstream.write_all(req.as_bytes()).await?;
        let mut resp = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        while !resp.ends_with(b"\r\n\r\n") {
            if resp.len() >= 8192 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "proxy response too large",
                ));
            }
            if upstream.read_exact(&mut byte).await.is_err() {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "proxy closed"));
            }
            resp.push(byte[0]);
        }
        let header_text = String::from_utf8_lossy(&resp);
        let status_line = header_text.lines().next().unwrap_or("");
        let mut parts = status_line.split_whitespace();
        let _proto = parts.next();
        let code = parts.next();
        if code != Some("200") {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("upstream proxy rejected CONNECT: {status_line}"),
            ));
        }
        Ok(())
    })
    .await??;

    client.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
    let _ = copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(())
}

#[cfg(feature = "mtproto")]
mod live {
    use std::sync::{Arc, RwLock};

    use grammers_client::client::{LoginToken, PasswordToken};
    use grammers_client::sender::{ConnectionParams, NoRetries};
    use grammers_client::session::types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
    use grammers_client::session::{BoxFuture, Session, SessionData};
    use grammers_client::{Client, SenderPool};
    use serde::{Deserialize, Serialize};
    use tokio::sync::Mutex;
    use tokio::task::JoinHandle;
    use zeroize::Zeroize;

    use super::{
        LocalHttpConnectBridge, MOBILE_DEVICE_MODEL, MOBILE_SESSION_FORMAT, MobileDisconnectOutcome, MobileProxyRoute,
        SessionKeystore, validate_keystore_alias,
    };
    use crate::error::{MobileCoreError, MobileResult};

    #[derive(Clone, Serialize, Deserialize)]
    pub struct MobileSessionSnapshot {
        pub format: String,
        pub device_model: String,
        pub home_dc: i32,
        pub dcs: Vec<DcOption>,
        pub peers: Vec<PeerInfo>,
        pub updates: UpdatesState,
    }

    impl Default for MobileSessionSnapshot {
        fn default() -> Self {
            let data = SessionData::default();
            Self {
                format: MOBILE_SESSION_FORMAT.to_owned(),
                device_model: MOBILE_DEVICE_MODEL.to_owned(),
                home_dc: data.home_dc,
                dcs: data.dc_options.into_values().collect(),
                peers: Vec::new(),
                updates: data.updates_state,
            }
        }
    }

    /// Device-local Grammers 0.12 session persisted strictly through [`SessionKeystore`].
    /// Refuses web or foreign snapshots to prevent `AUTH_KEY_DUPLICATED` invalidation.
    pub struct MobileSession {
        alias: String,
        keystore: Arc<dyn SessionKeystore>,
        data: RwLock<MobileSessionSnapshot>,
        writes: Mutex<()>,
    }

    impl MobileSession {
        pub fn open(alias: impl Into<String>, keystore: Arc<dyn SessionKeystore>) -> MobileResult<Self> {
            let alias = alias.into();
            validate_keystore_alias(&alias)?;
            let snapshot = if let Some(mut raw) = keystore.load_blob(&alias)? {
                let parsed: MobileSessionSnapshot = serde_json::from_slice(&raw).map_err(|_| {
                    raw.zeroize();
                    MobileCoreError::Crypto("Corrupt mobile Telegram session snapshot.".to_owned())
                })?;
                raw.zeroize();
                if parsed.format != MOBILE_SESSION_FORMAT {
                    return Err(MobileCoreError::Crypto(
                        "Rejected foreign session format; mobile requires an independent session.".to_owned(),
                    ));
                }
                if parsed.device_model != MOBILE_DEVICE_MODEL {
                    return Err(MobileCoreError::Crypto(format!(
                        "Rejected non-mobile session device_model '{}' to prevent AUTH_KEY_DUPLICATED.",
                        parsed.device_model
                    )));
                }
                if parsed.home_dc <= 0
                    || !parsed.dcs.iter().any(|d| d.id == parsed.home_dc)
                    || parsed.dcs.len() > 64
                    || parsed.peers.len() > 16_384
                    || parsed.updates.channels.len() > 16_384
                {
                    return Err(MobileCoreError::Crypto(
                        "Corrupt mobile Telegram session DC/peer bounds.".to_owned(),
                    ));
                }
                parsed
            } else {
                MobileSessionSnapshot::default()
            };
            Ok(Self {
                alias,
                keystore,
                data: RwLock::new(snapshot),
                writes: Mutex::new(()),
            })
        }

        pub fn alias(&self) -> &str {
            &self.alias
        }

        pub fn wipe_local_keystore(&self) -> MobileResult<()> {
            self.keystore.delete_blob(&self.alias)?;
            if let Ok(mut guard) = self.data.write() {
                *guard = MobileSessionSnapshot::default();
            }
            Ok(())
        }

        async fn mutate_if_changed(
            &self,
            apply: impl FnOnce(&mut MobileSessionSnapshot) -> bool + Send,
        ) -> Result<(), MobileCoreError> {
            let _guard = self.writes.lock().await;
            let mut next = self
                .data
                .read()
                .map_err(|_| MobileCoreError::Storage("mobile session poisoned".to_owned()))?
                .clone();
            if !apply(&mut next) {
                return Ok(());
            }
            next.format = MOBILE_SESSION_FORMAT.to_owned();
            next.device_model = MOBILE_DEVICE_MODEL.to_owned();
            let mut encoded = serde_json::to_vec(&next)?;
            let saved = self.keystore.save_blob(&self.alias, &encoded);
            encoded.zeroize();
            saved?;
            let mut guard = self
                .data
                .write()
                .map_err(|_| MobileCoreError::Storage("mobile session poisoned".to_owned()))?;
            *guard = next;
            Ok(())
        }

        async fn mutate(&self, apply: impl FnOnce(&mut MobileSessionSnapshot) + Send) -> Result<(), MobileCoreError> {
            self.mutate_if_changed(move |s| {
                apply(s);
                true
            })
            .await
        }
    }

    impl Session for MobileSession {
        type Error = MobileCoreError;

        fn home_dc_id(&self) -> Result<i32, Self::Error> {
            let guard = self
                .data
                .read()
                .map_err(|_| MobileCoreError::Storage("mobile session poisoned".to_owned()))?;
            Ok(guard.home_dc)
        }

        fn dc_option(&self, id: i32) -> Result<Option<DcOption>, Self::Error> {
            let guard = self
                .data
                .read()
                .map_err(|_| MobileCoreError::Storage("mobile session poisoned".to_owned()))?;
            Ok(guard.dcs.iter().find(|d| d.id == id).cloned())
        }

        fn set_home_dc_id(&self, id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
            Box::pin(async move { self.mutate(move |s| s.home_dc = id).await })
        }

        fn set_dc_option(&self, option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
            let option = option.clone();
            Box::pin(async move {
                self.mutate(move |s| {
                    s.dcs.retain(|d| d.id != option.id);
                    s.dcs.push(option);
                })
                .await
            })
        }

        fn peer(&self, id: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
            Box::pin(async move {
                let guard = self
                    .data
                    .read()
                    .map_err(|_| MobileCoreError::Storage("mobile session poisoned".to_owned()))?;
                Ok(guard
                    .peers
                    .iter()
                    .find(|p| {
                        p.id() == id
                            || (id == PeerId::self_user()
                                && matches!(
                                    p,
                                    PeerInfo::User {
                                        is_self: Some(true),
                                        ..
                                    }
                                ))
                    })
                    .cloned())
            })
        }

        fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
            self.cache_peers(vec![peer])
        }

        fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), Self::Error>> {
            Box::pin(async move {
                if peers.is_empty() {
                    return Ok(());
                }
                self.mutate_if_changed(move |s| {
                    let mut by_id: std::collections::HashMap<_, _> = s
                        .peers
                        .iter()
                        .enumerate()
                        .map(|(index, peer)| (peer.id(), index))
                        .collect();
                    let mut changed = false;
                    for peer in peers {
                        let index = *by_id.entry(peer.id()).or_insert(s.peers.len());
                        if let Some(old) = s.peers.get_mut(index) {
                            let before = old.clone();
                            old.extend_info(&peer);
                            changed |= *old != before;
                        } else {
                            s.peers.push(peer);
                            changed = true;
                        }
                    }
                    changed
                })
                .await
            })
        }

        fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
            Box::pin(async move {
                let guard = self
                    .data
                    .read()
                    .map_err(|_| MobileCoreError::Storage("mobile session poisoned".to_owned()))?;
                Ok(guard.updates.clone())
            })
        }

        fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
            Box::pin(async move {
                self.mutate(move |s| match update {
                    UpdateState::All(value) => s.updates = value,
                    UpdateState::Primary { pts, date, seq } => {
                        s.updates.pts = pts;
                        s.updates.date = date;
                        s.updates.seq = seq;
                    }
                    UpdateState::Secondary { qts } => s.updates.qts = qts,
                    UpdateState::Channel { id, pts } => {
                        s.updates.channels.retain(|c| c.id != id);
                        s.updates.channels.push(ChannelState { id, pts });
                    }
                })
                .await
            })
        }
    }

    pub fn connection_params(proxy_url: Option<String>) -> ConnectionParams {
        ConnectionParams {
            device_model: MOBILE_DEVICE_MODEL.to_owned(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            proxy_url,
            retry_policy: Box::new(NoRetries),
            ..Default::default()
        }
    }

    pub struct MobileMtprotoClient {
        client: Client,
        session: Arc<MobileSession>,
        runner: JoinHandle<()>,
        _http_bridge: Option<LocalHttpConnectBridge>,
    }

    impl MobileMtprotoClient {
        pub async fn connect(api_id: i32, session: Arc<MobileSession>, proxy: MobileProxyRoute) -> MobileResult<Self> {
            let (proxy_url, http_bridge) = match &proxy {
                MobileProxyRoute::DirectOrSystemVpn => (None, None),
                MobileProxyRoute::Socks5 { .. } => (proxy.to_socks5_url(), None),
                MobileProxyRoute::HttpConnect { .. } => {
                    let bridge = LocalHttpConnectBridge::start(&proxy).await?;
                    (Some(bridge.socks5_url()), Some(bridge))
                }
            };
            let pool = SenderPool::with_configuration(session.clone(), api_id, connection_params(proxy_url));
            let client = Client::new(pool.handle);
            let runner = tokio::spawn(async move {
                pool.runner.run().await;
            });
            drop(pool.updates);
            Ok(Self {
                client,
                session,
                runner,
                _http_bridge: http_bridge,
            })
        }

        pub fn inner(&self) -> &Client {
            &self.client
        }

        pub async fn is_authorized(&self) -> MobileResult<bool> {
            self.client
                .is_authorized()
                .await
                .map_err(|err| MobileCoreError::Storage(format!("mtproto authorization check failed: {err}")))
        }

        pub async fn request_login_code(&self, phone: &str, api_hash: &str) -> MobileResult<LoginToken> {
            self.client
                .request_login_code(phone, api_hash)
                .await
                .map_err(|err| MobileCoreError::Storage(format!("request_login_code failed: {err}")))
        }

        pub async fn sign_in(&self, token: &LoginToken, code: &str) -> MobileResult<()> {
            self.client
                .sign_in(token, code)
                .await
                .map(|_| ())
                .map_err(|err| MobileCoreError::Storage(format!("sign_in failed: {err}")))
        }

        pub async fn check_password(&self, token: PasswordToken, password: &str) -> MobileResult<()> {
            self.client
                .check_password(token, password)
                .await
                .map(|_| ())
                .map_err(|err| MobileCoreError::Storage(format!("check_password failed: {err}")))
        }

        pub async fn bot_sign_in(&self, token: &str, api_hash: &str) -> MobileResult<()> {
            self.client
                .bot_sign_in(token, api_hash)
                .await
                .map(|_| ())
                .map_err(|err| MobileCoreError::Storage(format!("bot_sign_in failed: {err}")))
        }

        /// Attempts remote logout, then always stops the sender and wipes the local keystore snapshot.
        pub async fn sign_out(self) -> MobileResult<MobileDisconnectOutcome> {
            let remote_ok = self.client.sign_out().await.is_ok();
            self.runner.abort();
            let _ = self.runner.await;
            self.session.wipe_local_keystore()?;
            Ok(if remote_ok {
                MobileDisconnectOutcome::RemotelySignedOut
            } else {
                MobileDisconnectOutcome::LocalOnlyUnconfirmed
            })
        }

        pub fn disconnect(self) {
            self.runner.abort();
        }
    }
}

#[cfg(feature = "mtproto")]
pub use live::{MobileMtprotoClient, MobileSession, MobileSessionSnapshot, connection_params};

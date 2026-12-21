//! Owner-only SOCKS5 and HTTP CONNECT proxy configuration.
//! Never include raw URLs or credentials in diagnostics or HTTP responses.
use crate::domains::telegram::registry::SessionError;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustix::fs::{self, Mode, OFlags};
use std::{ffi::OsString, fs::File, io::Read, os::unix::fs::MetadataExt, path::Path, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const MAX_URL: usize = 2048;
const MAX_CONNECT_RESPONSE_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyScheme {
    Socks5,
    HttpConnect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpConnectOutcome {
    Connected,
    AuthRejected,
    Failed,
}

#[derive(Clone, PartialEq, Eq)]
struct Endpoint {
    profile_id: Option<i64>,
    url: url::Url,
    raw: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProxyRoute {
    primary: Arc<Endpoint>,
    fallbacks: Vec<Arc<Endpoint>>,
    attempts: u8,
}

impl ProxyRoute {
    pub fn parse(raw: &str) -> Result<Self, SessionError> {
        if raw.len() > MAX_URL || raw.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) {
            return Err(SessionError::Unavailable);
        }
        let scheme_ok = raw.starts_with("socks5://") || raw.starts_with("http://");
        if !scheme_ok {
            return Err(SessionError::Unavailable);
        }
        let url = url::Url::parse(raw).map_err(|_| SessionError::Unavailable)?;
        if !matches!(url.scheme(), "socks5" | "http")
            || url.host().is_none()
            || url.port().is_none_or(|p| p == 0)
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
            || url.username().len() > 255
            || url.password().is_some_and(|p| p.len() > 255)
            || (url.username().is_empty() && url.password().is_some())
        {
            return Err(SessionError::Unavailable);
        }
        Ok(Self {
            primary: Arc::new(Endpoint {
                profile_id: None,
                url,
                raw: raw.to_owned(),
            }),
            fallbacks: Vec::new(),
            attempts: 1,
        })
    }

    pub(crate) fn with_profile_id(mut self, id: i64) -> Self {
        Arc::make_mut(&mut self.primary).profile_id = Some(id);
        self
    }

    pub(crate) fn with_fallbacks(mut self, backups: Vec<Self>, failure_limit: u8) -> Self {
        self.fallbacks = backups.into_iter().map(|proxy| proxy.primary).collect();
        self.attempts = failure_limit.clamp(1, 10);
        self
    }

    pub(super) fn endpoints(&self) -> impl Iterator<Item = (&url::Url, Option<i64>)> {
        std::iter::once(&self.primary)
            .chain(&self.fallbacks)
            .map(|endpoint| (&endpoint.url, endpoint.profile_id))
    }

    pub(super) fn attempts(&self) -> u8 {
        self.attempts
    }

    pub fn scheme(&self) -> ProxyScheme {
        if self.primary.url.scheme() == "http" {
            ProxyScheme::HttpConnect
        } else {
            ProxyScheme::Socks5
        }
    }

    pub fn scheme_name(&self) -> &'static str {
        match self.scheme() {
            ProxyScheme::Socks5 => "socks5",
            ProxyScheme::HttpConnect => "http",
        }
    }

    /// Returns `(scheme, host, port, has_auth)` with credentials stripped.
    pub fn redacted_endpoint(&self) -> (ProxyScheme, String, u16, bool) {
        let parsed = &self.primary.url;
        let host = parsed.host_str().unwrap_or("").to_owned();
        let port = parsed.port().unwrap_or(0);
        let has_auth = !parsed.username().is_empty() || parsed.password().is_some();
        (self.scheme(), host, port, has_auth)
    }

    pub fn as_str(&self) -> &str {
        &self.primary.raw
    }
}

/// Fail-closed HTTP/1.1 CONNECT tunnel negotiation over an already-connected proxy TCP socket.
/// Accepts ONLY HTTP 200 Connection Established responses; maps 407 to AuthRejected and
/// everything else (redirects, 403/5xx, malformed/oversized status lines) to Failed.
pub async fn http_connect_tunnel(
    stream: &mut TcpStream,
    proxy_url: &url::Url,
    target_host: &str,
    target_port: u16,
) -> std::io::Result<HttpConnectOutcome> {
    let authority = if target_host.contains(':') && !target_host.starts_with('[') {
        format!("[{target_host}]:{target_port}")
    } else {
        format!("{target_host}:{target_port}")
    };
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if !proxy_url.username().is_empty() {
        let user = proxy_url.username();
        let pass = proxy_url.password().unwrap_or("");
        let encoded = STANDARD.encode(format!("{user}:{pass}"));
        request.push_str(&format!("Proxy-Authorization: Basic {encoded}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;

    // Read through the delimiter only. A proxy may send the first payload
    // bytes together with the headers, including across a chunk boundary.
    let mut buffer = vec![0; MAX_CONNECT_RESPONSE_BYTES];
    let mut used: usize = 0;
    loop {
        let read = stream.peek(&mut buffer[used..]).await?;
        if read == 0 {
            return Ok(HttpConnectOutcome::Failed);
        }
        let start = used.saturating_sub(3);
        let end = buffer[start..used + read]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|offset| start + offset + 4);
        let next = end.unwrap_or(used + read);
        stream.read_exact(&mut buffer[used..next]).await?;
        used = next;
        if end.is_some() {
            break;
        }
        if used == buffer.len() {
            return Ok(HttpConnectOutcome::Failed);
        }
    }
    let header_text = std::str::from_utf8(&buffer[..used]).unwrap_or("");
    let status_line = header_text.lines().next().unwrap_or("");
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    let code = parts.next().and_then(|raw| raw.parse::<u16>().ok());
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Ok(HttpConnectOutcome::Failed);
    }
    match code {
        Some(200) => Ok(HttpConnectOutcome::Connected),
        Some(407) => Ok(HttpConnectOutcome::AuthRejected),
        _ => Ok(HttpConnectOutcome::Failed),
    }
}

#[cfg(test)]
mod http_connect_tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap());
        let (client, accepted) = tokio::join!(client, listener.accept());
        (client.unwrap(), accepted.unwrap().0)
    }

    #[tokio::test]
    async fn response_parser_preserves_payload_coalesced_with_connect_headers() {
        let (mut client, mut proxy) = pair().await;
        let response = b"HTTP/1.1 200 Connection Established\r\n\r\ntelegram";
        proxy.write_all(response).await.unwrap();
        let outcome = http_connect_tunnel(
            &mut client,
            &url::Url::parse("http://proxy.example:8080").unwrap(),
            "149.154.167.51",
            443,
        )
        .await
        .unwrap();
        assert_eq!(outcome, HttpConnectOutcome::Connected);
        let mut payload = [0; 8];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"telegram");
    }

    #[tokio::test]
    async fn response_parser_accepts_fragmented_headers() {
        let (mut client, mut proxy) = pair().await;
        let writer = async {
            for part in [b"HTTP/1.1 2".as_slice(), b"00 OK\r\nX-Test: yes\r\n", b"\r\n"] {
                proxy.write_all(part).await.unwrap();
                tokio::task::yield_now().await;
            }
        };
        let proxy_url = url::Url::parse("http://proxy.example:8080").unwrap();
        let parser = http_connect_tunnel(&mut client, &proxy_url, "149.154.167.51", 443);
        let ((), outcome) = tokio::join!(writer, parser);
        assert_eq!(outcome.unwrap(), HttpConnectOutcome::Connected);
    }

    #[tokio::test]
    async fn response_parser_rejects_oversized_headers() {
        let (mut client, mut proxy) = pair().await;
        let writer = async {
            proxy.write_all(b"HTTP/1.1 200 OK\r\nX-Pad: ").await.unwrap();
            proxy.write_all(&vec![b'x'; MAX_CONNECT_RESPONSE_BYTES]).await.unwrap();
            proxy.write_all(b"\r\n\r\n").await.unwrap();
        };
        let proxy_url = url::Url::parse("http://proxy.example:8080").unwrap();
        let parser = http_connect_tunnel(&mut client, &proxy_url, "149.154.167.51", 443);
        let ((), outcome) = tokio::join!(writer, parser);
        assert_eq!(outcome.unwrap(), HttpConnectOutcome::Failed);
    }
}

/// Grammers 0.12 wraps SOCKS negotiation/connect errors directly as the
/// inner io::Error payload before handing the requested RPC to the sender.
/// Generic socket errors (including ConnectionAborted) are NOT evidence.
#[cfg(feature = "grammers-client")]
pub(crate) fn before_dispatch(error: &grammers_client::InvocationError) -> bool {
    matches!(error, grammers_client::InvocationError::Io(io)
        if io.get_ref().is_some_and(|inner| inner.is::<tokio_socks::Error>()))
}

/// A pinned owner-only directory and a replaceable owner-only file. The
/// operator publishes a complete new value with an atomic rename.
pub struct ProxyFile {
    directory: File,
    name: OsString,
}

impl ProxyFile {
    pub fn open(path: &Path) -> Result<Self, SessionError> {
        let parent = path
            .parent()
            .filter(|p| p.is_absolute())
            .ok_or(SessionError::Unavailable)?;
        let name = path.file_name().ok_or(SessionError::Unavailable)?.to_owned();
        let directory = File::from(
            fs::open(
                parent,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| SessionError::Unavailable)?,
        );
        let control = Self { directory, name };
        control.check_directory()?;
        Ok(control)
    }

    fn check_directory(&self) -> Result<(), SessionError> {
        let meta = self.directory.metadata().map_err(|_| SessionError::Unavailable)?;
        if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o777 != 0o700 {
            return Err(SessionError::Unavailable);
        }
        Ok(())
    }

    pub fn read(&self) -> Result<ProxyRoute, SessionError> {
        // The pinned directory can lose its private permissions after open.
        // Do not accept another route until the operator restores the contract.
        self.check_directory()?;
        let file = File::from(
            fs::openat(
                &self.directory,
                &self.name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| SessionError::Unavailable)?,
        );
        let meta = file.metadata().map_err(|_| SessionError::Unavailable)?;
        if !meta.is_file()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o777 != 0o600
            || meta.nlink() != 1
            || meta.len() > (MAX_URL + 2) as u64
        {
            return Err(SessionError::Unavailable);
        }
        let mut bytes = Vec::new();
        file.take((MAX_URL + 3) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| SessionError::Unavailable)?;
        if bytes.len() > MAX_URL + 2 {
            return Err(SessionError::Unavailable);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| SessionError::Unavailable)?;
        let text = text.strip_suffix('\n').unwrap_or(text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        self.check_directory()?;
        ProxyRoute::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[cfg(feature = "grammers-client")]
    #[test]
    fn proxy_failure_evidence_requires_the_typed_socks_setup_error() {
        use grammers_client::InvocationError;
        use std::io::{Error, ErrorKind};
        let typed = InvocationError::Io(Error::new(
            ErrorKind::ConnectionAborted,
            tokio_socks::Error::ConnectionRefused,
        ));
        assert!(before_dispatch(&typed));
        // Identical error kind or display text is insufficient.
        let generic = InvocationError::Io(Error::new(ErrorKind::ConnectionAborted, "Connection refused"));
        assert!(!before_dispatch(&generic));
        assert!(!before_dispatch(&InvocationError::Io(Error::from(
            ErrorKind::ConnectionReset
        ))));
        assert!(!before_dispatch(&InvocationError::Io(Error::from(ErrorKind::TimedOut))));
        assert!(!before_dispatch(&InvocationError::Dropped("response dropped")));
    }

    #[test]
    fn proxy_route_is_strict_and_has_no_direct_fallback() {
        for raw in [
            "socks5://127.0.0.1:2080",
            "socks5://[::1]:2080",
            "socks5://user:pass@example.test:1080",
            "http://127.0.0.1:8080",
            "http://user:pass@proxy.example.test:3128",
        ] {
            assert!(ProxyRoute::parse(raw).is_ok());
        }
        for raw in [
            "",
            "direct",
            "https://localhost:443",
            "socks4://localhost:1080",
            "socks5://",
            "http://",
            "socks5://localhost",
            "http://localhost",
            "socks5://localhost:0",
            "http://localhost:0",
            "socks5://localhost:65536",
            "socks5://localhost:80/path",
            "http://localhost:8080/path",
            "socks5://localhost:80?x=1",
            "http://localhost:8080#x",
            "socks5://localhost:80\nsocks5://localhost:81",
            "socks5://:pass@localhost:80",
            "http://:pass@localhost:8080",
        ] {
            assert!(ProxyRoute::parse(raw).is_err());
        }
    }

    #[test]
    fn already_open_proxy_directory_must_remain_private() {
        let root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.path().join("proxy");
        std::fs::write(&path, "socks5://127.0.0.1:2080").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let control = ProxyFile::open(&path).unwrap();
        assert!(control.read().is_ok());
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(control.read().is_err());
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(control.read().is_ok());
    }

    #[test]
    fn private_file_observes_atomic_replacement_and_rejects_unsafe_inputs() {
        let root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.path().join("proxy");
        let next = root.path().join("next");
        let put = |path: &Path, contents: &str| {
            std::fs::write(path, contents).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        };
        put(&path, "socks5://127.0.0.1:2080\n");
        let control = ProxyFile::open(&path).unwrap();
        let first = control.read().unwrap();
        put(&next, "socks5://127.0.0.1:2081");
        std::fs::rename(&next, &path).unwrap();
        assert!(control.read().unwrap() != first);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(control.read().is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(control.read().is_err());
        put(&next, "socks5://127.0.0.1:2081");
        symlink(&next, &path).unwrap();
        assert!(control.read().is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&next, &path).unwrap();
        assert!(control.read().is_err());
        std::fs::remove_file(&path).unwrap();
        put(&path, &"a".repeat(2051));
        assert!(control.read().is_err());
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ProxyFile::open(&path).is_err());
    }
}

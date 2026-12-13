//! Explicitly configured, restricted self-hosted Iroh relay. No file storage or control-plane credentials.
use std::{collections::HashSet, net::SocketAddr, num::NonZeroU32, path::PathBuf, sync::Arc};

use clap::Parser;
use iroh::{EndpointId, RelayProtocolVersion, RelayUrl};
use iroh_relay::server::{
    Access, AccessControl, CertConfig, ClientRateLimit, ClientRequest, QuicConfig, RelayConfig, RelayUrls, Server,
    ServerConfig, TlsConfig,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Parser)]
#[command(about = "Restricted self-hosted RoxiFile Mesh relay (Iroh protocol v3)")]
struct Cli {
    #[arg(long)]
    public_url: RelayUrl,
    #[arg(long)]
    allowlist: PathBuf,
    #[arg(long, default_value = "127.0.0.1:8080")]
    http_bind: SocketAddr,
    #[arg(long, requires_all = ["cert", "key"])]
    https_bind: Option<SocketAddr>,
    #[arg(long, requires = "https_bind")]
    cert: Option<PathBuf>,
    #[arg(long, requires = "https_bind")]
    key: Option<PathBuf>,
    /// Optional QUIC address discovery listener (UDP, requires TLS).
    #[arg(long, requires = "https_bind")]
    qad_bind: Option<SocketAddr>,
    #[arg(long, default_value = "8388608")]
    bytes_per_second: NonZeroU32,
}

#[derive(Debug)]
struct AllowedEndpoints(HashSet<EndpointId>);

impl AccessControl for AllowedEndpoints {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        if self.0.contains(&request.endpoint_id()) {
            Access::Allow
        } else {
            Access::Deny {
                reason: Some("endpoint not enrolled".into()),
            }
        }
    }
}

fn read_allowlist(path: &std::path::Path) -> Result<AllowedEndpoints> {
    let ids = std::fs::read_to_string(path)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::parse::<EndpointId>)
        .collect::<std::result::Result<HashSet<_>, _>>()?;
    if ids.is_empty() {
        return Err("relay allowlist cannot be empty".into());
    }
    Ok(AllowedEndpoints(ids))
}

fn tls_config(cert: &std::path::Path, key: &std::path::Path) -> Result<rustls::ServerConfig> {
    let certs = CertificateDer::pem_file_iter(cert)?.collect::<std::result::Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_file(key)?;
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(certs, key)?;
    Ok(config)
}

fn validate_cli(cli: &Cli) -> Result<()> {
    let url = &cli.public_url;
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
        || url.port_or_known_default() == Some(0)
        || url.as_str().len() > 255
        || !cli.http_bind.ip().is_loopback()
    {
        return Err("invalid relay origin or non-loopback cleartext listener".into());
    }
    match (url.scheme(), cli.https_bind) {
        ("https", Some(_)) => Ok(()),
        ("http", None) if loopback => Ok(()),
        _ => Err("HTTPS with certificate/key is required outside literal-loopback QA".into()),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    validate_cli(&cli)?;
    let access = Arc::new(read_allowlist(&cli.allowlist)?);
    let allowed_count = access.0.len();
    let mut relay = RelayConfig::new(cli.http_bind);
    relay.access = access;
    relay.min_protocol_version = RelayProtocolVersion::V3;
    relay.relay_urls = Some(RelayUrls::new([cli.public_url.clone()])?);
    relay.key_cache_capacity = Some(1024);
    relay.limits.client_rx = Some(ClientRateLimit::new(cli.bytes_per_second));
    if let Some(bind) = cli.https_bind {
        let config = tls_config(
            cli.cert.as_deref().ok_or("missing cert")?,
            cli.key.as_deref().ok_or("missing key")?,
        )?;
        relay.tls = Some(TlsConfig::new(bind, CertConfig::Manual { server_config: config }));
    }
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    config.quic = cli.qad_bind.map(QuicConfig::new);
    let mut server = Server::spawn(config).await?;
    println!(
        "RoxiFile relay ready: {} allowed_endpoints={allowed_count} qad={:?}",
        cli.public_url,
        server.quic_addr()
    );
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    #[cfg(unix)]
    let shutdown = async {
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    };
    #[cfg(not(unix))]
    let shutdown = tokio::signal::ctrl_c();
    tokio::select! {
        result = shutdown => { result?; server.shutdown().await?; }
        result = server.join() => { result??; }
    }
    Ok(())
}

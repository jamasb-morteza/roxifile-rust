use std::{
    io::{Read, Write},
    net::SocketAddr,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::Duration,
};

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, Watcher, endpoint::presets};
use iroh_relay::{RelayConfig, RelayQuicConfig, tls::CaTlsConfig};
use roxifile_mesh_core::{
    MeshError, MeshResult,
    client::PendingTransfer,
    confined_fs::RootRegistry,
    protocol::{
        ActiveTickets, LanSendRequest, PublicationControl, ScopedTransferTicket, TransferLimits, TransferOutcome,
        prepare_source, receive_transfer_stream_controlled, send_prepared_transfer_stream,
    },
    qos::{AgentQosPolicy, Direction, LaneLimits, LiveQos, QosSample},
};
use rustix::fs::{Mode, OFlags};
use rustls::pki_types::{CertificateDer, pem::PemObject};

const ALPN: &[u8] = b"roxifile/mesh-transfer/3";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(86400);

fn error(message: impl std::fmt::Display) -> MeshError {
    MeshError::Protocol(format!("QUIC transport: {message}"))
}

pub fn identity_path(config: &Path, server: &str, device_id: &str) -> MeshResult<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(server.as_bytes());
    hash.update([0]);
    hash.update(device_id.as_bytes());
    let suffix = roxifile_mesh_core::confined_fs::hex_lower(&hash.finalize());
    let mut name = config
        .file_name()
        .ok_or_else(|| error("config filename required"))?
        .to_os_string();
    name.push(format!(".iroh-{}.key", &suffix[..24]));
    Ok(config.with_file_name(name))
}

fn load_identity(path: &Path) -> MeshResult<SecretKey> {
    match rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let mut file = std::fs::File::from(fd);
            let meta = file.metadata()?;
            if !meta.is_file()
                || meta.mode() & 0o077 != 0
                || meta.uid() != rustix::process::geteuid().as_raw()
                || meta.len() != 32
            {
                return Err(error("identity must be an owner-only regular 32-byte file"));
            }
            let mut key = [0; 32];
            file.read_exact(&mut key)?;
            Ok(SecretKey::from_bytes(&key))
        }
        Err(rustix::io::Errno::NOENT) => {
            let key = SecretKey::generate();
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)?;
            file.write_all(&key.to_bytes())?;
            file.sync_all()?;
            Ok(key)
        }
        Err(err) => Err(error(err)),
    }
}

#[derive(Default)]
pub struct RelaySettings {
    pub url: Option<String>,
    pub only: bool,
    pub ca: Option<std::path::PathBuf>,
    pub qad_port: Option<u16>,
    pub limits: TransferLimits,
    pub publication: Option<PublicationControl>,
}

fn validate_relay_url(raw: &str) -> MeshResult<RelayUrl> {
    let url = url::Url::parse(raw).map_err(error)?;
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
        || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || url.port_or_known_default() == Some(0)
        || url.as_str().len() > 255
    {
        return Err(error(
            "relay URL must be an HTTPS origin (HTTP only on literal loopback for QA)",
        ));
    }
    Ok(url.into())
}

struct CloseConnection(iroh::endpoint::Connection);

impl Drop for CloseConnection {
    fn drop(&mut self) {
        self.0.close(0u32.into(), b"transfer ended");
    }
}

pub struct QuicTransport {
    endpoint: Endpoint,
    tickets: ActiveTickets,
    receiver: tokio::task::JoinHandle<()>,
    relay_url: Option<RelayUrl>,
    relay_only: bool,
    qos: LiveQos,
    qos_session: String,
}

impl QuicTransport {
    pub async fn bind(
        addr: SocketAddr,
        key_path: &Path,
        roots: RootRegistry,
        settings: RelaySettings,
    ) -> MeshResult<Self> {
        if addr.ip().is_unspecified() {
            return Err(error("explicit local interface required"));
        }
        let relay_url = settings.url.as_deref().map(validate_relay_url).transpose()?;
        if relay_url.is_none() && (settings.only || settings.ca.is_some() || settings.qad_port.is_some()) {
            return Err(error("relay-only, CA and QAD options require an explicit relay URL"));
        }
        if settings.qad_port == Some(0)
            || settings.qad_port.is_some() && relay_url.as_ref().is_some_and(|url| url.scheme() != "https")
        {
            return Err(error("QAD requires a nonzero UDP port and an HTTPS relay"));
        }
        let relay_mode = match &relay_url {
            Some(url) => {
                RelayMode::Custom(RelayConfig::new(url.clone(), settings.qad_port.map(RelayQuicConfig::new)).into())
            }
            None => RelayMode::Disabled,
        };
        let key = load_identity(key_path)?;
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(key)
            .relay_mode(relay_mode)
            .clear_ip_transports()
            .alpns(vec![ALPN.to_vec()]);
        if !settings.only {
            builder = builder.bind_addr(addr).map_err(error)?;
        }
        if let Some(path) = settings.ca {
            let certs = CertificateDer::pem_file_iter(path)
                .map_err(error)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(error)?;
            if certs.is_empty() {
                return Err(error("relay CA file contains no certificates"));
            }
            builder = builder.ca_tls_config(CaTlsConfig::custom_roots(certs));
        }
        let endpoint = builder.bind().await.map_err(error)?;
        if relay_url.is_some() {
            // A bounded initial relay registration also makes --once advertise its actual capability.
            let _ = tokio::time::timeout(CONNECT_TIMEOUT, endpoint.online()).await;
        }
        let tickets = ActiveTickets::new();
        let qos = LiveQos::new(settings.limits);
        let publication = settings.publication;
        let receiver = tokio::spawn({
            let endpoint = endpoint.clone();
            let tickets = tickets.clone();
            let qos = qos.clone();
            async move {
                while let Some(incoming) = endpoint.accept().await {
                    let result = tokio::time::timeout(TRANSFER_TIMEOUT, async {
                        let conn = tokio::time::timeout(CONNECT_TIMEOUT, incoming)
                            .await
                            .map_err(error)?
                            .map_err(error)?;
                        let peer = conn.remote_id().to_string();
                        if !tickets.has_scoped_peer(&peer).await {
                            conn.close(1u32.into(), b"no active ticket");
                            return Err(MeshError::UnauthorizedTicket);
                        }
                        // A peer-specific readiness preface avoids a terminal failure while the
                        // destination is still waiting for its authenticated ticket snapshot.
                        let mut ready = conn.open_uni().await.map_err(error)?;
                        ready.write_all(b"1").await.map_err(error)?;
                        ready.finish().map_err(error)?;
                        let (send, recv) = tokio::time::timeout(CONNECT_TIMEOUT, conn.accept_bi())
                            .await
                            .map_err(error)?
                            .map_err(error)?;
                        let mut stream = tokio::io::join(recv, send);
                        let result = receive_transfer_stream_controlled(
                            &mut stream,
                            roots.clone(),
                            tickets.clone(),
                            Some(&peer),
                            LaneLimits::Live(qos.clone(), Direction::Download),
                            publication.as_ref(),
                        )
                        .await;
                        let (_, mut send) = stream.into_inner();
                        let _ = send.finish();
                        // Allow the encrypted receipt or rejection to reach the sender.
                        let _ = tokio::time::timeout(CONNECT_TIMEOUT, conn.closed()).await;
                        result
                    })
                    .await;
                    if !matches!(result, Ok(Ok(()))) {
                        tracing::warn!("mesh scoped QUIC receive did not complete");
                    }
                }
            }
        });
        Ok(Self {
            endpoint,
            tickets,
            receiver,
            relay_url,
            relay_only: settings.only,
            qos,
            qos_session: SecretKey::generate().public().to_string(),
        })
    }

    pub fn qos_session(&self) -> String {
        self.qos_session.clone()
    }

    pub fn live_qos(&self) -> LiveQos {
        self.qos.clone()
    }

    pub fn apply_qos(&self, policy: AgentQosPolicy) -> MeshResult<()> {
        self.qos.apply(policy)
    }

    pub fn qos_sample(&self) -> Option<QosSample> {
        self.qos.sample()
    }

    pub fn id(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn connected_relay(&self) -> Option<String> {
        self.endpoint
            .home_relay_status()
            .get()
            .into_iter()
            .find(|status| status.is_connected() && self.relay_url.as_ref() == Some(status.url()))
            .map(|status| status.url().to_string())
    }

    pub fn advertised_id(&self) -> Option<String> {
        if self.relay_only && self.connected_relay().is_none() {
            None
        } else {
            Some(self.id())
        }
    }

    pub async fn refresh(&self, tickets: impl IntoIterator<Item = ScopedTransferTicket>) {
        self.tickets.replace_scoped(tickets).await;
    }

    pub async fn send(
        &self,
        req: LanSendRequest<'_>,
        peer_id: &str,
        peer_relay: Option<&str>,
    ) -> MeshResult<TransferOutcome> {
        self.qos.limits(Direction::Upload)?;
        // Hash large sources before opening the short-lived QUIC handshake.
        let prepared = prepare_source(&req).await?;
        let peer: EndpointId = peer_id.parse().map_err(error)?;
        let mut addr = EndpointAddr::new(peer);
        if !self.relay_only {
            addr = addr.with_ip_addr(req.peer_addr);
        }
        // The control plane provides hints, not authority to dial arbitrary relay URLs.
        if let Some(configured) = &self.relay_url
            && peer_relay.and_then(|raw| validate_relay_url(raw).ok()).as_ref() == Some(configured)
        {
            addr = addr.with_relay_url(configured.clone());
        } else if self.relay_only {
            return Err(MeshError::PeerNotReady);
        }
        let conn = tokio::time::timeout(CONNECT_TIMEOUT, self.endpoint.connect(addr, ALPN))
            .await
            .map_err(|_| MeshError::PeerNotReady)?
            .map_err(|_| MeshError::PeerNotReady)?;
        let close_guard = CloseConnection(conn.clone());
        let ready = tokio::time::timeout(CONNECT_TIMEOUT, async {
            let mut ready = conn.accept_uni().await.map_err(error)?;
            ready.read_to_end(1).await.map_err(error)
        })
        .await;
        if !matches!(ready, Ok(Ok(bytes)) if bytes == b"1") {
            conn.close(0u32.into(), b"peer not ready");
            return Err(MeshError::PeerNotReady);
        }
        let result = tokio::time::timeout(TRANSFER_TIMEOUT, async {
            let (send, recv) = conn.open_bi().await.map_err(error)?;
            let mut stream = tokio::io::join(recv, send);
            let result = send_prepared_transfer_stream(
                &mut stream,
                req,
                LaneLimits::Live(self.qos.clone(), Direction::Upload),
                prepared,
            )
            .await;
            let (_, mut send) = stream.into_inner();
            let _ = send.finish();
            result
        })
        .await;
        if matches!(result, Ok(Ok(_))) {
            let (mut direct, mut relay) = (0u64, 0u64);
            for path in conn.paths().iter() {
                let bytes = path.stats().udp_tx.bytes;
                if path.is_relay() {
                    relay = relay.saturating_add(bytes);
                } else if path.is_ip() {
                    direct = direct.saturating_add(bytes);
                }
            }
            println!("QUIC path snapshot: direct_tx_bytes={direct} relay_tx_bytes={relay}");
            if let Ok(Ok(outcome)) = &result {
                println!(
                    "QUIC recovery: resumed_from={} verified_bytes={}",
                    outcome.resumed_from, outcome.bytes_transferred
                );
            }
        }
        drop(close_guard);
        match result {
            Err(_) | Ok(Err(MeshError::Io(_))) => Err(MeshError::PeerNotReady),
            Ok(result) => result,
        }
    }

    pub async fn shutdown(self) {
        self.endpoint.close().await;
        self.receiver.abort();
        let _ = self.receiver.await;
    }
}

pub fn scoped_ticket(job: &PendingTransfer) -> Option<ScopedTransferTicket> {
    if job.role != "dest" || job.transport_mode != "iroh_p2p" {
        return None;
    }
    let peer: EndpointId = job.peer_iroh_node_id.as_ref()?.parse().ok()?;
    Some(ScopedTransferTicket {
        transfer_id: job.id.parse().ok()?,
        secret: job.transfer_ticket.clone(),
        peer_id: peer.to_string(),
        dest_root_id: job.dest_root_id.parse().ok()?,
        dest_path: job.dest_path.clone(),
        size_bytes: Some(job.size_bytes.as_deref()?.parse().ok()?),
        expected_sha256: job.expected_sha256.clone(),
        expires_at_unix: job.expires_at_unix.as_ref()?.parse().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use roxifile_mesh_core::confined_fs::{ConfinedRoot, hex_lower};
    use sha2::{Digest, Sha256};

    #[test]
    fn relay_origins_reject_credentials_paths_and_insecure_remote_http() {
        for raw in [
            "http://192.168.1.1:8080/",
            "https://user:pw@relay.example.test/",
            "https://relay.example.test/path",
            "https://relay.example.test/?token=x",
            "https://relay.example.test/#fragment",
            "file:///tmp/relay",
            "https://relay.example.test:0/",
        ] {
            assert!(validate_relay_url(raw).is_err(), "{raw}");
        }
        assert_eq!(
            validate_relay_url("https://relay.example.test").unwrap().to_string(),
            "https://relay.example.test/"
        );
        assert!(validate_relay_url("http://127.0.0.1:8080").is_ok());
    }

    #[test]
    fn identity_survives_restart_and_rejects_bad_permissions_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("identity");
        let first = load_identity(&path).unwrap().public();
        assert_eq!(first, load_identity(&path).unwrap().public());
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        let link = tmp.path().join("link");
        symlink(&path, &link).unwrap();
        assert!(load_identity(&link).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load_identity(&path).is_err());
    }

    #[tokio::test]
    async fn scoped_quic_transfers_real_file_and_rejects_path_peer_expiry_replay_and_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir(&dst).unwrap();
        let payload = vec![0x5a; 512 * 1024 + 17];
        std::fs::write(src.join("source.bin"), &payload).unwrap();
        let digest = hex_lower(&Sha256::digest(&payload));
        let src_root = ConfinedRoot::open(1, &src).unwrap();
        let registry = RootRegistry::new();
        registry.register(ConfinedRoot::open(2, &dst).unwrap()).await;
        let receiver = QuicTransport::bind(
            "127.0.0.1:0".parse().unwrap(),
            &tmp.path().join("dst.key"),
            registry,
            RelaySettings::default(),
        )
        .await
        .unwrap();
        let sender = QuicTransport::bind(
            "127.0.0.1:0".parse().unwrap(),
            &tmp.path().join("src.key"),
            RootRegistry::new(),
            RelaySettings::default(),
        )
        .await
        .unwrap();
        let wrong_peer = QuicTransport::bind(
            "127.0.0.1:0".parse().unwrap(),
            &tmp.path().join("wrong.key"),
            RootRegistry::new(),
            RelaySettings::default(),
        )
        .await
        .unwrap();
        let policy = AgentQosPolicy {
            revision: 1,
            upload_mib: 8,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: false,
            fleet_mib: 0,
        };
        for peer in [&sender, &receiver, &wrong_peer] {
            peer.apply_qos(policy).unwrap();
        }
        let expires = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 120;
        let ticket = ScopedTransferTicket {
            transfer_id: 7,
            secret: "rxt_fixture".into(),
            peer_id: sender.id(),
            dest_root_id: 2,
            dest_path: "file.bin".into(),
            size_bytes: Some(payload.len() as u64),
            expected_sha256: Some(digest.clone()),
            expires_at_unix: expires,
        };
        let addr = receiver.endpoint.bound_sockets()[0];
        let req = |id, dest_root_id, path| LanSendRequest {
            peer_addr: addr,
            transfer_id: id,
            ticket_secret: "rxt_fixture",
            source_root: &src_root,
            source_rel_path: "source.bin",
            dest_root_id,
            dest_rel_path: path,
            expected_sha256: Some(&digest),
        };
        assert!(matches!(
            sender.send(req(7, 2, "file.bin"), &receiver.id(), None).await,
            Err(MeshError::PeerNotReady)
        ));
        receiver.refresh([ticket.clone()]).await;
        assert!(
            wrong_peer
                .send(req(7, 2, "file.bin"), &receiver.id(), None)
                .await
                .is_err()
        );
        let mut wrong_ticket = req(7, 2, "file.bin");
        wrong_ticket.ticket_secret = "wrong";
        assert!(sender.send(wrong_ticket, &receiver.id(), None).await.is_err());
        let mut wrong_size = ticket.clone();
        wrong_size.size_bytes = Some(1);
        receiver.refresh([wrong_size]).await;
        assert!(sender.send(req(7, 2, "file.bin"), &receiver.id(), None).await.is_err());
        let mut wrong_hash = ticket.clone();
        wrong_hash.expected_sha256 = Some("0".repeat(64));
        receiver.refresh([wrong_hash]).await;
        assert!(sender.send(req(7, 2, "file.bin"), &receiver.id(), None).await.is_err());
        assert!(!dst.join("file.bin").exists());
        assert!(!dst.join("file.bin.roxifile.part").exists());
        receiver.refresh([ticket.clone()]).await;
        assert!(
            sender
                .send(req(7, 2, "elsewhere.bin"), &receiver.id(), None)
                .await
                .is_err()
        );
        assert!(sender.send(req(7, 3, "file.bin"), &receiver.id(), None).await.is_err());
        assert!(!dst.join("elsewhere.bin").exists());
        let mut expired = ticket.clone();
        expired.expires_at_unix = 0;
        receiver.refresh([expired]).await;
        assert!(sender.send(req(7, 2, "file.bin"), &receiver.id(), None).await.is_err());
        receiver.refresh([ticket.clone()]).await;
        let outcome = sender.send(req(7, 2, "file.bin"), &receiver.id(), None).await.unwrap();
        assert_eq!(outcome.bytes_transferred, payload.len() as u64);
        assert_eq!(outcome.verified_sha256, digest);
        assert_eq!(std::fs::read(dst.join("file.bin")).unwrap(), payload);
        // Simulate receiver restart and loss of the source's completion report.
        receiver.shutdown().await;
        let registry = RootRegistry::new();
        registry.register(ConfinedRoot::open(2, &dst).unwrap()).await;
        let receiver = QuicTransport::bind(addr, &tmp.path().join("dst.key"), registry, RelaySettings::default())
            .await
            .unwrap();
        receiver.refresh([ticket.clone()]).await;
        receiver.apply_qos(policy).unwrap();
        let replay = sender.send(req(7, 2, "file.bin"), &receiver.id(), None).await.unwrap();
        assert_eq!(replay.resumed_from, payload.len() as u64);
        assert_eq!(replay.verified_sha256, digest);
        let mut other = ticket;
        other.transfer_id = 8;
        receiver.refresh([other]).await;
        assert!(sender.send(req(8, 2, "file.bin"), &receiver.id(), None).await.is_err());
        assert_eq!(std::fs::read(dst.join("file.bin")).unwrap(), payload);
        assert!(!dst.join("file.bin.roxifile.part").exists());
        sender.shutdown().await;
        receiver.shutdown().await;
        wrong_peer.shutdown().await;
    }
}

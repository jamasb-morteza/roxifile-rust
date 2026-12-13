use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey};
use ring::hkdf;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs::{self, OpenOptions};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, RwLock, oneshot};

use crate::confined_fs::{RootRegistry, hex_lower};
use crate::lan_identity::LanIdentity;
use crate::{
    MeshError, MeshResult,
    transfer_recovery::{Binding, Recovery},
};

pub const LAN_CHUNK_SIZE: usize = 64 * 1024;
const MAX_CONTROL_FRAME: usize = 64 * 1024;
const MAX_DATA_FRAME: usize = LAN_CHUNK_SIZE + 64;

const FRAME_DATA: u8 = 0x01;
const FRAME_FINISH: u8 = 0x02;
const FRAME_COMPLETE_ACK: u8 = 0x03;

/// Limits apply to the single scoped inbound and outbound lanes independently.
/// Zero rate means unlimited; the legacy LAN API continues to use its original policy.
#[derive(Clone, Copy, Default, Debug)]
pub struct TransferLimits {
    pub bytes_per_second: u64,
    pub min_free_bytes: u64,
}

impl TransferLimits {
    async fn pace(self, bytes: usize) {
        if self.bytes_per_second != 0 {
            tokio::time::sleep(std::time::Duration::from_secs_f64(
                bytes as f64 / self.bytes_per_second as f64,
            ))
            .await;
        }
    }

    fn check_capacity(self, file: &fs::File, remaining: u64) -> MeshResult<()> {
        #[cfg(target_os = "linux")]
        {
            let stat = rustix::fs::fstatvfs(file).map_err(std::io::Error::from)?;
            let free = stat.f_bavail.saturating_mul(stat.f_frsize);
            if remaining
                .checked_add(self.min_free_bytes)
                .is_none_or(|needed| needed > free)
            {
                return Err(MeshError::InsufficientCapacity);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (file, remaining);
        Ok(())
    }
}

/// Active one-time transfer tickets indexed by `transfer_id`.
#[derive(Clone, Default)]
pub struct ActiveTickets {
    inner: Arc<RwLock<HashMap<i64, String>>>,
    scoped: Arc<RwLock<ScopedState>>,
    receive_lock: Arc<Mutex<()>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ScopedTransferTicket {
    pub transfer_id: i64,
    pub secret: String,
    pub peer_id: String,
    pub dest_root_id: i64,
    pub dest_path: String,
    pub size_bytes: Option<u64>,
    pub expected_sha256: Option<String>,
    pub expires_at_unix: u64,
}

#[derive(Default)]
struct ScopedState {
    active: HashMap<i64, ScopedTransferTicket>,
    refreshed_at: Option<std::time::Instant>,
}

impl ScopedState {
    fn fresh(&self) -> bool {
        self.refreshed_at
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(90))
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl ScopedTransferTicket {
    fn valid_renewal_of(&self, original: &Self) -> MeshResult<u64> {
        let mut expected = original.clone();
        expected.expires_at_unix = self.expires_at_unix;
        if self.expires_at_unix <= unix_now() || self != &expected {
            return Err(MeshError::UnauthorizedTicket);
        }
        Ok(self.expires_at_unix)
    }

    fn permits(&self, hello: &ClientHello, peer: &str) -> bool {
        self.peer_id == peer
            && self.dest_root_id == hello.dest_root_id
            && self.dest_path == hello.dest_rel_path
            && self.size_bytes.is_none_or(|size| size == hello.file_size)
            && self.expires_at_unix > unix_now()
            && !self.secret.is_empty()
    }
}

impl ActiveTickets {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn insert(&self, transfer_id: i64, ticket_secret: String) {
        self.inner.write().await.insert(transfer_id, ticket_secret);
    }

    pub async fn replace_all(&self, items: impl IntoIterator<Item = (i64, String)>) {
        let mut map = self.inner.write().await;
        map.clear();
        for (id, secret) in items {
            map.insert(id, secret);
        }
    }

    /// Refresh from the authenticated snapshot. Durable publication receipts allow only idempotent retry.
    pub async fn replace_scoped(&self, items: impl IntoIterator<Item = ScopedTransferTicket>) {
        let now = unix_now();
        let mut state = self.scoped.write().await;
        state.active.clear();
        state.refreshed_at = Some(std::time::Instant::now());
        for ticket in items {
            if ticket.expires_at_unix > now {
                state.active.insert(ticket.transfer_id, ticket);
            }
        }
    }

    pub async fn has_scoped_peer(&self, peer: &str) -> bool {
        let state = self.scoped.read().await;
        state.fresh()
            && state
                .active
                .values()
                .any(|ticket| ticket.peer_id == peer && ticket.expires_at_unix > unix_now())
    }

    async fn authenticated_lan_peers(&self) -> Vec<String> {
        let state = self.scoped.read().await;
        if !state.fresh() {
            return Vec::new();
        }
        state
            .active
            .values()
            .filter(|t| t.expires_at_unix > unix_now())
            .filter_map(|t| t.peer_id.strip_prefix("lan-key:"))
            .map(str::to_owned)
            .collect()
    }

    async fn scoped_ticket(&self, id: i64) -> Option<ScopedTransferTicket> {
        let state = self.scoped.read().await;
        if !state.fresh() {
            return None;
        }
        state.active.get(&id).cloned()
    }

    async fn verify_scope(&self, ticket: &ScopedTransferTicket) -> MeshResult<u64> {
        let current = self
            .scoped_ticket(ticket.transfer_id)
            .await
            .ok_or(MeshError::UnauthorizedTicket)?;
        current.valid_renewal_of(ticket)
    }

    pub async fn get(&self, transfer_id: i64) -> Option<String> {
        self.inner.read().await.get(&transfer_id).cloned()
    }

    pub async fn remove(&self, transfer_id: i64) {
        self.inner.write().await.remove(&transfer_id);
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ClientHello {
    transfer_id: i64,
    dest_root_id: i64,
    dest_rel_path: String,
    file_size: u64,
    #[serde(default)]
    source_sha256: Option<String>,
    ephemeral_pub_b64: String,
    nonce_b64: String,
    ticket_mac_hex: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ServerAccept {
    ok: bool,
    error: Option<String>,
    resume_offset: u64,
    #[serde(default)]
    prefix_sha256: Option<String>,
    ephemeral_pub_b64: String,
    nonce_b64: String,
    ticket_mac_hex: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct FinishPayload {
    sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct CompleteAckPayload {
    sha256: String,
    bytes_written: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferOutcome {
    pub bytes_transferred: u64,
    pub resumed_from: u64,
    pub verified_sha256: String,
}

pub struct LanReceiverHandle {
    pub local_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl LanReceiverHandle {
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for LanReceiverHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Starts a LocalSend-inspired encrypted direct LAN receiver on `bind_addr` (pass `0.0.0.0:0` for ephemeral port).
pub async fn start_lan_receiver(
    bind_addr: SocketAddr,
    roots: RootRegistry,
    tickets: ActiveTickets,
) -> MeshResult<LanReceiverHandle> {
    start_lan_listener(bind_addr, roots, tickets, None, None).await
}

/// Production Linux LAN: bearer ticket scope, bounded connections, durable publication.
pub async fn start_scoped_lan_receiver(
    bind_addr: SocketAddr,
    roots: RootRegistry,
    tickets: ActiveTickets,
    publication: PublicationControl,
) -> MeshResult<LanReceiverHandle> {
    start_lan_listener(bind_addr, roots, tickets, Some(publication), None).await
}

/// Authenticated LAN has no plaintext/v1 fallback, even if a legacy ticket exists.
pub async fn start_authenticated_lan_receiver(
    bind_addr: SocketAddr,
    roots: RootRegistry,
    tickets: ActiveTickets,
    publication: PublicationControl,
    identity: LanIdentity,
) -> MeshResult<LanReceiverHandle> {
    start_lan_listener(bind_addr, roots, tickets, Some(publication), Some(identity)).await
}

async fn start_lan_listener(
    bind_addr: SocketAddr,
    roots: RootRegistry,
    tickets: ActiveTickets,
    publication: Option<PublicationControl>,
    identity: Option<LanIdentity>,
) -> MeshResult<LanReceiverHandle> {
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

    tokio::spawn(async move {
        let mut children = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => break,
                _ = children.join_next(), if !children.is_empty() => {},
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else {
                        break;
                    };
                    let roots_clone = roots.clone();
                    let tickets_clone = tickets.clone();
                    if children.len() >= 8 { continue; }
                    let publication = publication.clone();
                    let identity=identity.clone();
                    children.spawn(async move {
                        let result = if let Some(identity)=identity {
                            tokio::time::timeout(std::time::Duration::from_secs(86400),
                                receive_authenticated_lan(stream,roots_clone,tickets_clone,&identity,publication.as_ref(),
                                    TransferLimits {bytes_per_second:8*1024*1024,min_free_bytes:64*1024*1024})).await.unwrap_or(Err(MeshError::PeerNotReady))
                        } else if let Some(control) = &publication {
                            tokio::time::timeout(std::time::Duration::from_secs(86400),
                                receive_transfer_stream_inner(stream, roots_clone, tickets_clone, None,
                                    TransferLimits { bytes_per_second: 8 * 1024 * 1024, min_free_bytes: 64 * 1024 * 1024 }.into(),
                                    Some(control), true)).await.unwrap_or(Err(MeshError::PeerNotReady))
                        } else {
                            handle_incoming_lan_transfer(stream, roots_clone, tickets_clone).await
                        };
                        if let Err(err) = result { tracing::warn!("mesh LAN receive failed: {err}"); }
                    });
                }
            }
        }
    });

    Ok(LanReceiverHandle {
        local_addr,
        shutdown_tx: Some(shutdown_tx),
    })
}

async fn receive_authenticated_lan(
    stream: TcpStream,
    roots: RootRegistry,
    tickets: ActiveTickets,
    identity: &LanIdentity,
    publication: Option<&PublicationControl>,
    limits: TransferLimits,
) -> MeshResult<()> {
    let (tls, key) = identity.accept(stream, tickets.authenticated_lan_peers().await).await?;
    let peer = format!("lan-key:{key}");
    if !tickets.has_scoped_peer(&peer).await {
        return Err(MeshError::UnauthorizedTicket);
    }
    receive_transfer_stream_inner(tls, roots, tickets, Some(&peer), limits.into(), publication, true).await
}

async fn handle_incoming_lan_transfer(
    stream: TcpStream,
    roots: RootRegistry,
    tickets: ActiveTickets,
) -> MeshResult<()> {
    receive_transfer_stream(stream, roots, tickets, None).await
}

/// Reuse the established framed transfer protocol over an authenticated duplex transport.
/// The authenticated peer identity is mandatory for the scoped transport.
pub async fn receive_transfer_stream<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    roots: RootRegistry,
    tickets: ActiveTickets,
    authenticated_peer: Option<&str>,
) -> MeshResult<()> {
    receive_transfer_stream_limited(stream, roots, tickets, authenticated_peer, TransferLimits::default()).await
}

#[derive(Clone)]
pub struct PublicationControl {
    pub client: crate::client::MeshControlClient,
    pub bearer: String,
}

impl PublicationControl {
    async fn report(&self, ticket: i64, size: u64, hash: &str, status: &str, mode: &str) -> MeshResult<()> {
        let bytes =
            i64::try_from(size).map_err(|_| MeshError::Protocol("file size exceeds control-plane limit".into()))?;
        self.client
            .report_transfer_progress(
                &self.bearer,
                ticket,
                &crate::client::TransferProgressUpdate {
                    status: status.to_owned(),
                    transport_mode: Some(mode.to_owned()),
                    transferred_bytes: bytes,
                    size_bytes: Some(bytes),
                    verified_sha256: Some(hash.to_owned()),
                    error_message: None,
                },
            )
            .await
    }
}

pub async fn receive_transfer_stream_limited<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    roots: RootRegistry,
    tickets: ActiveTickets,
    authenticated_peer: Option<&str>,
    limits: TransferLimits,
) -> MeshResult<()> {
    receive_transfer_stream_controlled(stream, roots, tickets, authenticated_peer, limits, None).await
}

pub async fn receive_transfer_stream_controlled<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    roots: RootRegistry,
    tickets: ActiveTickets,
    authenticated_peer: Option<&str>,
    limits: impl Into<crate::qos::LaneLimits>,
    publication: Option<&PublicationControl>,
) -> MeshResult<()> {
    receive_transfer_stream_inner(
        stream,
        roots,
        tickets,
        authenticated_peer,
        limits.into(),
        publication,
        false,
    )
    .await
}

async fn receive_transfer_stream_inner<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    roots: RootRegistry,
    tickets: ActiveTickets,
    authenticated_peer: Option<&str>,
    limits: crate::qos::LaneLimits,
    publication: Option<&PublicationControl>,
    scoped_lan: bool,
) -> MeshResult<()> {
    let mode = if scoped_lan { "lan_direct" } else { "iroh_p2p" };
    let hello_bytes = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        read_frame(&mut stream, MAX_CONTROL_FRAME),
    )
    .await
    .map_err(|_| MeshError::PeerNotReady)??;
    let hello: ClientHello = serde_json::from_slice(&hello_bytes)?;

    // Scoped receive operations are serialized until durable per-path ownership is implemented.
    let _receive_guard = if authenticated_peer.is_some() || scoped_lan {
        Some(
            tickets
                .receive_lock
                .try_lock()
                .map_err(|_| MeshError::Protocol("destination busy".to_owned()))?,
        )
    } else {
        None
    };
    let scope = if authenticated_peer.is_some() || scoped_lan {
        match tickets.scoped_ticket(hello.transfer_id).await {
            Some(ticket)
                if (!scoped_lan
                    || if authenticated_peer.is_some() {
                        ticket.peer_id.starts_with("lan-key:")
                    } else {
                        ticket.peer_id.starts_with("lan-device:")
                    })
                    && ticket.permits(&hello, authenticated_peer.unwrap_or(&ticket.peer_id)) =>
            {
                Some(ticket)
            }
            None if scoped_lan => {
                send_reject(&mut stream, "scoped destination not ready").await?;
                return Err(MeshError::PeerNotReady);
            }
            _ => {
                send_reject(&mut stream, "invalid scoped transfer ticket").await?;
                return Err(MeshError::UnauthorizedTicket);
            }
        }
    } else {
        None
    };
    let secret = match &scope {
        Some(ticket) => Some(ticket.secret.clone()),
        None => tickets.get(hello.transfer_id).await,
    };
    let Some(ticket_secret) = secret else {
        send_reject(&mut stream, "unknown or expired transfer ticket").await?;
        return Err(MeshError::UnauthorizedTicket);
    };

    let sender_pub = B64
        .decode(&hello.ephemeral_pub_b64)
        .map_err(|_| MeshError::Protocol("invalid sender ephemeral key".to_owned()))?;
    let sender_nonce = B64
        .decode(&hello.nonce_b64)
        .map_err(|_| MeshError::Protocol("invalid sender nonce".to_owned()))?;
    if sender_nonce.len() != 16 {
        return Err(MeshError::Protocol("invalid nonce length".to_owned()));
    }
    if !verify_ticket_mac(
        &ticket_secret,
        "sender",
        hello.transfer_id,
        &sender_pub,
        &sender_nonce,
        &hello.ticket_mac_hex,
    ) {
        send_reject(&mut stream, "invalid transfer ticket MAC").await?;
        return Err(MeshError::UnauthorizedTicket);
    }

    let root = match roots.get(hello.dest_root_id).await {
        Ok(r) => r,
        Err(err) => {
            send_reject(&mut stream, "root unavailable").await?;
            return Err(err);
        }
    };
    let (final_path, part_path) = match root
        .part_file_path_internal(&hello.dest_rel_path, scope.is_some())
        .await
    {
        Ok(paths) => paths,
        Err(err) => {
            send_reject(&mut stream, &err.to_string()).await?;
            return Err(err);
        }
    };

    let strict = scope.is_some();
    let mut recovery = None;
    let (mut file, mut hasher, existing_len) = if let Some(ticket) = &scope {
        let hash = hello
            .source_sha256
            .as_deref()
            .filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        let Some(hash) = hash else {
            send_reject(&mut stream, "missing source version digest").await?;
            return Err(MeshError::Protocol("missing source version digest".into()));
        };
        if ticket
            .expected_sha256
            .as_ref()
            .is_some_and(|expected| !expected.eq_ignore_ascii_case(hash))
            || !fs::symlink_metadata(&part_path)
                .await
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            send_reject(&mut stream, "source version or legacy partial conflict").await?;
            return Err(MeshError::Protocol("source version or legacy partial conflict".into()));
        }
        let binding = Binding {
            ticket_fingerprint: hex_lower(&Sha256::digest(ticket.secret.as_bytes())),
            transfer_id: ticket.transfer_id,
            peer_id: ticket.peer_id.clone(),
            root_id: ticket.dest_root_id,
            path: ticket.dest_path.clone(),
            size: hello.file_size,
            sha256: hash.to_owned(),
            expires_at: ticket.expires_at_unix,
        };
        match Recovery::open(&final_path, binding).await {
            Ok((journal, file, hash)) => {
                let offset = journal.offset();
                recovery = Some(journal);
                (file, hash, offset)
            }
            Err(err) => {
                send_reject(&mut stream, "recovery state unavailable or conflicting").await?;
                return Err(err);
            }
        }
    } else {
        let len = match fs::metadata(&part_path).await {
            Ok(meta) if meta.len() <= hello.file_size => meta.len(),
            _ => 0,
        };
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&part_path)
            .await?;
        file.set_len(len).await?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; LAN_CHUNK_SIZE];
        let mut remaining = len;
        while remaining != 0 {
            let count = remaining.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..count]).await?;
            hash.update(&buf[..count]);
            remaining -= count as u64;
        }
        (file, hash, len)
    };
    if strict {
        root.verify_volume(&file.metadata().await?)?;
    }
    if strict && let Err(err) = limits.current()?.check_capacity(&file, hello.file_size - existing_len) {
        send_reject(&mut stream, "insufficient destination capacity").await?;
        return Err(err);
    }
    file.seek(std::io::SeekFrom::Start(existing_len)).await?;

    let rng = SystemRandom::new();
    let recv_priv = EphemeralPrivateKey::generate(&agreement::X25519, &rng)
        .map_err(|_| MeshError::Protocol("x25519 keygen failed".to_owned()))?;
    let recv_pub = recv_priv
        .compute_public_key()
        .map_err(|_| MeshError::Protocol("x25519 pubkey failed".to_owned()))?;
    let mut recv_nonce = [0u8; 16];
    rng.fill(&mut recv_nonce)
        .map_err(|_| MeshError::Protocol("rng failed".to_owned()))?;

    let recv_mac = compute_ticket_mac(
        &ticket_secret,
        "receiver",
        hello.transfer_id,
        recv_pub.as_ref(),
        &recv_nonce,
    );

    let accept = ServerAccept {
        ok: true,
        error: None,
        resume_offset: existing_len,
        prefix_sha256: recovery.as_ref().map(|journal| journal.prefix().to_owned()),
        ephemeral_pub_b64: B64.encode(recv_pub.as_ref()),
        nonce_b64: B64.encode(recv_nonce),
        ticket_mac_hex: recv_mac,
    };
    write_frame(&mut stream, &serde_json::to_vec(&accept)?).await?;

    let key = derive_session_key(recv_priv, &sender_pub, &sender_nonce, &recv_nonce, hello.transfer_id)?;

    let mut seq = 0u64;
    let mut total_written = existing_len;
    let finish: FinishPayload = loop {
        let frame = if let Some(ticket) = &scope {
            // A resumed sender verifies the prefix before its first frame. Keep authorization
            // live while allowing bounded hashing time without cancelling a partial frame read.
            let duration = if seq == 0 && existing_len > 0 { 900 } else { 30 };
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(duration);
            let reading = read_frame(&mut stream, MAX_DATA_FRAME);
            tokio::pin!(reading);
            loop {
                let interval = (tokio::time::Instant::now() + std::time::Duration::from_secs(2)).min(deadline);
                match tokio::time::timeout_at(interval, &mut reading).await {
                    Ok(frame) => break frame?,
                    Err(_) => {
                        tickets.verify_scope(ticket).await?;
                        root.ensure_available()?;
                        if tokio::time::Instant::now() >= deadline {
                            return Err(MeshError::Protocol("scoped transfer idle deadline".into()));
                        }
                    }
                }
            }
        } else {
            read_frame(&mut stream, MAX_DATA_FRAME).await?
        };
        if frame.is_empty() {
            return Err(MeshError::Protocol("empty encrypted frame".to_owned()));
        }
        let kind = frame[0];
        let mut payload = frame[1..].to_vec();
        let aad = frame_aad(hello.transfer_id, kind);
        let plain = decrypt_in_place(&key, seq, aad, &mut payload)?;
        seq = seq
            .checked_add(1)
            .ok_or_else(|| MeshError::Protocol("sequence overflow".to_owned()))?;

        match kind {
            FRAME_DATA => {
                if strict && plain.is_empty() {
                    return Err(MeshError::Protocol("empty scoped data frame".into()));
                }
                if let Some(ticket) = &scope {
                    tickets.verify_scope(ticket).await?;
                    root.ensure_available()?;
                }
                let next = total_written
                    .checked_add(plain.len() as u64)
                    .ok_or_else(|| MeshError::Protocol("file size overflow".to_owned()))?;
                if next > hello.file_size {
                    return Err(MeshError::Protocol("payload exceeds declared size".to_owned()));
                }
                let mut paced = false;
                if strict {
                    let current = limits.current()?;
                    paced = current.bytes_per_second != 0;
                    current.pace(plain.len()).await;
                    limits.current()?.check_capacity(&file, plain.len() as u64)?;
                    tickets.verify_scope(scope.as_ref().expect("scoped transfer")).await?;
                    root.ensure_available()?;
                }
                let io_started = std::time::Instant::now();
                if strict && let Some(deadline) = limits.frame_deadline()? {
                    tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), file.write_all(plain))
                        .await
                        .map_err(|_| MeshError::PeerNotReady)??;
                } else {
                    file.write_all(plain).await?;
                }
                if strict {
                    limits.observe_io(io_started.elapsed());
                    limits.record(plain.len(), paced);
                }
                hasher.update(plain);
                total_written = next;
                if let Some(journal) = &mut recovery
                    && total_written.saturating_sub(journal.offset()) >= 1024 * 1024
                {
                    if let Some(ticket) = &scope {
                        journal.renew_expiry(tickets.verify_scope(ticket).await?).await?;
                    }
                    journal.checkpoint(&file, total_written, &hasher).await?;
                }
            }
            FRAME_FINISH => {
                break serde_json::from_slice(plain)?;
            }
            _ => return Err(MeshError::Protocol("unexpected encrypted frame kind".to_owned())),
        }
    };

    if total_written != hello.file_size {
        return Err(MeshError::Protocol("incomplete declared file size".to_owned()));
    }
    file.flush().await?;
    if strict {
        file.sync_all().await?;
    }

    let actual_sha = hex_lower(&hasher.finalize());
    if actual_sha != finish.sha256.trim().to_ascii_lowercase() {
        if !strict {
            let _ = fs::remove_file(&part_path).await;
        }
        return Err(MeshError::ChecksumMismatch {
            expected: finish.sha256,
            actual: actual_sha,
        });
    }

    if let Some(ticket) = &scope {
        if ticket
            .expected_sha256
            .as_ref()
            .is_some_and(|expected| !expected.eq_ignore_ascii_case(&actual_sha))
        {
            return Err(MeshError::UnauthorizedTicket);
        }
        // Hold the snapshot lock across publication so a revoked ticket cannot be published
        // after a newer control-plane snapshot has removed it. Atomic no-replace publication.
        let state = tickets.scoped.write().await;
        if !state.fresh() {
            return Err(MeshError::UnauthorizedTicket);
        }
        let expiry = state
            .active
            .get(&hello.transfer_id)
            .ok_or(MeshError::UnauthorizedTicket)?
            .valid_renewal_of(ticket)?;
        root.ensure_available()?;
        let journal = recovery
            .as_mut()
            .ok_or_else(|| MeshError::Protocol("missing recovery journal".into()))?;
        journal.renew_expiry(expiry).await?;
        // PostgreSQL arbitrates cancel versus publication before any visible final file exists.
        if let Some(control) = publication {
            control
                .report(ticket.transfer_id, total_written, &actual_sha, "publishing", mode)
                .await?;
        }
        root.ensure_available()?;
        journal.publish(&file, &actual_sha).await?;
        if let Some(control) = publication {
            control
                .report(ticket.transfer_id, total_written, &actual_sha, "completed", mode)
                .await?;
            // If marker persistence fails the local journal remains retryable.
            let _ = journal.acknowledge().await;
        }
    } else {
        drop(file);
        fs::rename(&part_path, &final_path).await?;
        tickets.remove(hello.transfer_id).await;
    }

    let ack = CompleteAckPayload {
        sha256: actual_sha,
        bytes_written: total_written,
    };
    let mut ack_bytes = serde_json::to_vec(&ack)?;
    encrypt_in_place(
        &key,
        seq,
        frame_aad(hello.transfer_id, FRAME_COMPLETE_ACK),
        &mut ack_bytes,
    )?;
    let mut framed = Vec::with_capacity(1 + ack_bytes.len());
    framed.push(FRAME_COMPLETE_ACK);
    framed.extend_from_slice(&ack_bytes);
    write_frame(&mut stream, &framed).await?;
    Ok(())
}

pub struct LanSendRequest<'a> {
    pub peer_addr: SocketAddr,
    pub transfer_id: i64,
    pub ticket_secret: &'a str,
    pub source_root: &'a crate::confined_fs::ConfinedRoot,
    pub source_rel_path: &'a str,
    pub dest_root_id: i64,
    pub dest_rel_path: &'a str,
    pub expected_sha256: Option<&'a str>,
}

/// Streams a confined source file directly over LAN TCP to `peer_addr` with mutual
/// ticket HMAC authentication, ephemeral X25519 + ChaCha20-Poly1305 encryption,
/// `.roxifile.part` resume, and SHA-256 verification.
pub async fn send_file_over_lan(req: LanSendRequest<'_>) -> MeshResult<TransferOutcome> {
    let prepared = prepare_source(&req).await?;
    let stream = tokio::time::timeout(std::time::Duration::from_secs(8), TcpStream::connect(req.peer_addr))
        .await
        .map_err(|_| MeshError::PeerNotReady)??;
    tokio::time::timeout(
        std::time::Duration::from_secs(86400),
        send_prepared_transfer_stream(stream, req, TransferLimits::default(), prepared),
    )
    .await
    .map_err(|_| MeshError::PeerNotReady)?
}

/// Connect using the immutable destination public key supplied by the control plane.
pub async fn send_file_over_authenticated_lan(
    req: LanSendRequest<'_>,
    identity: &LanIdentity,
    peer_key: &str,
) -> MeshResult<TransferOutcome> {
    let prepared = prepare_source(&req).await?;
    let stream = tokio::time::timeout(std::time::Duration::from_secs(8), TcpStream::connect(req.peer_addr))
        .await
        .map_err(|_| MeshError::PeerNotReady)??;
    let tls = identity.connect(stream, peer_key).await?;
    tokio::time::timeout(
        std::time::Duration::from_secs(86400),
        send_prepared_transfer_stream(tls, req, TransferLimits::default(), prepared),
    )
    .await
    .map_err(|_| MeshError::PeerNotReady)?
}

pub async fn send_transfer_stream<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    req: LanSendRequest<'_>,
) -> MeshResult<TransferOutcome> {
    send_transfer_stream_limited(stream, req, TransferLimits::default()).await
}

pub struct PreparedSource {
    path: std::path::PathBuf,
    sha256: String,
    size: u64,
}

pub async fn prepare_source(req: &LanSendRequest<'_>) -> MeshResult<PreparedSource> {
    let path = req.source_root.resolve_existing(req.source_rel_path).await?;
    let (sha256, size) = req.source_root.sha256_file(&path).await?;
    if let Some(expected) = req.expected_sha256.map(str::trim).filter(|s| !s.is_empty())
        && expected.to_ascii_lowercase() != sha256
    {
        return Err(MeshError::ChecksumMismatch {
            expected: expected.to_owned(),
            actual: sha256,
        });
    }
    Ok(PreparedSource { path, sha256, size })
}

pub async fn send_transfer_stream_limited<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    req: LanSendRequest<'_>,
    limits: TransferLimits,
) -> MeshResult<TransferOutcome> {
    let prepared = prepare_source(&req).await?;
    send_prepared_transfer_stream(stream, req, limits, prepared).await
}

pub async fn send_prepared_transfer_stream<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    req: LanSendRequest<'_>,
    limits: impl Into<crate::qos::LaneLimits>,
    prepared: PreparedSource,
) -> MeshResult<TransferOutcome> {
    let limits = limits.into();
    let LanSendRequest {
        transfer_id,
        ticket_secret,
        source_root,
        source_rel_path,
        dest_root_id,
        dest_rel_path,
        ..
    } = req;
    let PreparedSource {
        path: source_path,
        sha256: source_sha,
        size: file_size,
    } = prepared;
    if source_root.resolve_existing(source_rel_path).await? != source_path {
        return Err(MeshError::Protocol("prepared source path changed".into()));
    }
    source_root.ensure_available()?;

    let rng = SystemRandom::new();
    let sender_priv = EphemeralPrivateKey::generate(&agreement::X25519, &rng)
        .map_err(|_| MeshError::Protocol("x25519 keygen failed".to_owned()))?;
    let sender_pub = sender_priv
        .compute_public_key()
        .map_err(|_| MeshError::Protocol("x25519 pubkey failed".to_owned()))?;
    let mut sender_nonce = [0u8; 16];
    rng.fill(&mut sender_nonce)
        .map_err(|_| MeshError::Protocol("rng failed".to_owned()))?;

    let sender_mac = compute_ticket_mac(ticket_secret, "sender", transfer_id, sender_pub.as_ref(), &sender_nonce);

    let hello = ClientHello {
        transfer_id,
        dest_root_id,
        dest_rel_path: dest_rel_path.to_owned(),
        file_size,
        source_sha256: Some(source_sha.clone()),
        ephemeral_pub_b64: B64.encode(sender_pub.as_ref()),
        nonce_b64: B64.encode(sender_nonce),
        ticket_mac_hex: sender_mac,
    };
    write_frame(&mut stream, &serde_json::to_vec(&hello)?).await?;

    let accept_bytes = tokio::time::timeout(
        std::time::Duration::from_secs(900),
        read_frame(&mut stream, MAX_CONTROL_FRAME),
    )
    .await
    .map_err(|_| MeshError::PeerNotReady)??;
    let accept: ServerAccept = serde_json::from_slice(&accept_bytes)?;
    if !accept.ok {
        let msg = accept.error.unwrap_or_else(|| "peer rejected transfer".to_owned());
        if msg == "scoped destination not ready" {
            return Err(MeshError::PeerNotReady);
        }
        if msg == "insufficient destination capacity" {
            return Err(MeshError::InsufficientCapacity);
        }
        if msg == "root unavailable" {
            return Err(MeshError::RootUnavailable(dest_root_id));
        }
        if msg.contains("ticket") {
            return Err(MeshError::UnauthorizedTicket);
        }
        return Err(MeshError::Protocol(msg));
    }

    let recv_pub = B64
        .decode(&accept.ephemeral_pub_b64)
        .map_err(|_| MeshError::Protocol("invalid receiver ephemeral key".to_owned()))?;
    let recv_nonce = B64
        .decode(&accept.nonce_b64)
        .map_err(|_| MeshError::Protocol("invalid receiver nonce".to_owned()))?;
    if recv_nonce.len() != 16 {
        return Err(MeshError::Protocol("invalid receiver nonce length".to_owned()));
    }
    if !verify_ticket_mac(
        ticket_secret,
        "receiver",
        transfer_id,
        &recv_pub,
        &recv_nonce,
        &accept.ticket_mac_hex,
    ) {
        return Err(MeshError::UnauthorizedTicket);
    }

    if accept.resume_offset > file_size {
        return Err(MeshError::Protocol("invalid resume offset".to_owned()));
    }
    let key = derive_session_key(sender_priv, &recv_pub, &sender_nonce, &recv_nonce, transfer_id)?;
    source_root.ensure_available()?;
    let mut file = fs::File::open(&source_path).await?;
    if let Some(prefix) = &accept.prefix_sha256 {
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; LAN_CHUNK_SIZE];
        let mut remaining = accept.resume_offset;
        while remaining != 0 {
            let count = remaining.min(buffer.len() as u64) as usize;
            file.read_exact(&mut buffer[..count]).await?;
            hash.update(&buffer[..count]);
            remaining -= count as u64;
        }
        if hex_lower(&hash.finalize()) != *prefix {
            return Err(MeshError::Protocol(
                "source prefix differs from durable checkpoint".into(),
            ));
        }
    }
    file.seek(std::io::SeekFrom::Start(accept.resume_offset)).await?;

    let mut seq = 0u64;
    let mut buf = vec![0u8; LAN_CHUNK_SIZE];
    loop {
        source_root.ensure_available()?;
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        let current = limits.current()?;
        current.pace(n).await;
        limits.current()?;
        let mut ciphertext = buf[..n].to_vec();
        encrypt_in_place(&key, seq, frame_aad(transfer_id, FRAME_DATA), &mut ciphertext)?;
        seq = seq
            .checked_add(1)
            .ok_or_else(|| MeshError::Protocol("sequence overflow".to_owned()))?;
        let mut frame = Vec::with_capacity(1 + ciphertext.len());
        frame.push(FRAME_DATA);
        frame.extend_from_slice(&ciphertext);
        let io_started = std::time::Instant::now();
        if let Some(deadline) = limits.frame_deadline()? {
            tokio::time::timeout_at(
                tokio::time::Instant::from_std(deadline),
                write_frame(&mut stream, &frame),
            )
            .await
            .map_err(|_| MeshError::PeerNotReady)??;
        } else {
            write_frame(&mut stream, &frame).await?;
        }
        limits.observe_io(io_started.elapsed());
        limits.record(n, current.bytes_per_second != 0);
    }

    let finish = FinishPayload {
        sha256: source_sha.clone(),
    };
    let mut fin_ct = serde_json::to_vec(&finish)?;
    encrypt_in_place(&key, seq, frame_aad(transfer_id, FRAME_FINISH), &mut fin_ct)?;
    seq = seq
        .checked_add(1)
        .ok_or_else(|| MeshError::Protocol("sequence overflow".to_owned()))?;
    let mut fin_frame = Vec::with_capacity(1 + fin_ct.len());
    fin_frame.push(FRAME_FINISH);
    fin_frame.extend_from_slice(&fin_ct);
    write_frame(&mut stream, &fin_frame).await?;

    let ack_frame = read_frame(&mut stream, MAX_CONTROL_FRAME).await?;
    if ack_frame.is_empty() || ack_frame[0] != FRAME_COMPLETE_ACK {
        return Err(MeshError::Protocol("missing completion ACK".to_owned()));
    }
    let mut ack_ct = ack_frame[1..].to_vec();
    let ack_plain = decrypt_in_place(&key, seq, frame_aad(transfer_id, FRAME_COMPLETE_ACK), &mut ack_ct)?;
    let ack: CompleteAckPayload = serde_json::from_slice(ack_plain)?;
    if ack.bytes_written != file_size {
        return Err(MeshError::Protocol("completion ACK size mismatch".to_owned()));
    }
    if ack.sha256 != source_sha {
        return Err(MeshError::ChecksumMismatch {
            expected: source_sha,
            actual: ack.sha256,
        });
    }

    Ok(TransferOutcome {
        bytes_transferred: ack.bytes_written,
        resumed_from: accept.resume_offset,
        verified_sha256: ack.sha256,
    })
}

async fn send_reject(stream: &mut (impl AsyncWrite + Unpin), msg: &str) -> MeshResult<()> {
    let resp = ServerAccept {
        ok: false,
        error: Some(msg.to_owned()),
        resume_offset: 0,
        prefix_sha256: None,
        ephemeral_pub_b64: String::new(),
        nonce_b64: String::new(),
        ticket_mac_hex: String::new(),
    };
    write_frame(stream, &serde_json::to_vec(&resp)?).await
}

async fn write_frame(stream: &mut (impl AsyncWrite + Unpin), payload: &[u8]) -> MeshResult<()> {
    let len = u32::try_from(payload.len()).map_err(|_| MeshError::Protocol("frame too large".to_owned()))?;
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(payload).await?;
    Ok(())
}

async fn read_frame(stream: &mut (impl AsyncRead + Unpin), max_len: usize) -> MeshResult<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err(MeshError::Protocol(format!("invalid frame length {len}")));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

fn ticket_mac_input(role: &str, transfer_id: i64, pub_key: &[u8], nonce: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(role.len() + 1 + 8 + pub_key.len() + nonce.len());
    data.extend_from_slice(role.as_bytes());
    data.push(b':');
    data.extend_from_slice(&transfer_id.to_be_bytes());
    data.extend_from_slice(pub_key);
    data.extend_from_slice(nonce);
    data
}

fn compute_ticket_mac(secret: &str, role: &str, transfer_id: i64, pub_key: &[u8], nonce: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, &ticket_mac_input(role, transfer_id, pub_key, nonce));
    hex_lower(tag.as_ref())
}

fn verify_ticket_mac(secret: &str, role: &str, transfer_id: i64, pub_key: &[u8], nonce: &[u8], hex_tag: &str) -> bool {
    let Ok(raw_tag) = hex_decode(hex_tag.trim()) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, &ticket_mac_input(role, transfer_id, pub_key, nonce), &raw_tag).is_ok()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, ()> {
    if !s.len().is_multiple_of(2) {
        return Err(());
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let (pairs, _) = bytes.as_chunks::<2>();
    for pair in pairs {
        let str_pair = std::str::from_utf8(pair).map_err(|_| ())?;
        let val = u8::from_str_radix(str_pair, 16).map_err(|_| ())?;
        out.push(val);
    }
    Ok(out)
}

fn derive_session_key(
    my_priv: EphemeralPrivateKey,
    peer_pub_bytes: &[u8],
    sender_nonce: &[u8],
    recv_nonce: &[u8],
    transfer_id: i64,
) -> MeshResult<LessSafeKey> {
    let peer_pub = UnparsedPublicKey::new(&agreement::X25519, peer_pub_bytes);
    agreement::agree_ephemeral(my_priv, &peer_pub, |shared| {
        let mut salt_bytes = Vec::with_capacity(sender_nonce.len() + recv_nonce.len());
        salt_bytes.extend_from_slice(sender_nonce);
        salt_bytes.extend_from_slice(recv_nonce);
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt_bytes);
        let prk = salt.extract(shared);
        let tid_bytes = transfer_id.to_be_bytes();
        let info: [&[u8]; 2] = [b"roxifile-mesh-lan-v1", &tid_bytes];
        let okm = prk
            .expand(&info, &aead::CHACHA20_POLY1305)
            .map_err(|_| MeshError::Protocol("hkdf expand failed".to_owned()))?;
        let mut key_bytes = [0u8; 32];
        okm.fill(&mut key_bytes)
            .map_err(|_| MeshError::Protocol("hkdf fill failed".to_owned()))?;
        let unbound = UnboundKey::new(&aead::CHACHA20_POLY1305, &key_bytes)
            .map_err(|_| MeshError::Protocol("aead key init failed".to_owned()))?;
        Ok(LessSafeKey::new(unbound))
    })
    .map_err(|_| MeshError::Protocol("x25519 key agreement failed".to_owned()))?
}

fn seq_nonce(seq: u64) -> Nonce {
    let mut raw = [0u8; 12];
    raw[4..].copy_from_slice(&seq.to_be_bytes());
    Nonce::assume_unique_for_key(raw)
}

fn frame_aad(transfer_id: i64, kind: u8) -> [u8; 9] {
    let mut out = [0u8; 9];
    out[..8].copy_from_slice(&transfer_id.to_be_bytes());
    out[8] = kind;
    out
}

fn encrypt_in_place(key: &LessSafeKey, seq: u64, aad: [u8; 9], data: &mut Vec<u8>) -> MeshResult<()> {
    key.seal_in_place_append_tag(seq_nonce(seq), Aad::from(aad), data)
        .map_err(|_| MeshError::Protocol("aead encrypt failed".to_owned()))
}

fn decrypt_in_place<'a>(key: &LessSafeKey, seq: u64, aad: [u8; 9], data: &'a mut [u8]) -> MeshResult<&'a [u8]> {
    key.open_in_place(seq_nonce(seq), Aad::from(aad), data)
        .map_err(|_| MeshError::Protocol("aead authentication failed".to_owned()))
        .map(|slice| &*slice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confined_fs::ConfinedRoot;

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn authenticated_lan_requires_pinned_keys_and_exact_scope() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let source_root = ConfinedRoot::open(1, src.path()).unwrap();
        let roots = RootRegistry::new();
        roots.register(ConfinedRoot::open(2, dst.path()).unwrap()).await;
        let bytes = b"mutually authenticated LAN fixture";
        std::fs::write(src.path().join("input.bin"), bytes).unwrap();
        let source = LanIdentity::generate();
        let dest = LanIdentity::generate();
        let rogue = LanIdentity::generate();
        let tickets = ActiveTickets::new();
        let ticket = ScopedTransferTicket {
            transfer_id: 96,
            secret: "fixture-ticket".into(),
            peer_id: format!("lan-key:{}", source.public_key()),
            dest_root_id: 2,
            dest_path: "output.bin".into(),
            size_bytes: Some(bytes.len() as u64),
            expected_sha256: Some(hex_lower(&Sha256::digest(bytes))),
            expires_at_unix: unix_now() + 120,
        };
        tickets.replace_scoped([ticket.clone()]).await;
        let attempt = |identity: LanIdentity, pin: String, path: &'static str, secret: &'static str, legacy: bool| {
            let roots = roots.clone();
            let tickets = tickets.clone();
            let dest = dest.clone();
            let source_root = &source_root;
            async move {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let receiver = async {
                    let (stream, _) = listener.accept().await.unwrap();
                    receive_authenticated_lan(stream, roots, tickets, &dest, None, TransferLimits::default()).await
                };
                let request = LanSendRequest {
                    peer_addr: addr,
                    transfer_id: 96,
                    ticket_secret: secret,
                    source_root,
                    source_rel_path: "input.bin",
                    dest_root_id: 2,
                    dest_rel_path: path,
                    expected_sha256: None,
                };
                let sender = async {
                    if legacy {
                        send_file_over_lan(request).await
                    } else {
                        send_file_over_authenticated_lan(request, &identity, &pin).await
                    }
                };
                tokio::time::timeout(std::time::Duration::from_secs(12), async {
                    tokio::join!(sender, receiver)
                })
                .await
                .unwrap()
            }
        };
        for (identity, pin, path, secret, legacy) in [
            (
                rogue.clone(),
                dest.public_key().to_owned(),
                "output.bin",
                "fixture-ticket",
                false,
            ),
            (
                source.clone(),
                rogue.public_key().to_owned(),
                "output.bin",
                "fixture-ticket",
                false,
            ),
            (
                source.clone(),
                dest.public_key().to_owned(),
                "output.bin",
                "fixture-ticket",
                true,
            ),
            (
                source.clone(),
                dest.public_key().to_owned(),
                "wrong.bin",
                "fixture-ticket",
                false,
            ),
            (
                source.clone(),
                dest.public_key().to_owned(),
                "output.bin",
                "wrong-ticket",
                false,
            ),
        ] {
            let (sent, received) = attempt(identity, pin, path, secret, legacy).await;
            assert!(sent.is_err() && received.is_err());
            assert_eq!(std::fs::read_dir(dst.path()).unwrap().count(), 0);
        }
        let (sent, received) = attempt(
            source.clone(),
            dest.public_key().to_owned(),
            "output.bin",
            "fixture-ticket",
            false,
        )
        .await;
        assert_eq!(sent.unwrap().bytes_transferred, bytes.len() as u64);
        received.unwrap();
        assert_eq!(std::fs::read(dst.path().join("output.bin")).unwrap(), bytes);
        tickets.replace_scoped([]).await;
        let (sent, received) = attempt(
            source.clone(),
            dest.public_key().to_owned(),
            "output.bin",
            "fixture-ticket",
            false,
        )
        .await;
        assert!(sent.is_err() && received.is_err());
    }

    #[tokio::test]
    async fn direct_lan_encrypted_transfer_supports_resume_sha256_and_ticket_auth() {
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();

        let src_root = ConfinedRoot::open(10, src_dir.path()).unwrap();
        let dst_root = ConfinedRoot::open(20, dst_dir.path()).unwrap();

        // Write a 210 KiB payload (multiple 64 KiB AEAD chunks) to exercise streaming and resume.
        let mut payload = vec![0u8; 210 * 1024 + 17];
        for (idx, b) in payload.iter_mut().enumerate() {
            *b = (idx.wrapping_mul(31) ^ 0x5a) as u8;
        }
        std::fs::write(src_dir.path().join("video.bin"), &payload).unwrap();

        // Pre-seed a partial file (first 70 KiB) so receiver exercises resume support.
        std::fs::create_dir_all(dst_dir.path().join("incoming")).unwrap();
        std::fs::write(
            dst_dir.path().join("incoming/video.bin.roxifile.part"),
            &payload[..70 * 1024],
        )
        .unwrap();

        let tickets = ActiveTickets::new();
        tickets.insert(99, "rxt_demo_secret_ticket".to_owned()).await;

        let dst_registry = RootRegistry::new();
        dst_registry.register(dst_root).await;

        let mut handle = start_lan_receiver("127.0.0.1:0".parse().unwrap(), dst_registry, tickets.clone())
            .await
            .unwrap();

        // Wrong ticket must be rejected before writing anything.
        let bad = send_file_over_lan(LanSendRequest {
            peer_addr: handle.local_addr,
            transfer_id: 99,
            ticket_secret: "rxt_wrong_ticket",
            source_root: &src_root,
            source_rel_path: "video.bin",
            dest_root_id: 20,
            dest_rel_path: "incoming/video.bin",
            expected_sha256: None,
        })
        .await;
        assert!(matches!(bad, Err(MeshError::UnauthorizedTicket)));

        // Valid ticket completes resumed transfer and verifies full SHA-256.
        let outcome = send_file_over_lan(LanSendRequest {
            peer_addr: handle.local_addr,
            transfer_id: 99,
            ticket_secret: "rxt_demo_secret_ticket",
            source_root: &src_root,
            source_rel_path: "video.bin",
            dest_root_id: 20,
            dest_rel_path: "incoming/video.bin",
            expected_sha256: None,
        })
        .await
        .unwrap();

        assert_eq!(outcome.resumed_from, 70 * 1024);
        assert_eq!(outcome.bytes_transferred, payload.len() as u64);
        let received = std::fs::read(dst_dir.path().join("incoming/video.bin")).unwrap();
        assert_eq!(received, payload);
        assert!(!dst_dir.path().join("incoming/video.bin.roxifile.part").exists());

        // Single-use ticket was consumed by receiver -> replay rejected.
        assert!(tickets.get(99).await.is_none());

        handle.shutdown();
    }

    #[cfg(target_os = "linux")]
    async fn disconnect_sender(
        mut stream: tokio::io::DuplexStream,
        ticket: &ScopedTransferTicket,
        payload: &[u8],
        limit: usize,
        finish: bool,
    ) {
        let rng = SystemRandom::new();
        let private = EphemeralPrivateKey::generate(&agreement::X25519, &rng).unwrap();
        let public = private.compute_public_key().unwrap();
        let mut nonce = [0; 16];
        rng.fill(&mut nonce).unwrap();
        let sha = hex_lower(&Sha256::digest(payload));
        let hello = ClientHello {
            transfer_id: ticket.transfer_id,
            dest_root_id: ticket.dest_root_id,
            dest_rel_path: ticket.dest_path.clone(),
            file_size: payload.len() as u64,
            source_sha256: Some(sha.clone()),
            ephemeral_pub_b64: B64.encode(public.as_ref()),
            nonce_b64: B64.encode(nonce),
            ticket_mac_hex: compute_ticket_mac(&ticket.secret, "sender", ticket.transfer_id, public.as_ref(), &nonce),
        };
        write_frame(&mut stream, &serde_json::to_vec(&hello).unwrap())
            .await
            .unwrap();
        let accept: ServerAccept =
            serde_json::from_slice(&read_frame(&mut stream, MAX_CONTROL_FRAME).await.unwrap()).unwrap();
        assert!(accept.ok);
        let offset = accept.resume_offset as usize;
        assert_eq!(
            accept.prefix_sha256.as_deref(),
            Some(hex_lower(&Sha256::digest(&payload[..offset])).as_str())
        );
        let peer = B64.decode(accept.ephemeral_pub_b64).unwrap();
        let peer_nonce = B64.decode(accept.nonce_b64).unwrap();
        let key = derive_session_key(private, &peer, &nonce, &peer_nonce, ticket.transfer_id).unwrap();
        let mut seq = 0;
        for chunk in payload[offset..limit].chunks(LAN_CHUNK_SIZE) {
            let mut encrypted = chunk.to_vec();
            encrypt_in_place(&key, seq, frame_aad(ticket.transfer_id, FRAME_DATA), &mut encrypted).unwrap();
            let mut frame = vec![FRAME_DATA];
            frame.extend_from_slice(&encrypted);
            write_frame(&mut stream, &frame).await.unwrap();
            seq += 1;
        }
        if finish {
            let mut encrypted = serde_json::to_vec(&FinishPayload { sha256: sha }).unwrap();
            encrypt_in_place(&key, seq, frame_aad(ticket.transfer_id, FRAME_FINISH), &mut encrypted).unwrap();
            let mut frame = vec![FRAME_FINISH];
            frame.extend_from_slice(&encrypted);
            write_frame(&mut stream, &frame).await.unwrap();
        }
        // Close before reading a completion ACK, or before sending a FINISH.
        drop(stream);
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn scoped_recovery_survives_disconnect_and_lost_ack_without_republication() {
        use std::os::unix::fs::MetadataExt;
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let payload: Vec<u8> = (0..(2 * 1024 * 1024 + 17)).map(|n| (n % 251) as u8).collect();
        std::fs::write(src.path().join("input.bin"), &payload).unwrap();
        let source_root = ConfinedRoot::open(1, src.path()).unwrap();
        let registry = RootRegistry::new();
        let dest_root = ConfinedRoot::open(2, dst.path()).unwrap();
        registry.register(dest_root.clone()).await;
        let mut ticket = ScopedTransferTicket {
            transfer_id: 501,
            secret: "rxt_recovery_fixture".into(),
            peer_id: "peer_fixture".into(),
            dest_root_id: 2,
            dest_path: "output.bin".into(),
            size_bytes: Some(payload.len() as u64),
            expected_sha256: None,
            expires_at_unix: unix_now() + 120,
        };
        let state = ActiveTickets::new();
        state.replace_scoped([ticket.clone()]).await;
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (_, received) = tokio::join!(
            disconnect_sender(sender, &ticket, &payload, 1024 * 1024 + LAN_CHUNK_SIZE, false),
            receive_transfer_stream(receiver, registry.clone(), state, Some(&ticket.peer_id))
        );
        assert!(received.is_err());
        let target = dst.path().join("output.bin");
        assert!(!target.exists());
        assert!(dest_root.list_dir(None).await.unwrap().is_empty());
        let journal_dir = std::fs::read_dir(dst.path()).unwrap().next().unwrap().unwrap().path();
        let journal: serde_json::Value =
            serde_json::from_slice(&std::fs::read(journal_dir.join("journal.json")).unwrap()).unwrap();
        assert_eq!(journal["offset"], 1024 * 1024);
        assert!(
            dest_root
                .resolve_existing(journal_dir.file_name().unwrap().to_str().unwrap())
                .await
                .is_err()
        );

        // A renewed expiry must not invalidate an active session or change journal identity.
        let original = ticket.clone();
        ticket.expires_at_unix += 600;
        let renewed = ActiveTickets::new();
        renewed.replace_scoped([ticket.clone()]).await;
        assert_eq!(renewed.verify_scope(&original).await.unwrap(), ticket.expires_at_unix);
        let mut altered = original.clone();
        altered.dest_path = "different.bin".into();
        assert!(renewed.verify_scope(&altered).await.is_err());
        // Recreate the in-memory ticket registry, and finish while deliberately losing the ACK.
        let state = ActiveTickets::new();
        state.replace_scoped([ticket.clone()]).await;
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (_, received) = tokio::join!(
            disconnect_sender(sender, &ticket, &payload, payload.len(), true),
            receive_transfer_stream(receiver, registry.clone(), state, Some(&ticket.peer_id))
        );
        assert!(received.is_err(), "ACK should be undeliverable");
        assert_eq!(std::fs::read(&target).unwrap(), payload);
        assert!(!journal_dir.join("payload").exists());
        let renewed_record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(journal_dir.join("journal.json")).unwrap()).unwrap();
        assert_eq!(renewed_record["binding"]["expires_at"], ticket.expires_at_unix);
        let inode = std::fs::metadata(&target).unwrap().ino();

        let request = || LanSendRequest {
            peer_addr: "127.0.0.1:0".parse().unwrap(),
            transfer_id: ticket.transfer_id,
            ticket_secret: &ticket.secret,
            source_root: &source_root,
            source_rel_path: "input.bin",
            dest_root_id: ticket.dest_root_id,
            dest_rel_path: &ticket.dest_path,
            expected_sha256: None,
        };
        let state = ActiveTickets::new();
        state.replace_scoped([ticket.clone()]).await;
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (sent, received) = tokio::join!(
            send_transfer_stream(sender, request()),
            receive_transfer_stream(receiver, registry.clone(), state, Some(&ticket.peer_id))
        );
        let sent = sent.unwrap();
        received.unwrap();
        assert_eq!(sent.resumed_from, payload.len() as u64);
        assert_eq!(sent.verified_sha256, hex_lower(&Sha256::digest(&payload)));
        assert_eq!(std::fs::metadata(&target).unwrap().ino(), inode);
        // Same ticket + different source version must not be re-used, even if length matches.
        let mut changed = payload.clone();
        changed[0] ^= 1;
        std::fs::write(src.path().join("input.bin"), changed).unwrap();
        let state = ActiveTickets::new();
        state.replace_scoped([ticket.clone()]).await;
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (sent, received) = tokio::join!(
            send_transfer_stream(sender, request()),
            receive_transfer_stream(receiver, registry.clone(), state, Some(&ticket.peer_id))
        );
        assert!(sent.is_err() && received.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), payload);

        // A revoked ticket cannot retrieve even a valid existing receipt.
        std::fs::write(src.path().join("input.bin"), &payload).unwrap();
        let state = ActiveTickets::new();
        state.replace_scoped([]).await;
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (sent, received) = tokio::join!(
            send_transfer_stream(sender, request()),
            receive_transfer_stream(receiver, registry.clone(), state, Some(&ticket.peer_id))
        );
        assert!(sent.is_err() && received.is_err());
        std::fs::remove_file(&target).unwrap();
        let state = ActiveTickets::new();
        state.replace_scoped([ticket.clone()]).await;
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (sent, received) = tokio::join!(
            send_transfer_stream(sender, request()),
            receive_transfer_stream(receiver, registry, state, Some(&ticket.peer_id))
        );
        assert!(sent.is_err() && received.is_err());
        assert!(!target.exists(), "must not resurrect a removed published file");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn scoped_lan_rejects_unscoped_wrong_target_and_overwrite() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let bytes = b"scoped LAN fixture";
        std::fs::write(src.path().join("input.bin"), bytes).unwrap();
        let source_root = crate::confined_fs::ConfinedRoot::open(1, src.path()).unwrap();
        let registry = RootRegistry::new();
        registry
            .register(crate::confined_fs::ConfinedRoot::open(2, dst.path()).unwrap())
            .await;
        let tickets = ActiveTickets::new();
        let ticket = ScopedTransferTicket {
            transfer_id: 910,
            secret: "fixture-secret".into(),
            peer_id: "lan-device:101".into(),
            dest_root_id: 2,
            dest_path: "out.bin".into(),
            size_bytes: Some(bytes.len() as u64),
            expected_sha256: Some(hex_lower(&Sha256::digest(bytes))),
            expires_at_unix: unix_now() + 120,
        };
        let attempt = |state: ActiveTickets, root_id, path: &'static str, secret: &'static str| {
            let registry = registry.clone();
            let source_root = &source_root;
            async move {
                let (sender, receiver) = tokio::io::duplex(128 * 1024);
                tokio::join!(
                    send_transfer_stream(
                        sender,
                        LanSendRequest {
                            peer_addr: "127.0.0.1:0".parse().unwrap(),
                            transfer_id: 910,
                            ticket_secret: secret,
                            source_root,
                            source_rel_path: "input.bin",
                            dest_root_id: root_id,
                            dest_rel_path: path,
                            expected_sha256: None
                        }
                    ),
                    receive_transfer_stream_inner(
                        receiver,
                        registry,
                        state,
                        None,
                        TransferLimits::default().into(),
                        None,
                        true
                    )
                )
            }
        };
        tickets.insert(910, "fixture-secret".into()).await;
        let (a, b) = attempt(tickets.clone(), 2, "out.bin", "fixture-secret").await;
        assert!(a.is_err() && b.is_err());
        tickets.replace_scoped([ticket.clone()]).await;
        for (root, path, secret) in [
            (3, "out.bin", "fixture-secret"),
            (2, "wrong.bin", "fixture-secret"),
            (2, "out.bin", "wrong-secret"),
        ] {
            let (a, b) = attempt(tickets.clone(), root, path, secret).await;
            assert!(a.is_err() && b.is_err());
        }
        let mut wrong = ticket.clone();
        wrong.size_bytes = Some(1);
        tickets.replace_scoped([wrong]).await;
        let (a, b) = attempt(tickets.clone(), 2, "out.bin", "fixture-secret").await;
        assert!(a.is_err() && b.is_err());
        let mut quic = ticket.clone();
        quic.peer_id = "quic-identity".into();
        tickets.replace_scoped([quic]).await;
        let (a, b) = attempt(tickets.clone(), 2, "out.bin", "fixture-secret").await;
        assert!(a.is_err() && b.is_err());
        let mut expired = ticket.clone();
        expired.expires_at_unix = unix_now();
        tickets.replace_scoped([expired]).await;
        let (a, b) = attempt(tickets.clone(), 2, "out.bin", "fixture-secret").await;
        assert!(a.is_err() && b.is_err());
        assert_eq!(std::fs::read_dir(dst.path()).unwrap().count(), 0);
        tickets.replace_scoped([ticket]).await;
        std::fs::write(dst.path().join("out.bin"), b"existing").unwrap();
        let (a, b) = attempt(tickets.clone(), 2, "out.bin", "fixture-secret").await;
        assert!(a.is_err() && b.is_err());
        assert_eq!(std::fs::read(dst.path().join("out.bin")).unwrap(), b"existing");
        std::fs::remove_file(dst.path().join("out.bin")).unwrap();
        let (a, b) = attempt(tickets, 2, "out.bin", "fixture-secret").await;
        a.unwrap();
        b.unwrap();
        assert_eq!(std::fs::read(dst.path().join("out.bin")).unwrap(), bytes);
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn scoped_capacity_denial_and_payload_pacing_are_enforced() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let dest = temp.path().join("dest");
        std::fs::create_dir(&source).unwrap();
        std::fs::create_dir(&dest).unwrap();
        let data = vec![0x51; LAN_CHUNK_SIZE];
        std::fs::write(source.join("input.bin"), &data).unwrap();
        let root = ConfinedRoot::open(1, &source).unwrap();
        let roots = RootRegistry::new();
        roots.register(ConfinedRoot::open(2, &dest).unwrap()).await;
        let tickets = ActiveTickets::new();
        let ticket = ScopedTransferTicket {
            transfer_id: 81,
            secret: "capacity-fixture".into(),
            peer_id: "fixture-peer".into(),
            dest_root_id: 2,
            dest_path: "out.bin".into(),
            size_bytes: Some(data.len() as u64),
            expected_sha256: Some(hex_lower(&Sha256::digest(&data))),
            expires_at_unix: unix_now() + 120,
        };
        tickets.replace_scoped([ticket.clone()]).await;
        let request = || LanSendRequest {
            peer_addr: "127.0.0.1:0".parse().unwrap(),
            transfer_id: ticket.transfer_id,
            ticket_secret: &ticket.secret,
            source_root: &root,
            source_rel_path: "input.bin",
            dest_root_id: ticket.dest_root_id,
            dest_rel_path: &ticket.dest_path,
            expected_sha256: ticket.expected_sha256.as_deref(),
        };
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (sent, received) = tokio::join!(
            send_transfer_stream(sender, request()),
            receive_transfer_stream_limited(
                receiver,
                roots.clone(),
                tickets.clone(),
                Some(&ticket.peer_id),
                TransferLimits {
                    bytes_per_second: 0,
                    min_free_bytes: u64::MAX
                }
            )
        );
        assert!(matches!(sent, Err(MeshError::InsufficientCapacity)));
        assert!(matches!(received, Err(MeshError::InsufficientCapacity)));
        assert!(!dest.join("out.bin").exists());
        let internal = std::fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
        assert_eq!(std::fs::metadata(internal.join("payload")).unwrap().len(), 0);
        // A grant can expire while the sender is pacing a frame. Do not write
        // that frame with an expired lease, and preserve the resumable journal.
        use crate::qos::{AgentQosPolicy, Direction, LaneLimits, LiveQos, PlaybackPressure, RuntimeQos};
        let qos = LiveQos::new(TransferLimits::default());
        qos.apply(AgentQosPolicy {
            revision: 1,
            upload_mib: 8,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: false,
            fleet_mib: 32,
        })
        .unwrap();
        qos.apply_runtime(Some(RuntimeQos {
            revision: 1,
            upload_bps: Some(65536),
            download_bps: Some(65536),
            playback: PlaybackPressure::Idle,
            lease_ttl_ms: 100,
        }))
        .unwrap();
        let prepared = prepare_source(&request()).await.unwrap();
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let (sent, received) = tokio::join!(
            send_prepared_transfer_stream(
                sender,
                request(),
                LaneLimits::Live(qos.clone(), Direction::Upload),
                prepared
            ),
            receive_transfer_stream_limited(
                receiver,
                roots.clone(),
                tickets.clone(),
                Some(&ticket.peer_id),
                TransferLimits::default()
            )
        );
        assert!(matches!(sent, Err(MeshError::PeerNotReady)));
        assert!(received.is_err());
        assert!(!dest.join("out.bin").exists());
        assert_eq!(std::fs::metadata(internal.join("payload")).unwrap().len(), 0);
        let limits = TransferLimits {
            bytes_per_second: 128 * 1024,
            min_free_bytes: 0,
        };
        let (sender, receiver) = tokio::io::duplex(128 * 1024);
        let start = tokio::time::Instant::now();
        let (sent, received) = tokio::join!(
            send_transfer_stream_limited(sender, request(), limits),
            receive_transfer_stream_limited(receiver, roots, tickets, Some(&ticket.peer_id), limits)
        );
        assert_eq!(sent.unwrap().bytes_transferred, data.len() as u64);
        received.unwrap();
        assert!(start.elapsed() >= std::time::Duration::from_millis(500));
        assert_eq!(std::fs::read(dest.join("out.bin")).unwrap(), data);
    }
}

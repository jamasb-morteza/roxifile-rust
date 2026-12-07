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
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, oneshot};

use crate::confined_fs::{RootRegistry, hex_lower};
use crate::{MeshError, MeshResult};

pub const LAN_CHUNK_SIZE: usize = 64 * 1024;
const MAX_CONTROL_FRAME: usize = 64 * 1024;
const MAX_DATA_FRAME: usize = LAN_CHUNK_SIZE + 64;

const FRAME_DATA: u8 = 0x01;
const FRAME_FINISH: u8 = 0x02;
const FRAME_COMPLETE_ACK: u8 = 0x03;

/// Active one-time transfer tickets indexed by `transfer_id`.
#[derive(Clone, Default)]
pub struct ActiveTickets {
    inner: Arc<RwLock<HashMap<i64, String>>>,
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
    ephemeral_pub_b64: String,
    nonce_b64: String,
    ticket_mac_hex: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ServerAccept {
    ok: bool,
    error: Option<String>,
    resume_offset: u64,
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
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else {
                        break;
                    };
                    let roots_clone = roots.clone();
                    let tickets_clone = tickets.clone();
                    tokio::spawn(async move {
                        if let Err(err) = handle_incoming_lan_transfer(stream, roots_clone, tickets_clone).await {
                            tracing::warn!("mesh LAN receive failed: {err}");
                        }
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

async fn handle_incoming_lan_transfer(
    mut stream: TcpStream,
    roots: RootRegistry,
    tickets: ActiveTickets,
) -> MeshResult<()> {
    let hello_bytes = read_frame(&mut stream, MAX_CONTROL_FRAME).await?;
    let hello: ClientHello = serde_json::from_slice(&hello_bytes)?;

    let Some(ticket_secret) = tickets.get(hello.transfer_id).await else {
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
            send_reject(&mut stream, &err.to_string()).await?;
            return Err(err);
        }
    };
    let (final_path, part_path) = match root.part_file_path(&hello.dest_rel_path).await {
        Ok(paths) => paths,
        Err(err) => {
            send_reject(&mut stream, &err.to_string()).await?;
            return Err(err);
        }
    };

    let existing_len = match fs::metadata(&part_path).await {
        Ok(meta) if meta.len() <= hello.file_size => meta.len(),
        _ => 0,
    };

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
        ephemeral_pub_b64: B64.encode(recv_pub.as_ref()),
        nonce_b64: B64.encode(recv_nonce),
        ticket_mac_hex: recv_mac,
    };
    write_frame(&mut stream, &serde_json::to_vec(&accept)?).await?;

    let key = derive_session_key(recv_priv, &sender_pub, &sender_nonce, &recv_nonce, hello.transfer_id)?;

    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&part_path)
        .await?;
    file.set_len(existing_len).await?;

    let mut hasher = Sha256::new();
    if existing_len > 0 {
        file.seek(std::io::SeekFrom::Start(0)).await?;
        let mut buf = [0u8; LAN_CHUNK_SIZE];
        let mut remaining = existing_len;
        while remaining > 0 {
            let want = (remaining as usize).min(buf.len());
            let n = file.read(&mut buf[..want]).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            remaining -= n as u64;
        }
    }
    file.seek(std::io::SeekFrom::Start(existing_len)).await?;

    let mut seq = 0u64;
    let mut total_written = existing_len;
    let finish: FinishPayload = loop {
        let frame = read_frame(&mut stream, MAX_DATA_FRAME).await?;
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
                file.write_all(plain).await?;
                hasher.update(plain);
                total_written = total_written
                    .checked_add(plain.len() as u64)
                    .ok_or_else(|| MeshError::Protocol("file size overflow".to_owned()))?;
            }
            FRAME_FINISH => {
                break serde_json::from_slice(plain)?;
            }
            _ => return Err(MeshError::Protocol("unexpected encrypted frame kind".to_owned())),
        }
    };

    file.flush().await?;
    drop(file);

    let actual_sha = hex_lower(&hasher.finalize());
    if actual_sha != finish.sha256.trim().to_ascii_lowercase() {
        let _ = fs::remove_file(&part_path).await;
        return Err(MeshError::ChecksumMismatch {
            expected: finish.sha256,
            actual: actual_sha,
        });
    }

    fs::rename(&part_path, &final_path).await?;
    tickets.remove(hello.transfer_id).await;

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
    let LanSendRequest {
        peer_addr,
        transfer_id,
        ticket_secret,
        source_root,
        source_rel_path,
        dest_root_id,
        dest_rel_path,
        expected_sha256,
    } = req;
    let source_path = source_root.resolve_existing(source_rel_path).await?;
    let (source_sha, file_size) = source_root.sha256_file(&source_path).await?;
    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty())
        && expected.to_ascii_lowercase() != source_sha
    {
        return Err(MeshError::ChecksumMismatch {
            expected: expected.to_owned(),
            actual: source_sha,
        });
    }

    let mut stream = TcpStream::connect(peer_addr).await?;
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
        ephemeral_pub_b64: B64.encode(sender_pub.as_ref()),
        nonce_b64: B64.encode(sender_nonce),
        ticket_mac_hex: sender_mac,
    };
    write_frame(&mut stream, &serde_json::to_vec(&hello)?).await?;

    let accept_bytes = read_frame(&mut stream, MAX_CONTROL_FRAME).await?;
    let accept: ServerAccept = serde_json::from_slice(&accept_bytes)?;
    if !accept.ok {
        let msg = accept.error.unwrap_or_else(|| "peer rejected transfer".to_owned());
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

    let key = derive_session_key(sender_priv, &recv_pub, &sender_nonce, &recv_nonce, transfer_id)?;
    let mut file = fs::File::open(&source_path).await?;
    file.seek(std::io::SeekFrom::Start(accept.resume_offset)).await?;

    let mut seq = 0u64;
    let mut buf = vec![0u8; LAN_CHUNK_SIZE];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        let mut ciphertext = buf[..n].to_vec();
        encrypt_in_place(&key, seq, frame_aad(transfer_id, FRAME_DATA), &mut ciphertext)?;
        seq = seq
            .checked_add(1)
            .ok_or_else(|| MeshError::Protocol("sequence overflow".to_owned()))?;
        let mut frame = Vec::with_capacity(1 + ciphertext.len());
        frame.push(FRAME_DATA);
        frame.extend_from_slice(&ciphertext);
        write_frame(&mut stream, &frame).await?;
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

async fn send_reject(stream: &mut TcpStream, msg: &str) -> MeshResult<()> {
    let resp = ServerAccept {
        ok: false,
        error: Some(msg.to_owned()),
        resume_offset: 0,
        ephemeral_pub_b64: String::new(),
        nonce_b64: String::new(),
        ticket_mac_hex: String::new(),
    };
    write_frame(stream, &serde_json::to_vec(&resp)?).await
}

async fn write_frame(stream: &mut TcpStream, payload: &[u8]) -> MeshResult<()> {
    let len = u32::try_from(payload.len()).map_err(|_| MeshError::Protocol("frame too large".to_owned()))?;
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(payload).await?;
    Ok(())
}

async fn read_frame(stream: &mut TcpStream, max_len: usize) -> MeshResult<Vec<u8>> {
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
}

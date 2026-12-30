use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use roxifile_mesh_core::confined_fs::{ConfinedRoot, RootRegistry};
use roxifile_mesh_core::lan_discovery::detect_lan_ip_hint;
use roxifile_mesh_core::protocol::{
    ActiveTickets, LanReceiverHandle, LanSendRequest, send_file_over_lan, start_lan_receiver,
};
use tokio::runtime::{Builder, Runtime};

use crate::error::{MobileCoreError, MobileResult};

const DIRECT_LAN_ROOT_ID: i64 = 1;

pub fn detect_lan_ip() -> String {
    detect_lan_ip_hint().to_string()
}

pub fn generate_lan_ticket_secret() -> MobileResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| MobileCoreError::Crypto(format!("random source failed: {err}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn generate_lan_transfer_id() -> MobileResult<i64> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|err| MobileCoreError::Crypto(format!("random source failed: {err}")))?;
    let raw = i64::from_le_bytes(bytes) & 0x001F_FFFF_FFFF_FFFF;
    Ok(raw.max(1))
}

fn validate_lan_params(transfer_id: i64, ticket_secret: &str) -> MobileResult<()> {
    if transfer_id <= 0 {
        return Err(MobileCoreError::InvalidInput(
            "transfer_id must be a positive integer.".to_owned(),
        ));
    }
    let len = ticket_secret.len();
    if !(16..=256).contains(&len) || ticket_secret.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(MobileCoreError::InvalidInput(
            "ticket_secret must be 16..=256 printable non-whitespace characters.".to_owned(),
        ));
    }
    Ok(())
}

/// Encrypted direct LAN TCP receiver backed by `roxifile_mesh_core::protocol::start_lan_receiver`.
/// Strictly confined to `inbox_dir` with zero central server payload relay.
pub struct DirectLanReceiver {
    pub local_addr: SocketAddr,
    pub ip_hint: String,
    pub transfer_id: i64,
    pub ticket_secret: String,
    pub inbox_dir: PathBuf,
    handle: Mutex<Option<LanReceiverHandle>>,
    runtime: Option<Runtime>,
}

impl DirectLanReceiver {
    pub fn start(
        inbox_dir: impl Into<PathBuf>,
        transfer_id: i64,
        ticket_secret: String,
        bind_port: u16,
    ) -> MobileResult<Self> {
        validate_lan_params(transfer_id, &ticket_secret)?;
        let inbox_dir = inbox_dir.into();
        fs::create_dir_all(&inbox_dir)?;

        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|err| MobileCoreError::Storage(format!("failed to start LAN runtime: {err}")))?;

        let root = ConfinedRoot::open(DIRECT_LAN_ROOT_ID, &inbox_dir)
            .map_err(|err| MobileCoreError::InvalidInput(err.to_string()))?;
        let roots = RootRegistry::new();
        let tickets = ActiveTickets::new();
        let secret_copy = ticket_secret.clone();
        let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), bind_port);

        let receiver_handle = runtime
            .block_on(async move {
                roots.register(root).await;
                tickets.insert(transfer_id, secret_copy).await;
                start_lan_receiver(bind_addr, roots, tickets).await
            })
            .map_err(|err| MobileCoreError::Storage(format!("failed to bind LAN receiver: {err}")))?;

        let local_addr = receiver_handle.local_addr;
        let ip_hint = detect_lan_ip_hint().to_string();

        Ok(Self {
            local_addr,
            ip_hint,
            transfer_id,
            ticket_secret,
            inbox_dir,
            handle: Mutex::new(Some(receiver_handle)),
            runtime: Some(runtime),
        })
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.handle.lock()
            && let Some(mut handle) = guard.take()
        {
            handle.shutdown();
        }
    }
}

impl Drop for DirectLanReceiver {
    fn drop(&mut self) {
        self.stop();
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}

/// Streams a confined local file over direct encrypted LAN TCP to a peer receiver.
pub fn send_direct_lan_file(
    peer_addr: &str,
    transfer_id: i64,
    ticket_secret: &str,
    source_dir: &Path,
    source_rel_path: &str,
    dest_rel_path: &str,
    expected_sha256: Option<&str>,
) -> MobileResult<(u64, String)> {
    validate_lan_params(transfer_id, ticket_secret)?;
    let addr: SocketAddr = peer_addr
        .trim()
        .parse()
        .map_err(|_| MobileCoreError::InvalidInput("peer_addr must be a valid host:port socket address.".to_owned()))?;
    let source_root = ConfinedRoot::open(DIRECT_LAN_ROOT_ID, source_dir)
        .map_err(|err| MobileCoreError::InvalidInput(err.to_string()))?;

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| MobileCoreError::Storage(format!("failed to start LAN sender runtime: {err}")))?;

    let outcome = runtime
        .block_on(async move {
            send_file_over_lan(LanSendRequest {
                peer_addr: addr,
                transfer_id,
                ticket_secret,
                source_root: &source_root,
                source_rel_path,
                dest_root_id: DIRECT_LAN_ROOT_ID,
                dest_rel_path,
                expected_sha256,
            })
            .await
        })
        .map_err(|err| MobileCoreError::Storage(format!("LAN transfer failed: {err}")))?;

    Ok((outcome.bytes_transferred, outcome.verified_sha256))
}

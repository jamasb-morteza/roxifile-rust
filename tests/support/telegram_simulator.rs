//! Test-only loopback RPC simulator. Not a Telegram wire-protocol implementation.
//! No credentials, real accounts, external sockets or production code paths.
use app::domains::{
    telegram::{
        provider::UploadBinding,
        publication::{MessageLocator, PublicationTransport, PublishRequest, RemoteDocument},
    },
    transfers::{
        FileSize,
        durable::pipeline::{PartTransport, PartUpload, SendError},
    },
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    net::SocketAddr,
    os::unix::fs::FileExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
};

pub const PART: usize = 512 * 1024;
const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_HEADER: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    FloodOnce,
    FloodOnceLong,
    FloodMixedLong,
    FloodPublicationReply,
    FloodVerificationOnce,
    DcMigrationPart,
    DcMigrationPublication,
    DcMigrationVerification,
    InvalidSessionPart,
    InvalidSessionPublication,
    InvalidSessionVerification,
    AuthenticationPart,
    AuthenticationPublication,
    AuthenticationVerification,
    TemporaryOnce,
    TemporaryAlways,
    TemporaryVerificationOnce,
    TemporaryVerificationAlways,
    TemporaryPublicationReply,
    LostPartAck,
    TruncatedPartAck,
    TruncatedPublicationAck,
    DestinationNotReady,
    DestinationFloodWait,
    LostPublicationAck,
    CorruptDownload,
    ExpiredParts,
    MissingUploadPart,
    MissingPartAndLostAck,
    LostDeleteAck,
    DeleteStillPresent,
    AbsenceError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceFault {
    ExpiresOnce,
    AlwaysExpired,
    ReplacedOnRefresh,
    Invalid,
    FloodOnRefresh,
}

#[derive(Serialize, Deserialize, Debug)]
enum Request {
    Preflight,
    Save {
        file: i64,
        index: u32,
        count: u32,
        total: u64,
        part_size: u32,
        big: bool,
    },
    Publish {
        file: i64,
        random: i64,
        count: u32,
        total: u64,
        md5: String,
        filename: String,
        caption: String,
        big: bool,
    },
    Delete {
        message: i32,
    },
    Absent {
        message: i32,
    },
    Inspect {
        message: i32,
    },
    Read {
        message: i32,
        offset: i64,
    },
}
#[derive(Serialize, Deserialize, Debug)]
enum Reply {
    Ok,
    Flood(u32),
    Temporary,
    Authentication,
    InvalidSession,
    DcMigration(i32),
    MissingPart(u32),
    ReferenceExpired,
    InvalidReference,
    Rejected,
    Published(i32),
    Document {
        message: i32,
        document: i64,
        total: u64,
        filename: String,
        caption: String,
    },
    Bytes,
    Absent,
    Present,
}
struct State {
    upload: Option<(i64, u32, u64, bool)>,
    storage: File,
    parts: Vec<bool>,
    publication: Option<(i64, String, String)>,
    fault_used: bool,
    sends: usize,
    publishes: usize,
    preflights: usize,
    deletes: usize,
    read_offsets: Vec<i64>,
    inspect_calls: usize,
    temporary_inspect_used: bool,
    truncate_read_at: Option<i64>,
    reference_fault: Option<ReferenceFault>,
    reference_expired_at: Option<usize>,
    acknowledgements: Vec<u32>,
    save_observations: Vec<(i64, u32, u32, usize, bool)>,
    message_id: i32,
}
impl State {
    fn new(message_id: i32) -> io::Result<Self> {
        Ok(Self {
            message_id,
            upload: None,
            storage: tempfile::tempfile()?,
            parts: Vec::new(),
            publication: None,
            fault_used: false,
            sends: 0,
            publishes: 0,
            preflights: 0,
            deletes: 0,
            read_offsets: vec![],
            inspect_calls: 0,
            temporary_inspect_used: false,
            truncate_read_at: None,
            reference_fault: None,
            reference_expired_at: None,
            acknowledgements: Vec::new(),
            save_observations: Vec::new(),
        })
    }

    fn part_bytes(&self, index: usize) -> io::Result<Vec<u8>> {
        let (_, _, total, _) = self.upload.ok_or_else(|| io::Error::other("no upload"))?;
        if self.parts.get(index) != Some(&true) {
            return Err(io::Error::other("part absent"));
        }
        let offset = index as u64 * PART as u64;
        let mut bytes = vec![0; (total - offset).min(PART as u64) as usize];
        self.storage.read_exact_at(&mut bytes, offset)?;
        Ok(bytes)
    }
}

/// A deterministic shared-rate service model, not kernel traffic shaping.
/// All saves and reads on this simulator share a single serialized byte budget.
#[derive(Clone, Copy, Debug)]
pub struct LinkProfile {
    pub delay: Duration,
    pub bytes_per_second: Option<std::num::NonZeroU64>,
}
impl LinkProfile {
    pub fn limited(delay: Duration, bytes_per_second: u64) -> io::Result<Self> {
        Ok(Self {
            delay,
            bytes_per_second: Some(
                std::num::NonZeroU64::new(bytes_per_second).ok_or_else(|| io::Error::other("zero rate"))?,
            ),
        })
    }
}
struct SharedLink {
    profile: LinkProfile,
    available: tokio::sync::Mutex<()>,
    bytes: std::sync::atomic::AtomicU64,
}
impl SharedLink {
    async fn transmit(&self, bytes: usize) {
        if let Some(rate) = self.profile.bytes_per_second {
            let _slot = self.available.lock().await;
            tokio::time::sleep(Duration::from_secs_f64(bytes as f64 / rate.get() as f64)).await;
        }
        self.bytes.fetch_add(bytes as u64, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Metrics {
    active: AtomicUsize,
    peak: AtomicUsize,
    save_gate: Mutex<Option<Arc<SaveGate>>>,
}

/// One-shot test barrier at the actual TCP request/response boundary.
#[derive(Default)]
pub struct SaveGate {
    pub arrived: tokio::sync::Notify,
    pub release: tokio::sync::Notify,
}
struct Active<'a>(&'a Metrics);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn write_frame<T: Serialize>(s: &mut TcpStream, header: &T, data: &[u8]) -> io::Result<()> {
    let h = serde_json::to_vec(header).map_err(io::Error::other)?;
    if h.len() > MAX_HEADER || data.len() > PART {
        return Err(io::Error::other("oversize frame"));
    }
    s.write_u32(h.len() as u32).await?;
    s.write_all(&h).await?;
    s.write_u32(data.len() as u32).await?;
    s.write_all(data).await?;
    Ok(())
}
async fn read_frame<T: serde::de::DeserializeOwned>(s: &mut TcpStream) -> io::Result<(T, Vec<u8>)> {
    let n = s.read_u32().await? as usize;
    if n == 0 || n > MAX_HEADER {
        return Err(io::Error::other("invalid header length"));
    }
    let mut h = vec![0; n];
    s.read_exact(&mut h).await?;
    let n = s.read_u32().await? as usize;
    if n > PART {
        return Err(io::Error::other("oversize payload"));
    }
    let mut b = vec![0; n];
    s.read_exact(&mut b).await?;
    Ok((serde_json::from_slice(&h).map_err(io::Error::other)?, b))
}

pub struct Simulator {
    addr: SocketAddr,
    scope: String,
    binding: UploadBinding,
    state: Arc<Mutex<State>>,
    metrics: Arc<Metrics>,
    link: Arc<SharedLink>,
    task: JoinHandle<()>,
}
impl Drop for Simulator {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Simulator {
    pub async fn start(binding: UploadBinding, delay: Duration, fault: Fault) -> io::Result<Self> {
        Self::start_profile(
            binding,
            LinkProfile {
                delay,
                bytes_per_second: None,
            },
            fault,
        )
        .await
    }
    pub async fn start_profile(binding: UploadBinding, profile: LinkProfile, fault: Fault) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let addr = listener.local_addr()?;
        let message_id = i32::try_from(binding.transfer.get())
            .ok()
            .and_then(|id| id.checked_add(100))
            .ok_or_else(|| io::Error::other("simulated message ID overflow"))?;
        let state = Arc::new(Mutex::new(State::new(message_id)?));
        let link = Arc::new(SharedLink {
            profile,
            available: tokio::sync::Mutex::new(()),
            bytes: std::sync::atomic::AtomicU64::new(0),
        });
        let server_link = link.clone();
        let metrics = Arc::new(Metrics::default());
        let shared = state.clone();
        let stats = metrics.clone();
        let task = tokio::spawn(async move {
            let mut tasks = JoinSet::new();
            loop {
                // At most eight accepted connections/handlers. Kernel backlog
                // supplies backpressure instead of unbounded spawned work.
                if tasks.len() >= 8 {
                    let _ = tasks.join_next().await;
                    continue;
                }
                tokio::select! {
                    accepted=listener.accept()=>{
                        let Ok((socket,_))=accepted else {break;};
                        let state=shared.clone();let metrics=stats.clone();let link=server_link.clone();
                        tasks.spawn(async move {let _=tokio::time::timeout(Duration::from_secs(5),handle(socket,state,metrics,link,fault)).await;});
                    }
                    _=tasks.join_next(),if !tasks.is_empty()=>{}
                }
            }
        });
        Ok(Self {
            addr,
            scope: binding.scope(),
            binding,
            state,
            metrics,
            link,
            task,
        })
    }
    async fn call(&self, req: Request, data: &[u8]) -> io::Result<(Reply, Vec<u8>)> {
        let mut s = TcpStream::connect(self.addr).await?;
        s.set_nodelay(true)?;
        write_frame(&mut s, &req, data).await?;
        read_frame(&mut s).await
    }
    pub fn message_id(&self) -> i32 {
        self.state.lock().unwrap().message_id
    }

    pub fn address(&self) -> SocketAddr {
        self.addr
    }
    pub fn hold_next_save(&self) -> Arc<SaveGate> {
        let gate = Arc::new(SaveGate::default());
        let mut slot = self.metrics.save_gate.lock().unwrap();
        assert!(slot.is_none());
        *slot = Some(gate.clone());
        gate
    }
    pub fn peak(&self) -> usize {
        self.metrics.peak.load(Ordering::SeqCst)
    }
    pub fn transmitted_bytes(&self) -> u64 {
        self.link.bytes.load(Ordering::SeqCst)
    }
    pub fn file_id(&self) -> Option<i64> {
        self.state.lock().unwrap().upload.map(|upload| upload.0)
    }

    pub fn sends(&self) -> usize {
        self.state.lock().unwrap().sends
    }
    pub fn read_offsets(&self) -> Vec<i64> {
        self.state.lock().unwrap().read_offsets.clone()
    }
    pub fn arm_reference_fault(&self, fault: ReferenceFault) {
        let mut st = self.state.lock().unwrap();
        st.reference_fault = Some(fault);
        st.reference_expired_at = None;
    }
    pub fn arm_truncated_read(&self, offset: i64) {
        let mut st = self.state.lock().unwrap();
        assert!(st.truncate_read_at.is_none());
        st.truncate_read_at = Some(offset);
    }
    pub fn inspect_calls(&self) -> usize {
        self.state.lock().unwrap().inspect_calls
    }
    pub fn preflights(&self) -> usize {
        self.state.lock().unwrap().preflights
    }
    pub fn publishes(&self) -> usize {
        self.state.lock().unwrap().publishes
    }
    pub fn change_fixture_caption(&self, caption: String) -> String {
        let mut state = self.state.lock().unwrap();
        let (_, _, existing) = state.publication.as_mut().expect("published fixture");
        std::mem::replace(existing, caption)
    }
    pub fn remove_fixture_message(&self) {
        self.state.lock().unwrap().publication = None;
    }
    pub fn corrupt_fixture_content(&self) -> io::Result<()> {
        let state = self.state.lock().unwrap();
        let mut byte = [0];
        state.storage.read_exact_at(&mut byte, 0)?;
        byte[0] ^= 1;
        state.storage.write_all_at(&byte, 0)
    }
    pub fn deletes(&self) -> usize {
        self.state.lock().unwrap().deletes
    }
    /// Actual TCP save requests: file ID, index, count, byte length, big flag.
    pub fn save_observations(&self) -> Vec<(i64, u32, u32, usize, bool)> {
        self.state.lock().unwrap().save_observations.clone()
    }

    pub fn acknowledged_order(&self) -> Vec<u32> {
        self.state.lock().unwrap().acknowledgements.clone()
    }
}

async fn handle(
    mut s: TcpStream,
    state: Arc<Mutex<State>>,
    metrics: Arc<Metrics>,
    link: Arc<SharedLink>,
    fault: Fault,
) -> io::Result<()> {
    s.set_nodelay(true)?;
    let (req, data) = read_frame::<Request>(&mut s).await?;
    let delay = link.profile.delay;
    if let Request::Save {
        file,
        index,
        count,
        big,
        ..
    } = &req
    {
        let active = metrics.active.fetch_add(1, Ordering::SeqCst) + 1;
        metrics.peak.fetch_max(active, Ordering::SeqCst);
        let _active = Active(&metrics);
        let gate = metrics.save_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.arrived.notify_one();
            gate.release.notified().await;
        }
        // Every even part has twice the deterministic latency. Odd parts
        // may ACK first even when sent later. Delay is per RPC, not link bandwidth.
        tokio::time::sleep(if index % 2 == 0 { delay * 2 } else { delay }).await;
        link.transmit(data.len()).await;
        let part_index = *index;
        let reply = {
            let mut st = state.lock().unwrap();
            st.sends += 1;
            st.save_observations.push((*file, *index, *count, data.len(), *big));
            if matches!(fault, Fault::FloodOnce | Fault::FloodOnceLong) && *index == 0 && !st.fault_used {
                st.fault_used = true;
                Some(Reply::Flood(if fault == Fault::FloodOnceLong { 180 } else { 1 }))
            } else if fault == Fault::FloodMixedLong && *index == 0 {
                Some(Reply::Flood(172800))
            } else if matches!(fault, Fault::MissingUploadPart | Fault::MissingPartAndLostAck) && *index == 1 {
                Some(Reply::MissingPart(0))
            } else if fault == Fault::DcMigrationPart && *index == 1 {
                Some(Reply::DcMigration(4))
            } else if fault == Fault::InvalidSessionPart && *index == 1 {
                Some(Reply::InvalidSession)
            } else if fault == Fault::AuthenticationPart && *index == 1 {
                Some(Reply::Authentication)
            } else if fault == Fault::TemporaryAlways
                || (fault == Fault::TemporaryOnce && *index == 0 && !st.fault_used)
            {
                st.fault_used = true;
                Some(Reply::Temporary)
            } else {
                save(&mut st, req, data, fault)
            }
        };
        if let Some(reply) = reply {
            if fault == Fault::TruncatedPartAck && part_index == 0 && matches!(reply, Reply::Ok) {
                // Length prefix plus only one byte of a valid ACK header.
                let header = serde_json::to_vec(&reply).map_err(io::Error::other)?;
                s.write_u32(header.len() as u32).await?;
                s.write_all(&header[..1]).await?;
                s.shutdown().await?;
                return Ok(());
            }
            write_frame(&mut s, &reply, &[]).await?;
        }
        return Ok(());
    }
    tokio::time::sleep(delay).await;
    let (reply, bytes, truncate) = {
        let mut st = state.lock().unwrap();
        let truncate = matches!(&req,Request::Read{offset,..} if st.truncate_read_at==Some(*offset));
        if truncate {
            st.truncate_read_at = None;
        }
        let (reply, bytes) = other(&mut st, req, fault);
        (reply, bytes, truncate)
    };
    if let Some(reply) = reply {
        if fault == Fault::TruncatedPublicationAck && matches!(reply, Reply::Published(_)) {
            let header = serde_json::to_vec(&reply).map_err(io::Error::other)?;
            s.write_u32(header.len() as u32).await?;
            s.write_all(&header[..header.len() / 2]).await?;
            s.shutdown().await?;
            return Ok(());
        }
        if truncate && matches!(reply, Reply::Bytes) && bytes.len() > 1 {
            let header = serde_json::to_vec(&reply).map_err(io::Error::other)?;
            s.write_u32(header.len() as u32).await?;
            s.write_all(&header).await?;
            s.write_u32(bytes.len() as u32).await?;
            let partial = bytes.len() / 2;
            link.transmit(partial).await;
            s.write_all(&bytes[..partial]).await?;
            s.shutdown().await?;
            return Ok(());
        }
        if !bytes.is_empty() {
            link.transmit(bytes.len()).await;
        }
        write_frame(&mut s, &reply, &bytes).await?;
    }
    Ok(())
}

fn save(st: &mut State, req: Request, data: Vec<u8>, fault: Fault) -> Option<Reply> {
    let Request::Save {
        file,
        index,
        count,
        total,
        part_size,
        big,
    } = req
    else {
        return Some(Reply::Rejected);
    };
    if file == 0
        || total == 0
        || total > MAX_FILE as u64
        || part_size as usize != PART
        || count as u64 != total.div_ceil(PART as u64)
        || index >= count
        || big != (total > 10 * 1024 * 1024)
    {
        return Some(Reply::Rejected);
    }
    let offset = u64::from(index) * PART as u64;
    if data.len() as u64 != (total - offset).min(PART as u64) {
        return Some(Reply::Rejected);
    }
    let identity = (file, count, total, big);
    if st.upload.is_none() {
        st.upload = Some(identity);
        st.parts.resize(count as usize, false);
    }
    if st.upload != Some(identity) {
        return Some(Reply::Rejected);
    }
    if st.parts[index as usize] && st.part_bytes(index as usize).ok().as_ref() != Some(&data) {
        return Some(Reply::Rejected);
    }
    if st.storage.write_all_at(&data, offset).is_err() {
        return Some(Reply::Rejected);
    }
    st.parts[index as usize] = true;
    if ((fault == Fault::LostPartAck && index == 0)
        || (fault == Fault::FloodMixedLong && index == 1)
        || (fault == Fault::MissingPartAndLostAck && index == 2))
        && !st.fault_used
    {
        st.fault_used = true;
        return None;
    }
    st.acknowledgements.push(index);
    Some(Reply::Ok)
}
fn other(st: &mut State, req: Request, fault: Fault) -> (Option<Reply>, Vec<u8>) {
    let rejected = || (Some(Reply::Rejected), vec![]);
    if matches!(req, Request::Preflight) {
        st.preflights += 1;
        return (
            Some(match fault {
                Fault::DestinationNotReady => Reply::Rejected,
                Fault::DestinationFloodWait => Reply::Flood(180),
                _ => Reply::Ok,
            }),
            vec![],
        );
    }
    let Some((file, count, total, big)) = st.upload else {
        return rejected();
    };
    match req {
        Request::Publish {
            file: fid,
            random,
            count: c,
            total: n,
            md5,
            filename,
            caption,
            big: is_big,
        } => {
            st.publishes += 1;
            if fid != file || c != count || n != total || is_big != big || random == 0 {
                return rejected();
            }
            if fault == Fault::ExpiredParts {
                st.parts[0] = false;
                return (Some(Reply::MissingPart(0)), vec![]);
            }
            if st.parts.iter().any(|present| !present) {
                return rejected();
            }
            if !big {
                let mut hash = md5::Context::new();
                for index in 0..st.parts.len() {
                    let Ok(bytes) = st.part_bytes(index) else {
                        return rejected();
                    };
                    hash.consume(bytes);
                }
                if format!("{:x}", hash.finalize()) != md5 {
                    return rejected();
                }
            }
            if let Some((r, f, c)) = &st.publication {
                if (*r, f, c) != (random, &filename, &caption) {
                    return rejected();
                }
            } else {
                st.publication = Some((random, filename, caption));
            }
            if fault == Fault::LostPublicationAck && !st.fault_used {
                st.fault_used = true;
                return (None, vec![]);
            }
            if fault == Fault::FloodPublicationReply {
                return (Some(Reply::Flood(180)), vec![]);
            }
            if fault == Fault::DcMigrationPublication {
                return (Some(Reply::DcMigration(4)), vec![]);
            }
            if fault == Fault::InvalidSessionPublication {
                return (Some(Reply::InvalidSession), vec![]);
            }
            if fault == Fault::AuthenticationPublication {
                return (Some(Reply::Authentication), vec![]);
            }
            if fault == Fault::TemporaryPublicationReply {
                return (Some(Reply::Temporary), vec![]);
            }
            (Some(Reply::Published(st.message_id)), vec![])
        }
        Request::Delete { message } if message == st.message_id && st.publication.is_some() => {
            st.deletes += 1;
            if fault != Fault::DeleteStillPresent {
                st.publication = None;
            }
            if fault == Fault::LostDeleteAck {
                return (None, vec![]);
            }
            (Some(Reply::Ok), vec![])
        }
        Request::Absent { message } if message == st.message_id => {
            if fault == Fault::AbsenceError {
                return rejected();
            }
            (
                Some(if st.publication.is_none() {
                    Reply::Absent
                } else {
                    Reply::Present
                }),
                vec![],
            )
        }
        Request::Inspect { message } if message == st.message_id => {
            st.inspect_calls += 1;
            let expired = st.reference_expired_at.is_some();
            if expired && st.reference_fault == Some(ReferenceFault::FloodOnRefresh) {
                return (Some(Reply::Flood(180)), vec![]);
            }
            if fault == Fault::TemporaryVerificationOnce && !st.temporary_inspect_used {
                st.temporary_inspect_used = true;
                return (Some(Reply::Temporary), vec![]);
            }
            let Some((_, filename, caption)) = &st.publication else {
                return rejected();
            };
            (
                Some(Reply::Document {
                    message: st.message_id,
                    document: if expired && st.reference_fault == Some(ReferenceFault::ReplacedOnRefresh) {
                        203
                    } else {
                        202
                    },
                    total,
                    filename: filename.clone(),
                    caption: caption.clone(),
                }),
                vec![],
            )
        }
        Request::Read { message, offset }
            if message == st.message_id
                && st.publication.is_some()
                && offset >= 0
                && (offset as u64) < total
                && (offset as usize).is_multiple_of(PART) =>
        {
            st.read_offsets.push(offset);
            if offset == PART as i64 {
                match st.reference_fault {
                    Some(ReferenceFault::Invalid) => return (Some(Reply::InvalidReference), vec![]),
                    Some(ReferenceFault::AlwaysExpired) => return (Some(Reply::ReferenceExpired), vec![]),
                    Some(
                        ReferenceFault::ExpiresOnce
                        | ReferenceFault::ReplacedOnRefresh
                        | ReferenceFault::FloodOnRefresh,
                    ) => {
                        let first = *st.reference_expired_at.get_or_insert(st.inspect_calls);
                        // Reading again with no intervening inspection still fails.
                        if st.inspect_calls == first {
                            return (Some(Reply::ReferenceExpired), vec![]);
                        }
                    }
                    None => {}
                }
            }

            if fault == Fault::DcMigrationVerification && offset == PART as i64 {
                return (Some(Reply::DcMigration(4)), vec![]);
            }
            if fault == Fault::InvalidSessionVerification && offset == PART as i64 {
                return (Some(Reply::InvalidSession), vec![]);
            }
            if fault == Fault::AuthenticationVerification && offset == PART as i64 {
                return (Some(Reply::Authentication), vec![]);
            }
            if fault == Fault::FloodVerificationOnce && offset == PART as i64 && !st.fault_used {
                st.fault_used = true;
                return (Some(Reply::Flood(120)), vec![]);
            }
            if offset == PART as i64
                && (fault == Fault::TemporaryVerificationAlways
                    || (fault == Fault::TemporaryVerificationOnce && !st.fault_used))
            {
                st.fault_used = true;
                return (Some(Reply::Temporary), vec![]);
            }
            let Ok(mut data) = st.part_bytes(offset as usize / PART) else {
                return rejected();
            };
            if fault == Fault::CorruptDownload && offset == 0 {
                data[0] ^= 1;
            }
            (Some(Reply::Bytes), data)
        }
        _ => rejected(),
    }
}
/// Independent client used by the real crash-test subprocess.
pub struct SimulatorClient {
    addr: SocketAddr,
    proxy: Option<SocketAddr>,
    scope: String,
    binding: UploadBinding,
}
impl SimulatorClient {
    pub fn new(addr: SocketAddr, binding: UploadBinding) -> io::Result<Self> {
        if !addr.ip().is_loopback() {
            return Err(io::Error::other("simulator requires loopback"));
        }
        Ok(Self {
            addr,
            proxy: None,
            scope: binding.scope(),
            binding,
        })
    }

    async fn call(&self, req: Request, data: &[u8]) -> io::Result<(Reply, Vec<u8>)> {
        let mut socket = if let Some(proxy) = self.proxy {
            tokio_socks::tcp::Socks5Stream::connect(proxy, self.addr)
                .await
                .map_err(io::Error::other)?
                .into_inner()
        } else {
            TcpStream::connect(self.addr).await?
        };
        socket.set_nodelay(true)?;
        write_frame(&mut socket, &req, data).await?;
        read_frame(&mut socket).await
    }
    pub fn via_proxy(proxy: SocketAddr, destination: SocketAddr, binding: UploadBinding) -> io::Result<Self> {
        if !proxy.ip().is_loopback() {
            return Err(io::Error::other("simulator proxy requires loopback"));
        }
        let mut client = Self::new(destination, binding)?;
        client.proxy = Some(proxy);
        Ok(client)
    }
}
impl PartTransport for Simulator {
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn send(&self, p: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
        SimulatorClient {
            addr: self.addr,
            proxy: None,
            scope: self.scope.clone(),
            binding: self.binding,
        }
        .send(p, data)
        .await
    }
}
impl PartTransport for SimulatorClient {
    fn proxied(&self) -> bool {
        self.proxy.is_some()
    }
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn send(&self, p: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
        let mut socket = if let Some(proxy) = self.proxy {
            tokio_socks::tcp::Socks5Stream::connect(proxy, self.addr)
                .await
                .map_err(|_| SendError::ProxyBeforeDispatch)?
                .into_inner()
        } else {
            TcpStream::connect(self.addr)
                .await
                .map_err(|_| SendError::NetworkBeforeDispatch)?
        };
        socket.set_nodelay(true).map_err(|_| {
            if self.proxied() {
                SendError::ProxyBeforeDispatch
            } else {
                SendError::NetworkBeforeDispatch
            }
        })?;
        let request = Request::Save {
            file: p.file_id,
            index: p.index.get(),
            count: p.part_count,
            total: p.total_bytes.get(),
            part_size: p.part_size,
            big: p.total_bytes.get() > 10 * 1024 * 1024,
        };
        // Once any frame write is attempted, errors are ambiguous.
        match async {
            write_frame(&mut socket, &request, &data).await?;
            read_frame::<Reply>(&mut socket).await
        }
        .await
        {
            Ok((Reply::Ok, _)) => Ok(()),
            Ok((Reply::Flood(seconds), _)) => Err(SendError::RateLimited(seconds)),
            Ok((Reply::Authentication, _)) => Err(SendError::AuthenticationRequired),
            Ok((Reply::InvalidSession, _)) => Err(SendError::InvalidSession),
            Ok((Reply::DcMigration(dc), _)) => Err(SendError::DcMigration(Some(dc))),
            Ok((Reply::MissingPart(index), _)) => Err(SendError::MissingMultipartPart(index)),
            Ok((Reply::Temporary, _)) => Err(SendError::Temporary),
            Ok(_) => Err(SendError::Rejected),
            Err(_) if self.proxied() => Err(SendError::ProxyUncertain),
            Err(_) => Err(SendError::NetworkUncertain),
        }
    }
}
impl PublicationTransport for Simulator {
    type Location = i32;
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn preflight(&self) -> laravel::Result<()> {
        SimulatorClient::new(self.addr, self.binding)?.preflight().await
    }
    async fn publish(&self, r: &PublishRequest) -> laravel::Result<i32> {
        SimulatorClient::new(self.addr, self.binding)?.publish(r).await
    }
    async fn inspect(&self, message: i32) -> laravel::Result<RemoteDocument<i32>> {
        SimulatorClient::new(self.addr, self.binding)?.inspect(message).await
    }
    async fn read_chunk(&self, message: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        SimulatorClient::new(self.addr, self.binding)?
            .read_chunk(message, offset)
            .await
    }
}

impl PublicationTransport for SimulatorClient {
    type Location = i32;
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn preflight(&self) -> laravel::Result<()> {
        match self.call(Request::Preflight, &[]).await? {
            (Reply::Ok, _) => Ok(()),
            (Reply::Flood(seconds), _) => {
                Err(app::domains::telegram::publication::RemoteReadError::RateLimited(seconds).into())
            }
            _ => Err(io::Error::other("simulator destination unavailable").into()),
        }
    }
    async fn publish(&self, r: &PublishRequest) -> laravel::Result<i32> {
        match self
            .call(
                Request::Publish {
                    file: r.file_id,
                    random: r.random_id,
                    count: r.parts,
                    total: r.size.get(),
                    md5: r.md5.clone(),
                    filename: r.filename.clone(),
                    caption: r.caption.clone(),
                    big: r.size.get() > 10 * 1024 * 1024,
                },
                &[],
            )
            .await?
        {
            (Reply::Published(id), _) => Ok(id),
            (Reply::MissingPart(index), _) => Err(app::domains::telegram::rpc::MissingMultipartPart { index }.into()),
            (Reply::Flood(seconds), _) => {
                Err(app::domains::telegram::publication::RemoteReadError::RateLimited(seconds).into())
            }
            (Reply::Authentication, _) => Err(app::domains::telegram::rpc::AuthenticationRequired.into()),
            (Reply::InvalidSession, _) => Err(app::domains::telegram::rpc::InvalidSession.into()),
            (Reply::DcMigration(dc), _) => {
                Err(app::domains::telegram::rpc::DcMigrationRequired { target: Some(dc) }.into())
            }
            (Reply::Temporary, _) => Err(app::domains::telegram::rpc::TemporaryRpcFailure.into()),
            (Reply::ReferenceExpired, _) => Err(app::domains::telegram::publication::FileReferenceExpired.into()),
            (Reply::InvalidReference, _) => Err(app::domains::telegram::publication::InvalidFileReference.into()),
            _ => Err(io::Error::other("simulator refused publication").into()),
        }
    }
    async fn inspect(&self, message: i32) -> laravel::Result<RemoteDocument<i32>> {
        match self.call(Request::Inspect { message }, &[]).await? {
            (
                Reply::Document {
                    message,
                    document,
                    total,
                    filename,
                    caption,
                },
                _,
            ) => Ok(RemoteDocument {
                locator: MessageLocator {
                    destination: self.binding.destination,
                    account_id: self.binding.account_id,
                    message_id: message,
                    document_id: document,
                    dc_id: self.binding.dc_id,
                },
                size: FileSize::new(total)?,
                filename,
                caption,
                location: message,
            }),
            (Reply::Flood(seconds), _) => {
                Err(app::domains::telegram::publication::RemoteReadError::RateLimited(seconds).into())
            }
            (Reply::Authentication, _) => Err(app::domains::telegram::rpc::AuthenticationRequired.into()),
            (Reply::InvalidSession, _) => Err(app::domains::telegram::rpc::InvalidSession.into()),
            (Reply::DcMigration(dc), _) => {
                Err(app::domains::telegram::rpc::DcMigrationRequired { target: Some(dc) }.into())
            }
            (Reply::Temporary, _) => Err(app::domains::telegram::rpc::TemporaryRpcFailure.into()),
            (Reply::ReferenceExpired, _) => Err(app::domains::telegram::publication::FileReferenceExpired.into()),
            (Reply::InvalidReference, _) => Err(app::domains::telegram::publication::InvalidFileReference.into()),
            _ => Err(io::Error::other("simulator message missing").into()),
        }
    }
    async fn read_chunk(&self, message: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        match self
            .call(
                Request::Read {
                    message: *message,
                    offset,
                },
                &[],
            )
            .await?
        {
            (Reply::Bytes, data) => Ok(data),
            (Reply::Flood(seconds), _) => {
                Err(app::domains::telegram::publication::RemoteReadError::RateLimited(seconds).into())
            }
            (Reply::Authentication, _) => Err(app::domains::telegram::rpc::AuthenticationRequired.into()),
            (Reply::InvalidSession, _) => Err(app::domains::telegram::rpc::InvalidSession.into()),
            (Reply::DcMigration(dc), _) => {
                Err(app::domains::telegram::rpc::DcMigrationRequired { target: Some(dc) }.into())
            }
            (Reply::Temporary, _) => Err(app::domains::telegram::rpc::TemporaryRpcFailure.into()),
            (Reply::ReferenceExpired, _) => Err(app::domains::telegram::publication::FileReferenceExpired.into()),
            (Reply::InvalidReference, _) => Err(app::domains::telegram::publication::InvalidFileReference.into()),
            _ => Err(io::Error::other("simulator range missing").into()),
        }
    }
}

impl app::domains::telegram::deletion::DeletionTransport for Simulator {
    async fn delete_message(&self, id: i32) -> laravel::Result<()> {
        match self.call(Request::Delete { message: id }, &[]).await? {
            (Reply::Ok, _) => Ok(()),
            _ => Err(io::Error::other("simulated delete failed").into()),
        }
    }
    async fn absent(&self, id: i32) -> laravel::Result<bool> {
        match self.call(Request::Absent { message: id }, &[]).await? {
            (Reply::Absent, _) => Ok(true),
            (Reply::Present, _) => Ok(false),
            _ => Err(io::Error::other("simulated absence failed").into()),
        }
    }
}

/// Test-only publication boundary: the simulated remote accepted the exact
/// request, but the child must be killed before returning its receipt.
pub struct CrashAfterPublish {
    pub client: SimulatorClient,
    pub marker: std::path::PathBuf,
}
impl PublicationTransport for CrashAfterPublish {
    type Location = i32;
    fn scope(&self) -> &str {
        &self.client.scope
    }
    async fn preflight(&self) -> laravel::Result<()> {
        self.client.preflight().await
    }
    async fn publish(&self, r: &PublishRequest) -> laravel::Result<i32> {
        let mut socket = TcpStream::connect(self.client.addr).await?;
        write_frame(
            &mut socket,
            &Request::Publish {
                file: r.file_id,
                random: r.random_id,
                count: r.parts,
                total: r.size.get(),
                md5: r.md5.clone(),
                filename: r.filename.clone(),
                caption: r.caption.clone(),
                big: r.size.get() > 10 * 1024 * 1024,
            },
            &[],
        )
        .await?;
        let (reply, _) = read_frame::<Reply>(&mut socket).await?;
        let Reply::Published(message) = reply else {
            return Err(io::Error::other("expected successful simulator publication").into());
        };
        std::fs::write(&self.marker, message.to_string())?;
        std::future::pending::<laravel::Result<i32>>().await
    }
    async fn inspect(&self, _: i32) -> laravel::Result<RemoteDocument<i32>> {
        panic!("child must be killed before verification")
    }
    async fn read_chunk(&self, _: &i32, _: i64) -> laravel::Result<Vec<u8>> {
        panic!("child must be killed before verification")
    }
}

//! Single-host private spool. Stable lock files serialize physical access across
//! processes. PostgreSQL owns committed offsets and reservations.
use super::*;
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub const MAX_CHUNK: usize = 1024 * 1024;
/// Limit outstanding ingress once a forwarding provider has been bound.
pub const MAX_FORWARD_BACKLOG: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub(super) struct SourcePartDigest {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub digest: [u8; 32],
}

#[derive(Debug, Clone)]
pub struct TusReservationOptions {
    pub metadata: String,
    pub ttl_seconds: i32,
}

#[derive(Debug, Error)]
pub enum SpoolError {
    #[error("spool root or file is not private and owned by the service user")]
    UnsafePath,
    #[error("spool quota exceeded or configuration differs from the persisted budget")]
    Quota,
    #[error("insufficient free disk space")]
    DiskSpace,
    #[error("local spool I/O failed; check storage before retrying")]
    DiskIo,
    #[error("forwarding backlog is at capacity")]
    Backpressure,
    #[error("spool is busy")]
    Busy,
    #[error("spool is missing committed bytes")]
    MissingBytes,
    #[error("committed source bytes do not match their durable digest")]
    Corrupt,
    #[error("incoming ciphertext header does not match the registered header")]
    HeaderMismatch,
    #[error("physical ciphertext length does not match the registered size")]
    ProtectedSizeMismatch,
    #[error("ciphertext SHA-256 does not match the registered digest")]
    ProtectedChecksumMismatch,
    #[error("legacy protected ciphertext without committed-prefix evidence must be cancelled and registered again")]
    ProtectedChecksumRequired,
    #[error("invalid or oversized spool chunk")]
    Chunk,
}

/// Use only at a known local filesystem boundary, never on a remote RPC error.
pub(crate) fn classify_disk_io(error: laravel::Error) -> laravel::Error {
    let errno = error
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::raw_os_error)
        .or_else(|| error.downcast_ref::<rustix::io::Errno>().map(|e| e.raw_os_error()));
    if errno
        .is_some_and(|e| e == rustix::io::Errno::NOSPC.raw_os_error() || e == rustix::io::Errno::DQUOT.raw_os_error())
    {
        return SpoolError::DiskSpace.into();
    }
    if error.downcast_ref::<std::io::Error>().is_some() || error.downcast_ref::<rustix::io::Errno>().is_some() {
        return SpoolError::DiskIo.into();
    }
    error
}

pub(crate) fn disk_failure(error: &laravel::Error) -> bool {
    error.downcast_ref::<SpoolError>().is_some_and(|e| {
        matches!(
            e,
            SpoolError::DiskSpace | SpoolError::DiskIo | SpoolError::MissingBytes | SpoolError::UnsafePath
        )
    })
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiskFault {
    PartialWrite,
    FileSync,
    DirectorySync,
    ReadPart(u32),
}

pub struct PublicationSource {
    pub size: FileSize,
    pub parts: u32,
    pub provider_id: String,
    pub sha256: Sha256Digest,
    pub md5: String,
}

#[derive(Clone)]
pub struct Spool {
    root: Arc<File>,
    root_path: PathBuf,
    root_identity: String,
    root_dev: u64,
    root_ino: u64,
    root_fsid: u64,
    global_limit: ByteCount,
    user_limit: ByteCount,
    min_free: ByteCount,
    #[cfg(test)]
    disk_fault: Arc<std::sync::Mutex<Option<DiskFault>>>,
}

fn linux_dev_major(dev: u64) -> u64 {
    ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff)
}

fn stable_root_identity(dev: u64, ino: u64, fsid: u64) -> String {
    if fsid != 0 {
        format!("fsid:{fsid:016x}:{ino}")
    } else {
        format!("{dev}:{ino}")
    }
}

pub(super) fn legacy_root_identity_matches(persisted: &str, dev: u64, ino: u64, fsid: u64) -> bool {
    if fsid == 0 {
        return false;
    }
    let Some((dev_str, ino_str)) = persisted.split_once(':') else {
        return false;
    };
    let (Ok(p_dev), Ok(p_ino)) = (dev_str.parse::<u64>(), ino_str.parse::<u64>()) else {
        return false;
    };
    if dev_str != p_dev.to_string() || ino_str != p_ino.to_string() {
        return false;
    }
    if p_ino != ino {
        return false;
    }
    // Btrfs/virtual mounts use dynamic anonymous st_dev (major == 0) that shift across reboots.
    p_dev == dev || (linux_dev_major(p_dev) == 0 && linux_dev_major(dev) == 0)
}

fn private_file(file: &File, directory: bool) -> laravel::Result<()> {
    let m = file.metadata()?;
    if m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o7777 != if directory { 0o700 } else { 0o600 }
        || if directory {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        }
    {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(())
}

// Walk each directory by descriptor; O_NOFOLLOW on the last component
// alone is insufficient. Root-owned sticky ancestors (e.g. /tmp) are
// permitted, but directories writable by arbitrary users are not.
fn open_spool_root(path: &Path) -> laravel::Result<File> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = File::from(fs::open("/", flags, Mode::empty())?);
    if !path.is_absolute() {
        return Err(SpoolError::UnsafePath.into());
    }
    let mut found = false;
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                let parent = directory.metadata()?;
                let uid = rustix::process::geteuid().as_raw();
                let mode = parent.mode();
                if (parent.uid() != 0 && parent.uid() != uid)
                    || (mode & 0o022 != 0 && !(parent.uid() == 0 && mode & 0o1000 != 0))
                {
                    return Err(SpoolError::UnsafePath.into());
                }
                directory = File::from(fs::openat(&directory, name, flags, Mode::empty())?);
                found = true;
            }
            _ => return Err(SpoolError::UnsafePath.into()),
        }
    }
    if !found {
        return Err(SpoolError::UnsafePath.into());
    }
    private_file(&directory, true)?;
    Ok(directory)
}

fn same_inode(a: &File, b: &File) -> laravel::Result<()> {
    let a = a.metadata()?;
    let b = b.metadata()?;
    if a.dev() != b.dev() || a.ino() != b.ino() {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(())
}

fn private_entry(root: &File, name: &str, file: &File) -> laravel::Result<()> {
    private_file(root, true)?;
    private_file(file, false)?;
    // Compare the directory entry without following a symbolic link.
    let entry = fs::statat(root, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let m = file.metadata()?;
    if entry.st_dev != m.dev() || entry.st_ino != m.ino() {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(())
}

fn open_private(root: &File, name: &str, create: bool) -> laravel::Result<File> {
    private_file(root, true)?;
    if name.is_empty() || matches!(name, "." | "..") || name.contains('/') || name.contains('\\') {
        return Err(SpoolError::UnsafePath.into());
    }
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    // Inspect existing objects without opening device nodes, FIFOs or links.
    let fd = match fs::statat(root, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(st) => {
            if fs::FileType::from_raw_mode(st.st_mode) != fs::FileType::RegularFile
                || st.st_uid != rustix::process::geteuid().as_raw()
                || st.st_mode & 0o7777 != 0o600
                || st.st_nlink != 1
            {
                return Err(SpoolError::UnsafePath.into());
            }
            fs::openat(root, name, flags, Mode::empty())?
        }
        Err(rustix::io::Errno::NOENT) if create => {
            match fs::openat(
                root,
                name,
                flags | OFlags::CREATE | OFlags::EXCL,
                Mode::RUSR | Mode::WUSR,
            ) {
                Ok(fd) => fd,
                // Another worker may create the stable lock concurrently.
                Err(rustix::io::Errno::EXIST) => return open_private(root, name, false),
                Err(e) => return Err(e.into()),
            }
        }
        Err(rustix::io::Errno::NOENT) => return Err(SpoolError::MissingBytes.into()),
        Err(error) => return Err(error.into()),
    };
    let file = File::from(fd);
    private_entry(root, name, &file)?;
    Ok(file)
}

// Keep the policy guard alive until ALL part buffers and calls are drained.
pub(super) struct UploadSlots {
    slots: Vec<File>,
    _policy: File,
}
impl UploadSlots {
    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }
    pub(super) fn truncate(&mut self, len: usize) {
        self.slots.truncate(len);
    }
}

const UPLOAD_POLICY: &str = ".upload-concurrency-policy.lock";
const ACCOUNT_UPLOAD_POLICY: &str = ".upload-account-concurrency-policy.lock";
const CONNECTION_UPLOAD_POLICY: &str = ".upload-connection-concurrency-policy.lock";
const DC_UPLOAD_POLICY: &str = ".upload-dc-concurrency-policy.lock";
const MAX_UPLOAD_SLOTS: usize = 128;

fn try_flock(root: &File, name: &str, operation: FlockOperation) -> laravel::Result<Option<File>> {
    let file = open_private(root, name, true)?;
    match fs::flock(&file, operation) {
        Ok(()) => {
            private_entry(root, name, &file)?;
            Ok(Some(file))
        }
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_upload_policy(file: &mut File) -> laravel::Result<Option<usize>> {
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    file.take(16).read_to_end(&mut bytes)?;
    Ok(std::str::from_utf8(&bytes)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| (1..=MAX_UPLOAD_SLOTS).contains(v)))
}

fn key_name(key: &str, suffix: &str) -> laravel::Result<String> {
    if key.len() != 36
        || !key.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err(SpoolError::UnsafePath.into());
    }
    Ok(format!("{key}.{suffix}"))
}

fn lock(root: &File, key: &str, operation: FlockOperation) -> laravel::Result<Arc<File>> {
    let f = open_private(root, &key_name(key, "lock")?, true)?;
    match fs::flock(&f, operation) {
        Ok(()) => {
            private_entry(root, &key_name(key, "lock")?, &f)?;
            Ok(Arc::new(f))
        }
        Err(rustix::io::Errno::WOULDBLOCK) => Err(SpoolError::Busy.into()),
        Err(e) => Err(e.into()),
    }
}

async fn ensure_capacity(root: Arc<File>, min_free: ByteCount, additional: u64) -> laravel::Result<()> {
    let free = tokio::task::spawn_blocking(move || {
        let stat = fs::fstatvfs(&*root)?;
        Ok::<u64, rustix::io::Errno>(stat.f_bavail.saturating_mul(stat.f_frsize))
    })
    .await?
    .map_err(|e| classify_disk_io(e.into()))?;
    let available = i64::try_from(free).unwrap_or(i64::MAX);
    let additional = i64::try_from(additional).map_err(|_| SpoolError::DiskSpace)?;
    let min_free = min_free.to_db();
    let fits = db::query!("SELECT COALESCE(sum(total_bytes-ingress_bytes) FILTER (WHERE state NOT IN ('cancelled','failed')),0)+(SELECT COALESCE(sum(total_bytes-confirmed_bytes),0) FROM download_cache)+(SELECT COALESCE(sum(reserved_bytes),0) FROM source_repairs WHERE state='pending' AND abandoned_at IS NULL)+{additional}+{min_free} <= {available} FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state <> 'cleaned'").scalar::<bool>().await?;
    if fits != Some(true) {
        return Err(SpoolError::DiskSpace.into());
    }
    Ok(())
}

async fn validate_protected_geometry(user: i64, id: i64, header: &[u8; 64], total: u64) -> laravel::Result<()> {
    let session =
        db::query!("SELECT b.session_id FROM telegram_upload_bindings b
            JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id AND s.telegram_account_id=b.account_id
            JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
            WHERE b.transfer_id={id} AND b.user_id={user} AND s.kind='personal'
            AND s.protected_upload_mode=CASE WHEN t.protected_metadata IS NOT NULL THEN 'contents_and_metadata' ELSE 'contents' END")
            .scalar::<i64>()
            .await?
            .ok_or(DurableError::CorruptCheckpoint)?;
    if crate::domains::transfers::protected::ciphertext_size(
        header,
        u64::try_from(session).map_err(|_| DurableError::CorruptCheckpoint)?,
    ) != Some(total)
    {
        return Err(DurableError::CorruptCheckpoint.into());
    }
    Ok(())
}

fn verify_committed_header(file: &mut File, committed: u64, header: &[u8; 64]) -> laravel::Result<()> {
    if file.metadata()?.len() < committed {
        return Err(SpoolError::MissingBytes.into());
    }
    let length = committed.min(64) as usize;
    let mut actual = [0u8; 64];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut actual[..length])?;
    if actual[..length] != header[..length] {
        return Err(SpoolError::Corrupt.into());
    }
    Ok(())
}

/// Hash the actual guarded file, not just the incoming request or a
/// concatenation of part digests. Memory use is independent of file size.
fn protected_file_digest(file: &mut File, expected: u64, exact: bool) -> laravel::Result<[u8; 32]> {
    let len = file.metadata()?.len();
    if len < expected || (exact && len != expected) {
        return Err(SpoolError::ProtectedSizeMismatch.into());
    }
    file.seek(SeekFrom::Start(0))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut remaining = expected;
    let mut hash = Sha256::new();
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        hash.update(&buffer[..n]);
        remaining -= n as u64;
    }
    if exact && (file.read(&mut buffer[..1])? != 0 || file.metadata()?.len() != expected) {
        return Err(SpoolError::ProtectedSizeMismatch.into());
    }
    Ok(hash.finalize().into())
}

fn reconcile(file: &File, committed: u64) -> laravel::Result<()> {
    let len = file.metadata()?.len();
    if len < committed {
        return Err(SpoolError::MissingBytes.into());
    }
    if len > committed {
        file.set_len(committed)?;
        file.sync_all()?;
    }
    Ok(())
}

/// A stable local lock is retained by the session adapter, including while
/// any sender still owns it. The identity never contains session credentials.
#[cfg(feature = "grammers-client")]
pub(crate) struct SessionProcessGuard {
    _file: File,
    pub(crate) identity: String,
}

impl Spool {
    /// Root must already exist, be mode 0700, and have trusted ancestors.
    /// The deployment must use a separate persistent root per database/host.
    pub fn open(
        root: &Path,
        global_limit: ByteCount,
        user_limit: ByteCount,
        min_free: ByteCount,
    ) -> laravel::Result<Self> {
        if user_limit == ByteCount::ZERO || user_limit > global_limit {
            return Err(SpoolError::Quota.into());
        }
        let root_path = if root.is_absolute() {
            root.to_owned()
        } else {
            std::env::current_dir()?.join(root)
        };
        let root = open_spool_root(&root_path).map_err(classify_disk_io)?;
        let m = root.metadata().map_err(|error| classify_disk_io(error.into()))?;
        let vfs = fs::fstatvfs(&root).map_err(|error| classify_disk_io(error.into()))?;
        let root_dev = m.dev();
        let root_ino = m.ino();
        let root_fsid = vfs.f_fsid;
        let root_identity = stable_root_identity(root_dev, root_ino, root_fsid);
        Ok(Self {
            root: Arc::new(root),
            root_path,
            root_identity,
            root_dev,
            root_ino,
            root_fsid,
            global_limit,
            user_limit,
            min_free,
            #[cfg(test)]
            disk_fault: Arc::new(std::sync::Mutex::new(None)),
        })
    }

    pub(super) fn can_upgrade_legacy_identity(&self, persisted: &str) -> bool {
        legacy_root_identity_matches(persisted, self.root_dev, self.root_ino, self.root_fsid)
    }

    fn check_root(&self) -> laravel::Result<()> {
        let current = open_spool_root(&self.root_path).map_err(classify_disk_io)?;
        same_inode(&self.root, &current).map_err(classify_disk_io)
    }

    /// Nonblocking admission shared by all processes using the registered local
    /// spool. A configuration change can take effect only between drained batches.
    /// No DB connection or transaction is held during the provider RPC.
    pub(super) async fn upload_slots(&self, cap: usize, wanted: usize) -> laravel::Result<Option<UploadSlots>> {
        self.scoped_upload_slots(UPLOAD_POLICY, ".upload-slot-".into(), cap, wanted)
            .await
    }

    pub(super) async fn account_upload_slots(
        &self,
        account: i64,
        cap: usize,
        wanted: usize,
    ) -> laravel::Result<Option<UploadSlots>> {
        if account <= 0 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        self.scoped_upload_slots(
            ACCOUNT_UPLOAD_POLICY,
            format!(".upload-account-{account}-slot-"),
            cap,
            wanted,
        )
        .await
    }

    /// Session ID is the stable storage connection identity, not a TCP
    /// socket, proxy route or ephemeral runtime ID.
    pub(super) async fn connection_upload_slots(
        &self,
        session: i64,
        cap: usize,
        wanted: usize,
    ) -> laravel::Result<Option<UploadSlots>> {
        if session <= 0 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        self.scoped_upload_slots(
            CONNECTION_UPLOAD_POLICY,
            format!(".upload-connection-{session}-slot-"),
            cap,
            wanted,
        )
        .await
    }

    /// The persisted verified DC, never a proxy address or migration target.
    pub(super) async fn dc_upload_slots(
        &self,
        dc: i32,
        cap: usize,
        wanted: usize,
    ) -> laravel::Result<Option<UploadSlots>> {
        if !(1..=5).contains(&dc) {
            return Err(DurableError::InvalidConfiguration.into());
        }
        self.scoped_upload_slots(DC_UPLOAD_POLICY, format!(".upload-dc-{dc}-slot-"), cap, wanted)
            .await
    }

    async fn scoped_upload_slots(
        &self,
        policy_name: &'static str,
        prefix: String,
        cap: usize,
        wanted: usize,
    ) -> laravel::Result<Option<UploadSlots>> {
        if !(1..=MAX_UPLOAD_SLOTS).contains(&cap) || wanted == 0 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        if !self.retirement_root_matches().await? {
            return Err(SpoolError::Quota.into());
        }
        let spool = self.clone();
        tokio::task::spawn_blocking(move || {
            spool.check_root()?;
            let root = &*spool.root;
            let Some(mut policy) = try_flock(root, policy_name, FlockOperation::NonBlockingLockShared)? else {
                return Ok(None);
            };
            if read_upload_policy(&mut policy)? != Some(cap) {
                drop(policy);
                // Never change a policy while any old-policy permit is alive.
                let Some(mut exclusive) = try_flock(root, policy_name, FlockOperation::NonBlockingLockExclusive)?
                else {
                    return Ok(None);
                };
                exclusive.set_len(0)?;
                exclusive.seek(SeekFrom::Start(0))?;
                write!(exclusive, "{cap}")?;
                exclusive.sync_all()?;
                root.sync_all()?;
                drop(exclusive);
                // Recheck after reacquisition rather than relying on an atomic
                // flock downgrade (which is not guaranteed by Linux).
                let Some(shared) = try_flock(root, policy_name, FlockOperation::NonBlockingLockShared)? else {
                    return Ok(None);
                };
                policy = shared;
                if read_upload_policy(&mut policy)? != Some(cap) {
                    return Ok(None);
                }
            }
            let mut slots = Vec::with_capacity(wanted.min(cap));
            for index in 0..cap {
                let name = format!("{prefix}{index}.lock");
                if let Some(slot) = try_flock(root, &name, FlockOperation::NonBlockingLockExclusive)? {
                    slots.push(slot);
                    if slots.len() == wanted {
                        break;
                    }
                }
            }
            if slots.is_empty() {
                return Ok(None);
            }
            Ok(Some(UploadSlots { slots, _policy: policy }))
        })
        .await?
        .map_err(classify_disk_io)
    }

    #[cfg(feature = "grammers-client")]
    pub(crate) fn telegram_socket(&self) -> PathBuf {
        use std::os::fd::AsRawFd;
        PathBuf::from(format!(
            "/proc/self/fd/{}/.telegram-runtime.sock",
            self.root.as_raw_fd()
        ))
    }

    // This independent flock only signals demand. It never grants session ownership.
    #[cfg(feature = "grammers-client")]
    pub(crate) fn request_session_yield(&self, user: i64, id: i64) -> laravel::Result<Option<File>> {
        let name = format!(".telegram-waiting-{user}-{id}.lock");
        try_flock(&self.root, &name, FlockOperation::NonBlockingLockShared)
    }

    #[cfg(feature = "grammers-client")]
    pub(crate) fn session_yield_requested(&self, user: i64, id: i64) -> laravel::Result<bool> {
        let name = format!(".telegram-waiting-{user}-{id}.lock");
        Ok(try_flock(&self.root, &name, FlockOperation::NonBlockingLockExclusive)?.is_none())
    }

    /// Recovery must open the original existing inode, never create a new lock.
    #[cfg(feature = "grammers-client")]
    pub(crate) fn lock_session(&self, user: i64, id: i64, create: bool) -> laravel::Result<SessionProcessGuard> {
        if user <= 0 || id <= 0 {
            return Err(SpoolError::UnsafePath.into());
        }
        let machine = std::fs::read_to_string("/etc/machine-id")?;
        let machine = machine.trim();
        if machine.len() != 32 || !machine.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SpoolError::UnsafePath.into());
        }
        let name = format!(".telegram-session-{user}-{id}.lock");
        let mut file = open_private(&self.root, &name, create)?;
        match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return Err(SpoolError::Busy.into()),
            Err(error) => return Err(error.into()),
        }
        let mut nonce = [0u8; 32];
        if file.metadata()?.len() == 0 && create {
            getrandom::fill(&mut nonce).map_err(|_| std::io::Error::other("randomness unavailable"))?;
            file.write_all(&nonce)?;
            file.sync_all()?;
            self.root.sync_all()?;
        } else {
            if file.metadata()?.len() != 32 {
                return Err(SpoolError::UnsafePath.into());
            }
            file.read_exact(&mut nonce)?;
        }
        // Verify that the name still refers to the same locked file.
        let check = open_private(&self.root, &name, false)?;
        let metadata = file.metadata()?;
        let other = check.metadata()?;
        if metadata.dev() != other.dev() || metadata.ino() != other.ino() {
            return Err(SpoolError::UnsafePath.into());
        }
        let fs_part = if self.root_fsid != 0 {
            self.root_fsid
        } else {
            metadata.dev()
        };
        let mut hash = Sha256::new();
        hash.update(format!(
            "roxifile-session-v1:{machine}:{}:{fs_part}:{}:{user}:{id}:",
            self.root_identity,
            metadata.ino()
        ));
        hash.update(nonce);
        let identity = hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        Ok(SessionProcessGuard { _file: file, identity })
    }

    /// Scheduler and queue workers share this local, stable inode. Redis
    /// lock loss cannot admit another maintenance pass on this spool.
    pub(crate) fn lock_maintenance(&self) -> laravel::Result<Option<File>> {
        let file = open_private(&self.root, ".transfer-maintenance.lock", true).map_err(classify_disk_io)?;
        match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(file)),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(error) => Err(classify_disk_io(error.into())),
        }
    }

    /// One automatic supervisor per private spool root. PostgreSQL session
    /// ownership remains authoritative; this lock only bounds local admission.
    #[cfg(feature = "grammers-client")]
    pub(crate) fn lock_supervisor(&self) -> laravel::Result<File> {
        let file = open_private(&self.root, ".transfer-supervisor.lock", true)?;
        match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(file),
            Err(rustix::io::Errno::WOULDBLOCK) => Err(SpoolError::Busy.into()),
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(feature = "grammers-client")]
    pub(crate) async fn supervisor_root_ready(&self) -> laravel::Result<bool> {
        self.retirement_root_matches().await
    }

    /// Reserve the whole declared length before creating a managed transfer.
    /// A single database budget row serializes reservations across users.
    pub async fn reserve(
        &self,
        user_id: i64,
        size: FileSize,
        part_size: NonZeroU32,
        provider_limit: NonZeroU32,
        width: NonZeroU32,
    ) -> laravel::Result<UploadId> {
        self.reserve_inner(user_id, size, part_size, provider_limit, width, None)
            .await
    }

    /// Reserve spool capacity and create a TUS resource in the same PostgreSQL transaction.
    pub async fn reserve_tus(
        &self,
        user_id: i64,
        size: FileSize,
        part_size: NonZeroU32,
        provider_limit: NonZeroU32,
        width: NonZeroU32,
        options: TusReservationOptions,
    ) -> laravel::Result<(String, i64)> {
        if options.metadata.len() > 65536 || !(60..=604800).contains(&options.ttl_seconds) {
            return Err(DurableError::InvalidConfiguration.into());
        }
        db::transaction(async |_| {
        let id = self
            .reserve_inner(
                user_id,
                size,
                part_size,
                provider_limit,
                width,
                Some((options.metadata, options.ttl_seconds)),
            )
            .await?;
        let key = id.get();
        let row = db::query!("SELECT tus_id::text AS public_id,floor(extract(epoch FROM tus_expires_at))::bigint AS expires_at FROM upload_transfers WHERE id={key} AND tus_enabled")
            .select_one().await?.ok_or(DurableError::CorruptCheckpoint)?;
        Ok((row.try_get("public_id")?, row.try_get("expires_at")?))
        }).await
    }

    async fn reserve_inner(
        &self,
        user_id: i64,
        size: FileSize,
        part_size: NonZeroU32,
        provider_limit: NonZeroU32,
        width: NonZeroU32,
        tus: Option<(String, i32)>,
    ) -> laravel::Result<UploadId> {
        self.check_root()?;
        if part_size.get() as usize > MAX_CHUNK {
            return Err(DurableError::InvalidConfiguration.into());
        }
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        let identity = self.root_identity.as_str();
        db::transaction(async |_| {
            db::query!("INSERT INTO upload_spool_budget (singleton,root_identity,global_limit,user_limit) VALUES (true,{identity},{global},{user_limit}) ON CONFLICT (singleton) DO NOTHING").insert().await?;
            let budget=db::query!("SELECT root_identity,global_limit,user_limit FROM upload_spool_budget WHERE singleton FOR UPDATE").select_one().await?.ok_or(SpoolError::Quota)?;
            if budget.try_get::<i64>("global_limit")? != global || budget.try_get::<i64>("user_limit")? != user_limit {
                return Err(SpoolError::Quota.into());
            }
            let persisted: String = budget.try_get("root_identity")?;
            if persisted != identity {
                if self.can_upgrade_legacy_identity(&persisted) {
                    db::query!("UPDATE upload_spool_budget SET root_identity={identity} WHERE singleton AND root_identity={persisted}").update().await?;
                    tracing::info!("Upgraded persisted spool root identity from legacy device id to persistent fsid");
                } else {
                    return Err(SpoolError::Quota.into());
                }
            }
            let size_db=size.to_db();
            ensure_capacity(self.root.clone(), self.min_free, size.get()).await?;
            let fits=db::query!("SELECT COALESCE(sum(total_bytes),0)+(SELECT COALESCE(sum(total_bytes),0) FROM download_cache)+(SELECT COALESCE(sum(reserved_bytes),0) FROM source_repairs WHERE released_at IS NULL AND abandoned_at IS NULL)+{size_db} <= {global} AND COALESCE(sum(total_bytes) FILTER (WHERE user_id={user_id}),0)+(SELECT COALESCE(sum(total_bytes),0) FROM download_cache WHERE user_id={user_id})+(SELECT COALESCE(sum(reserved_bytes),0) FROM source_repairs WHERE user_id={user_id} AND released_at IS NULL AND abandoned_at IS NULL)+{size_db} <= {user_limit} FROM upload_transfers WHERE spool_key IS NOT NULL AND spool_state<>'cleaned'").scalar::<bool>().await?;
            if fits!=Some(true) { return Err(SpoolError::Quota.into()); }
            let id=create(user_id,size,part_size,provider_limit,width).await?;
            let key=id.get();
            let changed=db::query!("UPDATE upload_transfers SET spool_key=gen_random_uuid() WHERE id={key} AND spool_key IS NULL").update().await?;
            if changed!=1 { return Err(DurableError::CorruptCheckpoint.into()); }
            if let Some((metadata, ttl)) = &tus {
                let metadata = metadata.as_str();
                let ttl = *ttl;
                let enabled = db::query!("UPDATE upload_transfers SET tus_enabled=true,ingress_integrity='verified',tus_metadata={metadata},tus_expires_at=clock_timestamp()+make_interval(secs=>CAST({ttl} AS double precision)) WHERE id={key} AND tus_enabled=false AND ingress_bytes=0").update().await?;
                if enabled != 1 { return Err(DurableError::CorruptCheckpoint.into()); }
            }
            Ok(id)
        }).await
    }

    async fn key(&self, lease: &UploadLease) -> laravel::Result<String> {
        let id = lease.id.0;
        let user = lease.user_id;
        let identity = self.root_identity.as_str();
        if let Some(key) = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user} AND spool_key IS NOT NULL AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").scalar::<String>().await? {
            return Ok(key);
        }
        if matches!(self.retirement_root_matches().await, Ok(true))
            && let Some(key) = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user} AND spool_key IS NOT NULL AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").scalar::<String>().await?
        {
            return Ok(key);
        }
        Err(DurableError::NotOwned.into())
    }

    async fn key_ingress(&self, lease: &IngressLease) -> laravel::Result<String> {
        let id = lease.id.0;
        let user = lease.user_id;
        let identity = self.root_identity.as_str();
        if let Some(key) = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user} AND tus_enabled AND spool_key IS NOT NULL AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})")
            .scalar::<String>().await? {
            return Ok(key);
        }
        if matches!(self.retirement_root_matches().await, Ok(true))
            && let Some(key) = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user} AND tus_enabled AND spool_key IS NOT NULL AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})")
                .scalar::<String>().await?
        {
            return Ok(key);
        }
        Err(DurableError::NotOwned.into())
    }

    async fn guard(&self, key: &str) -> laravel::Result<Arc<File>> {
        self.guard_with(key, FlockOperation::NonBlockingLockExclusive).await
    }

    async fn guard_with(&self, key: &str, operation: FlockOperation) -> laravel::Result<Arc<File>> {
        let spool = self.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || {
            spool.check_root()?;
            lock(&spool.root, &key, operation)
        })
        .await?
        .map_err(classify_disk_io)
    }

    #[cfg(test)]
    fn inject_disk_fault(&self, stage: DiskFault) -> std::io::Result<()> {
        let mut fault = self.disk_fault.lock().expect("test fault lock");
        if *fault == Some(stage) {
            *fault = None;
            return Err(std::io::Error::from_raw_os_error(match stage {
                DiskFault::PartialWrite => rustix::io::Errno::NOSPC.raw_os_error(),
                _ => rustix::io::Errno::IO.raw_os_error(),
            }));
        }
        Ok(())
    }

    /// The cursor is committed by the caller only after both syncs succeed.
    fn write_checkpoint(&self, file: &File, offset: u64, data: &[u8]) -> laravel::Result<()> {
        use std::os::unix::fs::FileExt;
        let result = (|| -> std::io::Result<()> {
            #[cfg(test)]
            if *self.disk_fault.lock().expect("test fault lock") == Some(DiskFault::PartialWrite) {
                file.write_all_at(&data[..data.len() / 2], offset)?;
                self.inject_disk_fault(DiskFault::PartialWrite)?;
            }
            file.write_all_at(data, offset)?;
            #[cfg(test)]
            self.inject_disk_fault(DiskFault::FileSync)?;
            file.sync_all()?;
            #[cfg(test)]
            self.inject_disk_fault(DiskFault::DirectorySync)?;
            self.root.sync_all()?;
            Ok(())
        })();
        result.map_err(|e| classify_disk_io(e.into()))
    }

    /// One bounded chunk. Lock survives cancellation of the async caller while
    /// blocking I/O is still running. Sync file and directory before DB commit.
    /// A failed/ambiguous commit leaves a tail for the next recovery, not a rollback truncate.
    pub async fn append(
        &self,
        lease: &UploadLease,
        expected: ByteCount,
        data: Vec<u8>,
    ) -> laravel::Result<DurableProgress> {
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(SpoolError::Chunk.into());
        }
        let length = ByteCount::new(data.len() as u64)?;
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = locked(lease).await?;
            if row.try_get::<bool>("tus_enabled")? {
                return Err(DurableError::InvalidConfiguration.into());
            }
            let mut p = progress(&row)?;
            let next = expected.checked_add(length)?;
            if p.ingress != expected || next > p.total {
                return Err(DurableError::IngressConflict.into());
            }
            ensure_capacity(root.clone(), self.min_free, 0).await?;
            let io_guard = guard.clone();
            let io_spool = self.clone();
            tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard = io_guard;
                let name = key_name(&key, "data")?;
                let file = open_private(&root, &name, expected == ByteCount::ZERO)?;
                reconcile(&file, expected.get())?;
                io_spool.write_checkpoint(&file, expected.get(), &data)?;
                Ok(())
            })
            .await?
            .map_err(classify_disk_io)?;
            persist(lease, next, p.confirmed).await?;
            p.ingress = next;
            Ok(p)
        })
        .await
    }

    /// Reopen only the committed prefix, under the same lock order as append.
    /// No tail truncation or metadata mutation in HEAD.
    pub(crate) async fn verify_protected_prefix(
        &self,
        user: i64,
        id: UploadId,
        expected: ByteCount,
    ) -> laravel::Result<[u8; 32]> {
        if expected == ByteCount::ZERO {
            return Ok(Sha256::digest([]).into());
        }
        let id = id.get();
        let identity = self.root_identity.as_str();
        let key = db::query!(
            "SELECT spool_key::text FROM upload_transfers WHERE id={id} AND user_id={user}
            AND protected_header IS NOT NULL AND spool_state='retained'
            AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})"
        )
        .scalar::<String>()
        .await?
        .ok_or(DurableError::NotOwned)?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        let io_spool = self.clone();
        let offset = expected.to_db();
        db::transaction(async |_| {
            let row = db::query!(
                "SELECT protected_header,total_bytes,protected_size_verified_at IS NOT NULL AS size_verified,expected_ciphertext_sha256,protected_verified_sha256,protected_checksum_verified_at IS NOT NULL AS checksum_verified,protected_size_only_legacy,protected_committed_sha256,protected_resume_legacy FROM upload_transfers WHERE id={id} AND user_id={user}
                AND protected_header IS NOT NULL AND spool_key::text={key} AND spool_state='retained'
                AND tus_enabled AND tus_terminated_at IS NULL AND tus_expires_at>clock_timestamp()
                AND state='queued' AND ingress_bytes={offset} FOR UPDATE"
            )
            .select_one()
            .await?
            .ok_or(DurableError::NotOwned)?;
            let header = <[u8; 64]>::try_from(row.try_get::<Vec<u8>>("protected_header")?)
                .map_err(|_| DurableError::CorruptCheckpoint)?;
            let total=ByteCount::from_db(row.try_get("total_bytes")?)?;
            let complete=expected==total;
            if row.try_get::<bool>("size_verified")?!=complete{
                return Err(DurableError::CorruptCheckpoint.into());
            }
            validate_protected_geometry(user,id,&header,total.get()).await?;
            if row.try_get::<bool>("protected_resume_legacy")? || row.try_get::<bool>("protected_size_only_legacy")? {
                return Err(SpoolError::ProtectedChecksumRequired.into());
            }
            let prefix=<[u8;32]>::try_from(row.try_get::<Vec<u8>>("protected_committed_sha256")?).map_err(|_|DurableError::CorruptCheckpoint)?;
            if complete {
                let declared=<[u8;32]>::try_from(row.try_get::<Vec<u8>>("expected_ciphertext_sha256")?).map_err(|_|DurableError::CorruptCheckpoint)?;
                let verified=<[u8;32]>::try_from(row.try_get::<Vec<u8>>("protected_verified_sha256")?).map_err(|_|DurableError::CorruptCheckpoint)?;
                if declared!=verified || prefix!=verified || !row.try_get::<bool>("checksum_verified")?{
                    return Err(DurableError::CorruptCheckpoint.into());
                }
            }
            tokio::task::spawn_blocking(move || -> laravel::Result<[u8;32]> {
                let _guard = guard;
                let mut file = open_private(&root, &key_name(&key, "data")?, false)?;
                verify_committed_header(&mut file, expected.get(), &header)?;
                if protected_file_digest(&mut file,expected.get(),complete)?!=prefix {
                    return Err(SpoolError::Corrupt.into());
                }
                io_spool.check_root()?;
                private_entry(&root,&key_name(&key,"data")?,&file)?;
                private_entry(&root,&key_name(&key,"lock")?,&_guard)?;
                Ok(prefix)
            })
            .await?
            .map_err(classify_disk_io)
        })
        .await
    }

    /// Append browser bytes under the independent ingress fence. The same stable file lock
    /// serializes this operation against worker reads, without taking the worker's lease.
    pub async fn append_ingress(
        &self,
        lease: &IngressLease,
        expected: ByteCount,
        data: Vec<u8>,
    ) -> laravel::Result<DurableProgress> {
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(SpoolError::Chunk.into());
        }
        let length = ByteCount::new(data.len() as u64)?;
        let key = self.key_ingress(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = super::locked_ingress(lease).await?;
            let mut p = progress(&row)?;
            let next = expected.checked_add(length)?;
            if p.ingress != expected || next > p.total {
                return Err(DurableError::IngressConflict.into());
            }
            let protected_header=row.try_get::<Option<Vec<u8>>>("protected_header")?
                .map(|h| <[u8;64]>::try_from(h).map_err(|_|DurableError::CorruptCheckpoint)).transpose()?;
            if let Some(header)=protected_header.as_ref(){
                validate_protected_geometry(lease.user_id,lease.id.get(),header,p.total.get()).await?;
                // Compare exactly the overlapping incoming bytes, before
                // opening or changing the data file.
                let start=expected.get().min(64) as usize;
                let end=next.get().min(64) as usize;
                if data[..end-start]!=header[start..end]{return Err(SpoolError::HeaderMismatch.into());}
            }
            let prior_prefix=if protected_header.is_some(){
                if row.try_get::<bool>("protected_resume_legacy")?{
                    return Err(SpoolError::ProtectedChecksumRequired.into());
                }
                if expected==ByteCount::ZERO{Some(Sha256::digest([]).into())}
                else{Some(<[u8;32]>::try_from(row.try_get::<Vec<u8>>("protected_committed_sha256")?).map_err(|_|DurableError::CorruptCheckpoint)?)}
            }else{None};
            let expected_digest=if protected_header.is_some() && next==p.total{
                Some(<[u8;32]>::try_from(row.try_get::<Vec<u8>>("expected_ciphertext_sha256")?).map_err(|_|DurableError::CorruptCheckpoint)?)
            }else{None};
            if next.get() - p.confirmed.get() > MAX_FORWARD_BACKLOG {
                // A Telegram-bound TUS resource is a streaming upload from
                // creation, not only after its first provider handle exists.
                // Binding locks the same transfer row. Read it after acquiring
                // that lock, so a concurrent binding cannot bypass the cap.
                let id=lease.id.get();
                let user=lease.user_id;
                if protected_header.is_some() || row.try_get::<Option<String>>("provider_upload_id")?.is_some()
                    || db::query!("SELECT EXISTS(SELECT 1 FROM telegram_transfer_routes WHERE transfer_id={id} AND user_id={user})").scalar::<bool>().await?==Some(true) {
                    return Err(SpoolError::Backpressure.into());
                }
            }
            let verified = match row.try_get::<String>("ingress_integrity")?.as_str() {
                "legacy" => false,
                "verified" => true,
                _ => return Err(DurableError::CorruptCheckpoint.into()),
            };
            let mut completed_ranges = Vec::new();
            if verified {
                let (plan, _, _) = super::geometry(&row, p)?;
                let part_size =
                    u64::try_from(row.try_get::<i64>("part_size")?).map_err(|_| DurableError::CorruptCheckpoint)?;
                let mut index =
                    u32::try_from(expected.get() / part_size).map_err(|_| DurableError::CorruptCheckpoint)?;
                while index < plan.part_count() {
                    let range = plan.part(PartIndex::new(index))?;
                    if range.end() <= expected {
                        index += 1;
                        continue;
                    }
                    if range.end() > next {
                        break;
                    }
                    completed_ranges.push(range);
                    index += 1;
                }
            }
            ensure_capacity(root.clone(), self.min_free, 0).await?;
            let io_guard = guard.clone();
            let io_spool = self.clone();
            let (digests,protected_digest,prefix_digest) = tokio::task::spawn_blocking(move || -> laravel::Result<_> {
                let _guard = io_guard;
                let name = key_name(&key, "data")?;
                let mut file = open_private(&root, &name, expected == ByteCount::ZERO)?;
                if let Some(header)=protected_header.as_ref(){
                    verify_committed_header(&mut file,expected.get(),header)?;
                    if protected_file_digest(&mut file,expected.get(),false)?!=prior_prefix.expect("protected prefix"){
                        return Err(SpoolError::Corrupt.into());
                    }
                }
                reconcile(&file, expected.get())?;
                io_spool.write_checkpoint(&file, expected.get(), &data)?;
                let prefix_digest=if protected_header.is_some(){
                    Some(protected_file_digest(&mut file,next.get(),true)?)
                }else{None};
                let protected_digest=if let Some(expected_digest)=expected_digest{
                    // The newly written bytes are still uncommitted. On a
                    // definitive mismatch discard only the uncommitted tail.
                    verify_committed_header(&mut file,next.get(),protected_header.as_ref().expect("protected completion"))?;
                    let actual=prefix_digest.expect("protected completion");
                    if actual!=expected_digest {
                        reconcile(&file,expected.get())?;
                        return Err(SpoolError::ProtectedChecksumMismatch.into());
                    }
                    Some(actual)
                }else{None};

                let mut digests = Vec::with_capacity(completed_ranges.len());
                for range in completed_ranges {
                    let length = usize::try_from(range.len()).map_err(|_| SpoolError::Chunk)?;
                    let mut bytes = vec![0; length];
                    file.seek(SeekFrom::Start(range.start().get()))?;
                    file.read_exact(&mut bytes)?;
                    digests.push(SourcePartDigest {
                        index: range.index().get(),
                        start: range.start().get(),
                        end: range.end().get(),
                        digest: Sha256::digest(&bytes).into(),
                    });
                }
                if protected_header.is_some(){
                    io_spool.check_root()?;
                    private_entry(&root,&name,&file)?;
                    private_entry(&root,&key_name(&key,"lock")?,&_guard)?;
                }
                Ok((digests,protected_digest,prefix_digest))
            })
            .await?
            .map_err(classify_disk_io)?;
            super::persist_ingress(lease, next, &digests, protected_digest,prefix_digest).await?;
            p.ingress = next;
            Ok(p)
        })
        .await
    }

    /// Repair a synced but uncommitted tail; never silently repair missing committed bytes.
    pub async fn recover(&self, lease: &UploadLease) -> laravel::Result<DurableProgress> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = locked(lease).await?;
            let p = progress(&row)?;
            let io_guard = guard.clone();
            tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard = io_guard;
                let file = open_private(&root, &key_name(&key, "data")?, p.ingress == ByteCount::ZERO)?;
                reconcile(&file, p.ingress.get())?;
                file.sync_all()?;
                root.sync_all()?;
                Ok(())
            })
            .await?
            .map_err(classify_disk_io)?;
            persist(lease, p.ingress, p.confirmed).await?;
            Ok(p)
        })
        .await
    }

    /// Read only a bounded, committed part. Return its actual source digest.
    pub async fn read_part(&self, lease: &UploadLease, part: PartIndex) -> laravel::Result<(Vec<u8>, Sha256Digest)> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let row = locked(lease).await?;
            let p = progress(&row)?;
            let (plan, _, _) = geometry(&row, p)?;
            let range = plan.part(part)?;
            if range.end() > p.ingress || range.len() > MAX_CHUNK as u64 {
                return Err(SpoolError::Chunk.into());
            }
            let integrity = row.try_get::<bool>("tus_enabled")?
                && row.try_get::<String>("ingress_integrity")? == "verified";
            let expected_digest = if integrity {
                let id = lease.id.0;
                let index = i64::from(part.get());
                let source = db::query!("SELECT start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} AND part_index={index}")
                    .select_one().await?.ok_or(SpoolError::Corrupt)?;
                if source.try_get::<i64>("start_byte")? != range.start().to_db()
                    || source.try_get::<i64>("end_byte")? != range.end().to_db()
                {
                    return Err(SpoolError::Corrupt.into());
                }
                Some(<[u8; 32]>::try_from(source.try_get::<Vec<u8>>("digest")?).map_err(|_| SpoolError::Corrupt)?)
            } else {
                None
            };
            let io_guard = guard.clone();
            #[cfg(test)]
            let io_spool=self.clone();
            let result = tokio::task::spawn_blocking(move || -> laravel::Result<(Vec<u8>, Sha256Digest)> {
                let _guard = io_guard;
                let mut file = open_private(&root, &key_name(&key, "data")?, false)?;
                if file.metadata()?.len() < p.ingress.get() {
                    return Err(SpoolError::MissingBytes.into());
                }
                file.seek(SeekFrom::Start(range.start().get()))?;
                let mut data = vec![0; range.len() as usize];
                #[cfg(test)]
                io_spool.inject_disk_fault(DiskFault::ReadPart(part.get()))?;
                file.read_exact(&mut data)?;
                let digest = Sha256Digest::from_bytes(Sha256::digest(&data).into());
                if expected_digest.is_some_and(|expected| expected != *digest.as_bytes()) {
                    return Err(SpoolError::Corrupt.into());
                }
                Ok((data, digest))
            })
            .await?.map_err(classify_disk_io)?;
            persist(lease, p.ingress, p.confirmed).await?;
            Ok(result)
        })
        .await
    }

    /// Re-read all acknowledged ranges before publication. Memory is bounded by
    /// one part plus the digest ledger; no transaction spans the filesystem scan.
    pub async fn publication_source(&self, lease: &UploadLease) -> laravel::Result<PublicationSource> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        let id = lease.id.0;
        let user = lease.user_id;
        let fence = lease.fence;
        let generation = lease.generation.get() as i64;
        let owner = lease.owner.as_str();
        let row = db::query!("SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,part_size,part_count,window_width,provider_upload_id,tus_enabled,ingress_integrity FROM upload_transfers WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state='ready_to_publish' AND spool_state='retained' AND confirmed_bytes=total_bytes AND publication_key IS NULL AND (NOT tus_enabled OR (tus_terminated_at IS NULL AND (ingress_bytes=total_bytes OR tus_expires_at>clock_timestamp())))").select_one().await?.ok_or(DurableError::NotOwned)?;
        let p = progress(&row)?;
        let (plan, _, _) = geometry(&row, p)?;
        if p.total == ByteCount::ZERO || plan.part_count() > 4000 {
            return Err(DurableError::InvalidConfiguration.into());
        }
        let provider_id: String = row
            .try_get::<Option<String>>("provider_upload_id")?
            .ok_or(DurableError::CorruptCheckpoint)?;
        let verified = row.try_get::<bool>("tus_enabled")? && row.try_get::<String>("ingress_integrity")? == "verified";
        let parts=db::query!("SELECT p.part_index,p.start_byte,p.end_byte,p.digest,
            s.digest AS source_digest,s.start_byte AS source_start,s.end_byte AS source_end
            FROM upload_transfer_parts p LEFT JOIN upload_source_part_digests s ON s.transfer_id=p.transfer_id AND s.part_index=p.part_index
            WHERE p.transfer_id={id} AND p.generation={generation} AND p.acknowledged_at IS NOT NULL ORDER BY p.part_index LIMIT 4001").select().await?;
        if parts.len() != plan.part_count() as usize {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let mut digests = Vec::with_capacity(parts.len());
        for (index, row) in parts.into_iter().enumerate() {
            let range = plan.part(PartIndex::new(index as u32))?;
            if row.try_get::<i64>("part_index")? != index as i64
                || row.try_get::<i64>("start_byte")? != range.start().to_db()
                || row.try_get::<i64>("end_byte")? != range.end().to_db()
                || range.len() > MAX_CHUNK as u64
            {
                return Err(DurableError::CorruptCheckpoint.into());
            }
            let digest =
                <[u8; 32]>::try_from(row.try_get::<Vec<u8>>("digest")?).map_err(|_| DurableError::CorruptCheckpoint)?;
            if verified
                && (row.try_get::<Option<Vec<u8>>>("source_digest")?.as_deref() != Some(digest.as_slice())
                    || row.try_get::<Option<i64>>("source_start")? != Some(range.start().to_db())
                    || row.try_get::<Option<i64>>("source_end")? != Some(range.end().to_db()))
            {
                return Err(SpoolError::Corrupt.into());
            }
            digests.push((range.len() as usize, digest));
        }
        let (sha256, md5) = tokio::task::spawn_blocking(move || -> laravel::Result<_> {
            let _guard = guard;
            let mut file = open_private(&root, &key_name(&key, "data")?, false)?;
            if file.metadata()?.len() != p.total.get() {
                return Err(SpoolError::MissingBytes.into());
            }
            let mut sha = Sha256::new();
            let mut md = md5::Context::new();
            let mut buf = vec![0; MAX_CHUNK];
            for (len, digest) in digests {
                let data = &mut buf[..len];
                file.read_exact(data)?;
                if Sha256::digest(&*data).as_slice() != digest {
                    return Err(DurableError::ClaimConflict.into());
                }
                sha.update(&*data);
                if p.total.get() <= 10 * 1024 * 1024 {
                    md.consume(&*data);
                }
            }
            Ok((
                Sha256Digest::from_bytes(sha.finalize().into()),
                if p.total.get() <= 10 * 1024 * 1024 {
                    format!("{:x}", md.finalize())
                } else {
                    String::new()
                },
            ))
        })
        .await?
        .map_err(classify_disk_io)?;
        renew(lease, 300).await?;
        Ok(PublicationSource {
            size: FileSize::new(p.total.get())?,
            parts: plan.part_count(),
            provider_id,
            sha256,
            md5,
        })
    }

    /// Terminal cleanup: unlink only the generated private data name, sync the
    /// directory, then record receipt. Retain the stable lock inode for retries.
    pub async fn cleanup(&self, lease: &UploadLease) -> laravel::Result<()> {
        let key = self.key(lease).await?;
        let guard = self.guard(&key).await?;
        let root = self.root.clone();
        db::transaction(async |_| {
            let id=lease.id.0; let user=lease.user_id; let fence=lease.fence; let generation=lease.generation.get() as i64; let owner=lease.owner.as_str();
            let row=db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={user} AND generation={generation} AND fence={fence} AND lease_owner={owner} AND lease_expires_at>clock_timestamp() AND state IN ('completed','cancelled') AND spool_state='cleanup_pending' AND (state='completed' OR (publication_key IS NULL AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.acknowledged_at IS NULL))) FOR UPDATE").select_one().await?;
            if row.is_none(){return Err(DurableError::NotOwned.into());}
            let io_guard=guard.clone();
            let io_spool=self.clone();
            tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard=io_guard;
                let name=key_name(&key,"data")?;
                io_spool.check_root()?;
                private_entry(&root,&key_name(&key,"lock")?,&_guard)?;
                match open_private(&root,&name,false) {
                    Ok(file)=>{
                        private_entry(&root,&name,&file)?;
                        fs::unlinkat(&*root,&name,AtFlags::empty())?;
                        if file.metadata()?.nlink()!=0{return Err(SpoolError::UnsafePath.into());}
                    },
                    Err(e) if matches!(e.downcast_ref::<SpoolError>(),Some(SpoolError::MissingBytes))=>{},
                    Err(e)=>return Err(e),
                }
                match fs::statat(&*root,&name,AtFlags::SYMLINK_NOFOLLOW){
                    Err(rustix::io::Errno::NOENT)=>{},
                    Ok(_)=>return Err(SpoolError::UnsafePath.into()),
                    Err(e)=>return Err(e.into()),
                }
                #[cfg(test)]
                io_spool.inject_disk_fault(DiskFault::DirectorySync)?;
                root.sync_all()?;
                io_spool.check_root()?;
                private_entry(&root,&key_name(&key,"lock")?,&_guard)?;
                Ok(())
            }).await?.map_err(classify_disk_io)?;
            super::finalization::record_cleaned(lease,true).await
        }).await
    }
}

/// Bounded retained-source download snapshot. This is not a remote provider
/// download: cleaned spools deliberately return unavailable.
pub struct VerifiedSource {
    first_part: usize,
    file: Arc<File>,
    guard: Arc<File>,
    parts: Vec<(u64, usize, [u8; 32])>,
    part_size: u64,
    pub size: u64,
    permit: Arc<crate::domains::transfers::qos::ReadPermit>,
}

pub struct CommittedIngressReader {
    file: Arc<File>,
    guard: Arc<File>,
    pub size: u64,
}

impl CommittedIngressReader {
    pub async fn read_range(&self, offset: u64, len: usize) -> laravel::Result<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        if len == 0 || offset.checked_add(len as u64).is_none_or(|end| end > self.size) {
            return Err(SpoolError::Chunk.into());
        }
        let file = self.file.clone();
        let guard = self.guard.clone();
        tokio::task::spawn_blocking(move || -> laravel::Result<Vec<u8>> {
            let _guard = guard;
            let mut data = vec![0; len];
            file.read_exact_at(&mut data, offset)?;
            Ok(data)
        })
        .await?
    }
}

impl Spool {
    pub async fn open_committed_ingress_reader(
        &self,
        user: i64,
        transfer_id: i64,
    ) -> laravel::Result<CommittedIngressReader> {
        let identity = self.root_identity.as_str();
        let row = db::query!(
            "SELECT spool_key::text AS key, total_bytes
             FROM upload_transfers
             WHERE id = {transfer_id} AND user_id = {user}
               AND tus_terminated_at IS NULL
               AND spool_key IS NOT NULL AND spool_state = 'retained'
               AND ingress_bytes = total_bytes AND total_bytes > 0
               AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity = {identity})"
        )
        .select_one()
        .await?
        .ok_or(SpoolError::MissingBytes)?;
        let key: String = row.try_get("key")?;
        let size = u64::try_from(row.try_get::<i64>("total_bytes")?).map_err(|_| DurableError::CorruptCheckpoint)?;
        let guard = self.guard_with(&key, FlockOperation::NonBlockingLockShared).await?;
        let still_retained = db::query!(
            "SELECT EXISTS (
                SELECT 1 FROM upload_transfers
                WHERE id = {transfer_id} AND user_id = {user}
                  AND spool_key::text = {key} AND spool_state = 'retained'
                  AND tus_terminated_at IS NULL
                  AND ingress_bytes = total_bytes AND total_bytes > 0
             )"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if !still_retained {
            return Err(SpoolError::MissingBytes.into());
        }
        let root = self.root.clone();
        let io_guard = guard.clone();
        let file = tokio::task::spawn_blocking(move || -> laravel::Result<File> {
            let _guard = io_guard;
            let file = open_private(&root, &key_name(&key, "data")?, false)?;
            if file.metadata()?.len() != size {
                return Err(SpoolError::MissingBytes.into());
            }
            Ok(file)
        })
        .await??;
        Ok(CommittedIngressReader {
            file: Arc::new(file),
            guard,
            size,
        })
    }

    /// Best-effort post-commit cleanup for spool payloads belonging to a
    /// permanently deleted account. Keeps stable `.lock` inodes intact so
    /// orphan audits stay clean while unlinking `.data`, `.cache`, and `.repair`.
    pub async fn remove_deleted_account_spools(&self, keys: &[String]) {
        for key in keys {
            if key_name(key, "data").is_err() {
                continue;
            }
            let guard = match self.guard(key).await {
                Ok(guard) => guard,
                Err(error) => {
                    tracing::warn!(spool_key = %key, error = %error, "Skipped deleted-account spool cleanup");
                    continue;
                }
            };
            let root = self.root.clone();
            let spool = self.clone();
            let key_owned = key.clone();
            let result = tokio::task::spawn_blocking(move || -> laravel::Result<()> {
                let _guard = guard;
                spool.check_root()?;
                private_entry(&root, &key_name(&key_owned, "lock")?, &_guard)?;
                let mut unlinked = false;
                for suffix in ["data", "cache", "repair"] {
                    let name = key_name(&key_owned, suffix)?;
                    match open_private(&root, &name, false) {
                        Ok(file) => {
                            fs::unlinkat(&*root, &name, AtFlags::empty())?;
                            if file.metadata()?.nlink() != 0 {
                                return Err(SpoolError::UnsafePath.into());
                            }
                            unlinked = true;
                        }
                        Err(e) if matches!(e.downcast_ref::<SpoolError>(), Some(SpoolError::MissingBytes)) => {}
                        Err(e) => return Err(e),
                    }
                }
                if unlinked {
                    root.sync_all()?;
                }
                Ok(())
            })
            .await;
            if let Err(error) = result.unwrap_or_else(|e| Err(e.into())) {
                tracing::warn!(spool_key = %key, error = %error, "Deleted-account spool unlink failed");
            }
        }
    }

    pub(crate) async fn deletion_guard(&self, user: i64, object: i64) -> laravel::Result<Arc<File>> {
        let identity = self.root_identity.as_str();
        let global = self.global_limit.to_db();
        let user_limit = self.user_limit.to_db();
        let key=db::query!("SELECT t.spool_key::text FROM upload_transfers t JOIN storage_object_deletion_requests r ON r.object_id=t.id AND r.user_id=t.user_id
            WHERE t.id={object} AND t.user_id={user} AND t.state='completed' AND r.state IN ('pending','needs_review')
            AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity} AND global_limit={global} AND user_limit={user_limit})").scalar::<String>().await?.ok_or(SpoolError::MissingBytes)?;
        self.guard(&key).await
    }

    pub async fn verified_source(&self, user: i64, object: i64) -> laravel::Result<VerifiedSource> {
        self.verified_source_for(user, object, crate::domains::transfers::qos::ReadClass::Bulk)
            .await
    }

    pub async fn verified_source_for(
        &self,
        user: i64,
        object: i64,
        class: crate::domains::transfers::qos::ReadClass,
    ) -> laravel::Result<VerifiedSource> {
        self.verified_source_window(user, object, class, None).await
    }

    /// Repeated range requests need only the receipts intersecting the read.
    /// Each touched part is still read and hashed in full before returning any bytes.
    pub(crate) async fn verified_source_window(
        &self,
        user: i64,
        object: i64,
        class: crate::domains::transfers::qos::ReadClass,
        window: Option<std::ops::Range<u64>>,
    ) -> laravel::Result<VerifiedSource> {
        let permit = Arc::new(crate::domains::transfers::qos::admit_read(user, class).ok_or(SpoolError::Busy)?);
        let identity = self.root_identity.as_str();
        let row=db::query!("SELECT t.spool_key::text AS key,t.total_bytes,t.ingress_bytes,t.confirmed_bytes,t.generation,t.part_size,t.part_count,t.window_width
            FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
            JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id AND b.available
            WHERE o.id={object} AND o.user_id={user} AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id) AND t.state='completed' AND (t.spool_state='retained' OR EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=o.id AND c.user_id=o.user_id AND c.state='ready' AND NOT c.removal_requested AND c.confirmed_bytes=o.size_bytes)) AND t.spool_key IS NOT NULL
            AND t.total_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at
            AND t.ingress_bytes=t.total_bytes AND t.confirmed_bytes=t.total_bytes
            AND EXISTS (SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})").select_one().await?.ok_or(SpoolError::MissingBytes)?;
        let key: String = row.try_get("key")?;
        // Verified readers can coexist. All mutators, deletion and cleanup
        // still need the same stable inode's exclusive lock.
        let guard = self.guard_with(&key, FlockOperation::NonBlockingLockShared).await?;
        // Cleanup may have acquired its lease before we acquired the lock.
        // Recheck state under the stable lock; never reopen a deleted source.
        let suffix=db::query!("SELECT CASE WHEN t.spool_state='retained' THEN 'data' WHEN EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=t.id AND c.user_id=t.user_id AND c.state='ready' AND NOT c.removal_requested AND c.confirmed_bytes=t.total_bytes) THEN 'cache' END FROM upload_transfers t WHERE t.id={object} AND t.user_id={user} AND t.state='completed' AND t.spool_key::text={key} AND EXISTS(SELECT 1 FROM telegram_transfer_routes route WHERE route.transfer_id=t.id AND route.user_id=t.user_id AND route.available) AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=t.id AND r.user_id=t.user_id)").scalar::<Option<String>>().await?.flatten().ok_or(SpoolError::MissingBytes)?;
        let p = progress(&row)?;
        let (plan, _, _) = geometry(&row, p)?;
        if plan.part_count() > 4000 {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let generation = p.generation.get() as i64;
        let part_size = row.try_get::<i64>("part_size")? as u64;
        let (first_part, parts) = if let Some(window) = window {
            if window.start >= window.end || window.end > p.total.get() {
                return Err(SpoolError::Chunk.into());
            }
            let first = (window.start / part_size) as i64;
            let last = ((window.end - 1) / part_size) as i64;
            let rows = db::query!(
                "SELECT part_index,start_byte,end_byte,digest FROM upload_transfer_parts
                WHERE transfer_id={object} AND generation={generation} AND acknowledged_at IS NOT NULL
                AND part_index BETWEEN {first} AND {last} ORDER BY part_index LIMIT 4001"
            )
            .select()
            .await?;
            (
                first as usize,
                validate_receipts(&plan, rows, first as usize, (last - first + 1) as usize)?,
            )
        } else {
            (0, verified_parts(object, generation, &plan).await?)
        };
        let root = self.root.clone();
        let io_guard = guard.clone();
        let io_permit = permit.clone();
        let size = p.total.get();
        let cached = suffix == "cache";
        let file = tokio::task::spawn_blocking(move || -> laravel::Result<File> {
            let _guard = io_guard;
            let _permit = io_permit;
            let file = open_private(&root, &key_name(&key, &suffix)?, false)?;
            if file.metadata()?.len() != size {
                return Err(SpoolError::MissingBytes.into());
            }
            Ok(file)
        })
        .await??;
        if cached {
            db::query!("UPDATE download_cache SET last_access_at=clock_timestamp() WHERE object_id={object} AND user_id={user} AND state='ready'").update().await?;
        }
        Ok(VerifiedSource {
            first_part,
            file: Arc::new(file),
            guard,
            parts,
            part_size,
            size,
            permit,
        })
    }
}
impl VerifiedSource {
    /// Read one whole acknowledged part, verify its digest, then return only
    /// the requested interval. Never emit bytes from an unverified part.
    pub async fn read_next(&self, start: u64, end: u64) -> laravel::Result<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        if start >= end || end > self.size {
            return Err(SpoolError::Chunk.into());
        }
        let index = usize::try_from(start / self.part_size).map_err(|_| SpoolError::Chunk)?;
        let index = index.checked_sub(self.first_part).ok_or(SpoolError::Chunk)?;
        let (offset, len, digest) = *self.parts.get(index).ok_or(DurableError::CorruptCheckpoint)?;
        let file = self.file.clone();
        let guard = self.guard.clone();
        let permit = self.permit.clone();
        tokio::task::spawn_blocking(move || -> laravel::Result<Vec<u8>> {
            let _guard = guard;
            // A cancelled async response cannot release admission while its
            // already-started blocking read still owns a buffer.
            let _permit = permit;
            let mut data = vec![0; len];
            file.read_exact_at(&mut data, offset)?;
            if Sha256::digest(&data).as_slice() != digest {
                return Err(DurableError::ClaimConflict.into());
            }
            let first = (start - offset) as usize;
            let last = (end - offset).min(len as u64) as usize;
            Ok(data[first..last].to_vec())
        })
        .await?
    }
}

async fn verified_parts(object: i64, generation: i64, plan: &PartPlan) -> laravel::Result<Vec<(u64, usize, [u8; 32])>> {
    let rows=db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_transfer_parts WHERE transfer_id={object} AND generation={generation} AND acknowledged_at IS NOT NULL ORDER BY part_index LIMIT 4001").select().await?;
    validate_receipts(plan, rows, 0, plan.part_count() as usize)
}

fn validate_receipts(
    plan: &PartPlan,
    rows: Vec<db::Row>,
    first: usize,
    count: usize,
) -> laravel::Result<Vec<(u64, usize, [u8; 32])>> {
    if rows.len() != count {
        return Err(DurableError::CorruptCheckpoint.into());
    }
    let mut parts = Vec::with_capacity(rows.len());
    for (i, r) in rows.into_iter().enumerate() {
        let index = first + i;
        let range = plan.part(PartIndex::new(index as u32))?;
        if r.try_get::<i64>("part_index")? != index as i64
            || r.try_get::<i64>("start_byte")? != range.start().to_db()
            || r.try_get::<i64>("end_byte")? != range.end().to_db()
            || range.len() > MAX_CHUNK as u64
        {
            return Err(DurableError::CorruptCheckpoint.into());
        }
        let digest =
            <[u8; 32]>::try_from(r.try_get::<Vec<u8>>("digest")?).map_err(|_| DurableError::CorruptCheckpoint)?;
        parts.push((range.start().get(), range.len() as usize, digest));
    }
    Ok(parts)
}

mod retirement;
pub use retirement::{OrphanAudit, RetirementReport};
mod download_cache;
pub mod download_monitoring;
pub use download_cache::{CacheAction, CacheProgress, CacheTick};
mod integrity;
mod manual_retry;
pub use integrity::{BudgetAudit, FileAudit, Finding, LocalAudit};
mod recovery;
pub use recovery::RecoveryTarget;

mod quarantine;
mod repair;
mod settlement;
pub use settlement::RepairSettlement;

#[cfg(all(test, feature = "grammers-client"))]
mod supervisor_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn supervisor_lock_is_exclusive_and_released_without_unlink() -> laravel::Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
        let limit = ByteCount::new(1024 * 1024)?;
        let first = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
        let second = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
        let guard = first.lock_supervisor()?;
        assert!(second.lock_supervisor().is_err());
        let inode = guard.metadata()?.ino();
        drop(guard);
        assert_eq!(second.lock_supervisor()?.metadata()?.ino(), inode);
        Ok(())
    }
}

#[cfg(test)]
mod disk_tests {
    use super::*;
    use crate::domains::transfers::durable;
    use crate::models::User;
    use laravel::testing::prelude::*;
    use std::os::unix::fs::PermissionsExt;

    fn disk_test_app() -> Application {
        crate::testing::configure().create()
    }
    fn fixture() -> laravel::Result<(tempfile::TempDir, Spool)> {
        let root = tempfile::tempdir()?;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
        let limit = ByteCount::new(4 * 1024 * 1024)?;
        let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
        Ok((root, spool))
    }
    fn nz(n: u32) -> NonZeroU32 {
        NonZeroU32::new(n).unwrap()
    }

    use super::pipeline::{self, PartTransport, PartUpload, SendError, TickOutcome};
    use crate::domains::telegram::{
        provider::{self, UploadBinding},
        publication::{self, MessageLocator, PublicationTransport, PublishRequest, RemoteDocument},
        registry::{self, ConnectionKind},
    };
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

    const PART: usize = 512 * 1024;
    struct LocalTransport {
        binding: UploadBinding,
        scope: String,
        data: Vec<u8>,
        sends: AtomicUsize,
        publications: AtomicUsize,
        random: AtomicI64,
        reads: std::sync::Mutex<Vec<i64>>,
    }
    impl LocalTransport {
        fn new(binding: UploadBinding, data: Vec<u8>) -> Self {
            Self {
                binding,
                scope: binding.scope(),
                data,
                sends: 0.into(),
                publications: 0.into(),
                random: 0.into(),
                reads: Default::default(),
            }
        }
    }
    impl PartTransport for LocalTransport {
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn send(&self, part: PartUpload, bytes: Vec<u8>) -> Result<(), SendError> {
            let start = part.index.get() as usize * PART;
            assert_eq!(bytes, self.data[start..start + bytes.len()]);
            self.sends.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    impl PublicationTransport for LocalTransport {
        type Location = i32;
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn preflight(&self) -> laravel::Result<()> {
            Ok(())
        }
        async fn publish(&self, request: &PublishRequest) -> laravel::Result<i32> {
            self.random.store(request.random_id, Ordering::SeqCst);
            self.publications.fetch_add(1, Ordering::SeqCst);
            Ok(101)
        }
        async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<i32>> {
            assert_eq!(id, 101);
            Ok(RemoteDocument {
                locator: MessageLocator {
                    destination: self.binding.destination,
                    account_id: self.binding.account_id,
                    message_id: id,
                    document_id: 202,
                    dc_id: self.binding.dc_id,
                },
                size: FileSize::new(self.data.len() as u64)?,
                filename: format!("roxifile-{}.bin", self.binding.transfer.get()),
                caption: format!("RoxiFile upload {}", self.random.load(Ordering::SeqCst)),
                location: id,
            })
        }
        async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
            assert_eq!(*id, 101);
            self.reads.lock().unwrap().push(offset);
            let start = offset as usize;
            Ok(self.data[start..(start + PART).min(self.data.len())].to_vec())
        }
    }
    async fn bound_fixture(size: usize) -> laravel::Result<(tempfile::TempDir, Spool, UploadBinding, LocalTransport)> {
        let (root, spool) = fixture()?;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let session = registry::create(owner, ConnectionKind::Personal).await?;
        db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='disk-test-only' WHERE id={session}").update().await?;
        let (public, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(size as u64)?,
                nz(PART as u32),
                nz(16),
                nz(3),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public).await?.id;
        let binding = provider::bind(owner, id, session).await?;
        let data = (0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        let lease = durable::acquire_ingress(owner, id, 60).await?;
        for (i, chunk) in data.chunks(PART).enumerate() {
            spool
                .append_ingress(&lease, ByteCount::new((i * PART) as u64)?, chunk.to_vec())
                .await?;
        }
        durable::release_ingress(&lease).await?;
        Ok((root, spool, binding, LocalTransport::new(binding, data)))
    }

    #[laravel::test(app = disk_test_app)]
    async fn dc_upload_slots_isolate_verified_centers_and_compose_with_other_caps(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool, b, _) = bound_fixture(PART).await?;
        let second = Spool::open(root.path(), spool.global_limit, spool.user_limit, ByteCount::ZERO)?;
        for invalid in [0, -1, 6] {
            assert!(spool.dc_upload_slots(invalid, 2, 1).await.is_err());
        }
        assert!(spool.dc_upload_slots(2, 0, 1).await.is_err());
        assert!(spool.dc_upload_slots(2, 129, 1).await.is_err());
        let mut connection = spool.connection_upload_slots(b.session_id, 4, 8).await?.unwrap();
        let mut account = spool
            .account_upload_slots(b.account_id, 3, connection.len())
            .await?
            .unwrap();
        let mut dc = spool.dc_upload_slots(2, 2, account.len()).await?.unwrap();
        assert_eq!(dc.len(), 2);
        assert!(second.dc_upload_slots(2, 2, 1).await?.is_none());
        let other = second.dc_upload_slots(4, 2, 8).await?.unwrap();
        assert_eq!(other.len(), 2);
        let global = spool.upload_slots(1, dc.len()).await?.unwrap();
        assert_eq!(global.len(), 1);
        connection.truncate(global.len());
        account.truncate(global.len());
        dc.truncate(global.len());
        assert_eq!(second.dc_upload_slots(2, 2, 8).await?.unwrap().len(), 1);
        assert_eq!(second.account_upload_slots(b.account_id, 3, 8).await?.unwrap().len(), 2);
        assert_eq!(
            second.connection_upload_slots(b.session_id, 4, 8).await?.unwrap().len(),
            3
        );
        assert!(second.upload_slots(1, 1).await?.is_none());
        assert!(second.dc_upload_slots(3, 3, 1).await?.is_none());
        drop(global);
        drop(dc);
        drop(account);
        drop(connection);
        assert!(second.dc_upload_slots(2, 1, 1).await?.is_none());
        drop(other);
        let resized = second.dc_upload_slots(2, 1, 8).await?.unwrap();
        assert_eq!(resized.len(), 1);
        assert_eq!(spool.audit_orphans(None).await?.unrecognized, 0);
        drop(resized);
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn connection_upload_slots_isolate_session_identity_and_compose_with_other_caps(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool, b, _) = bound_fixture(PART).await?;
        let second = Spool::open(root.path(), spool.global_limit, spool.user_limit, ByteCount::ZERO)?;
        let session = b.session_id;
        assert!(spool.connection_upload_slots(0, 2, 1).await.is_err());
        assert!(spool.connection_upload_slots(session, 0, 1).await.is_err());
        assert!(spool.connection_upload_slots(session, 129, 1).await.is_err());
        let mut connection = spool.connection_upload_slots(session, 2, 8).await?.unwrap();
        assert_eq!(connection.len(), 2);
        assert!(second.connection_upload_slots(session, 2, 1).await?.is_none());
        let independent = second.connection_upload_slots(session + 1, 2, 8).await?.unwrap();
        assert_eq!(independent.len(), 2);
        let mut account = spool
            .account_upload_slots(b.account_id, 2, connection.len())
            .await?
            .unwrap();
        let global = spool.upload_slots(1, account.len()).await?.unwrap();
        assert_eq!(global.len(), 1);
        connection.truncate(global.len());
        account.truncate(global.len());
        assert_eq!(second.connection_upload_slots(session, 2, 8).await?.unwrap().len(), 1);
        assert_eq!(second.account_upload_slots(b.account_id, 2, 8).await?.unwrap().len(), 1);
        assert!(second.upload_slots(1, 1).await?.is_none());
        assert!(second.connection_upload_slots(session + 2, 3, 1).await?.is_none());
        drop(global);
        drop(account);
        drop(connection);
        assert!(second.connection_upload_slots(session, 1, 1).await?.is_none());
        drop(independent);
        let resized = second.connection_upload_slots(session, 1, 8).await?.unwrap();
        assert_eq!(resized.len(), 1);
        assert_eq!(spool.audit_orphans(None).await?.unrecognized, 0);
        drop(resized);
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn account_upload_slots_isolate_identity_and_release_excess_admission(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool, b, _) = bound_fixture(PART).await?;
        let second = Spool::open(root.path(), spool.global_limit, spool.user_limit, ByteCount::ZERO)?;
        let account = b.account_id;
        assert!(spool.account_upload_slots(0, 2, 1).await.is_err());
        assert!(spool.account_upload_slots(account, 0, 1).await.is_err());
        assert!(spool.account_upload_slots(account, 129, 1).await.is_err());
        let mut first = spool.account_upload_slots(account, 2, 8).await?.unwrap();
        assert_eq!(first.len(), 2);
        assert!(second.account_upload_slots(account, 2, 1).await?.is_none());
        let other = second.account_upload_slots(account + 1, 2, 8).await?.unwrap();
        assert_eq!(other.len(), 2);
        // The global limit may admit fewer than the account reserved.
        first.truncate(1);
        let shared = second.account_upload_slots(account, 2, 8).await?.unwrap();
        assert_eq!(shared.len(), 1);
        assert!(second.account_upload_slots(account, 2, 1).await?.is_none());
        assert!(second.account_upload_slots(account + 2, 3, 1).await?.is_none());
        drop(first);
        drop(shared);
        // A shared account-policy change cannot take effect during any active account batch.
        assert!(spool.account_upload_slots(account, 1, 1).await?.is_none());
        drop(other);
        let resized = second.account_upload_slots(account, 1, 8).await?.unwrap();
        assert_eq!(resized.len(), 1);
        assert_eq!(spool.audit_orphans(None).await?.unrecognized, 0);
        drop(resized);
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn global_upload_slots_respect_policy_changes_and_reject_unsafe_entries(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool, b, _transport) = bound_fixture(PART).await?;
        let limit = ByteCount::new(64 * 1024 * 1024)?;
        // A distinct handle, as another local worker would open.
        let second = Spool::open(root.path(), spool.global_limit, spool.user_limit, ByteCount::ZERO)?;
        assert!(spool.upload_slots(0, 1).await.is_err());
        assert!(spool.upload_slots(129, 1).await.is_err());
        let first = spool.upload_slots(2, 1).await?.unwrap();
        let other = second.upload_slots(2, 8).await?.unwrap();
        assert_eq!((first.len(), other.len()), (1, 1));
        assert!(second.upload_slots(2, 1).await?.is_none());
        assert!(second.upload_slots(3, 3).await?.is_none());
        drop(first);
        assert!(spool.upload_slots(1, 1).await?.is_none());
        drop(other);
        let inode = std::fs::metadata(root.path().join(".upload-slot-0.lock"))?.ino();
        let changed = second.upload_slots(3, 8).await?.unwrap();
        assert_eq!(changed.len(), 3);
        assert_eq!(std::fs::metadata(root.path().join(".upload-slot-0.lock"))?.ino(), inode);
        assert_eq!(spool.audit_orphans(None).await?.unrecognized, 0);
        drop(changed);
        let unsafe_path = root.path().join(".upload-slot-3.lock");
        let outside = tempfile::NamedTempFile::new()?;
        std::os::unix::fs::symlink(outside.path(), &unsafe_path)?;
        assert!(spool.upload_slots(4, 4).await.is_err());
        assert_eq!(std::fs::metadata(outside.path())?.len(), 0);
        std::fs::remove_file(unsafe_path)?;
        assert_eq!(second.upload_slots(4, 4).await?.unwrap().len(), 4);
        assert!(spool.upload_slots(4, 0).await.is_err());
        let wrong = tempfile::tempdir()?;
        std::fs::set_permissions(wrong.path(), std::fs::Permissions::from_mode(0o700))?;
        let wrong_spool = Spool::open(wrong.path(), limit, limit, ByteCount::ZERO)?;
        assert!(wrong_spool.upload_slots(4, 1).await.is_err());
        assert_eq!(
            durable::read_progress(b.user_id, b.transfer).await?.confirmed,
            ByteCount::ZERO
        );
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn database_failure_ack_confirmation_lost_after_write_rechecks_same_attempt(
        _app: Application,
    ) -> laravel::Result<()> {
        use crate::domains::transfers::durable::{self, confirm_checkpoint};
        let (_root, spool, b, _transport) = bound_fixture(PART).await?;
        let lease = durable::acquire(b.user_id, b.transfer, "db-commit-uncertain", 60).await?;
        durable::bind_provider_upload(&lease, &format!("{}:12345", b.scope())).await?;
        let index = PartIndex::new(0);
        let (_, digest) = spool.read_part(&lease, index).await?;
        let claim = durable::claim(&lease, index, digest).await?;
        let attempts = AtomicUsize::new(0);
        let checkpoint = confirm_checkpoint(|| async {
            let progress = durable::acknowledge(&lease, claim).await?;
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                // Model a lost confirmation *after* the real PG write.
                // This is not a real TCP COMMIT-response interruption.
                return Err(db::DatabaseError::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset)).into());
            }
            Ok(progress)
        })
        .await?;
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(checkpoint.confirmed.get(), PART as u64);
        let id = b.transfer.get();
        assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND attempt=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(1));
        assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, checkpoint);
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn disk_read_failure_mid_batch_creates_no_undispatched_claims(_app: Application) -> laravel::Result<()> {
        let (_root, spool, b, transport) = bound_fixture(3 * PART).await?;
        let first = pipeline::tick(&spool, &transport, b.user_id, b.transfer, "disk-read-first", nz(1)).await?;
        assert_eq!(first.progress.confirmed.get(), PART as u64);
        *spool.disk_fault.lock().unwrap() = Some(DiskFault::ReadPart(2));
        let error = pipeline::tick(&spool, &transport, b.user_id, b.transfer, "disk-read-batch", nz(2))
            .await
            .unwrap_err();
        assert!(matches!(error.downcast_ref::<SpoolError>(), Some(SpoolError::DiskIo)));
        let id = b.transfer.get();
        assert_eq!(
            db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, first.progress);
        assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
        assert_eq!(transport.sends.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn disk_cache_sync_failure_preserves_cursor_and_requires_explicit_resume(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool, b, transport) = bound_fixture(2 * PART + 17).await?;
        assert_eq!(
            pipeline::tick(&spool, &transport, b.user_id, b.transfer, "disk-cache-upload", nz(3))
                .await?
                .outcome,
            TickOutcome::ReadyToPublish
        );
        publication::publish_and_verify(&spool, &transport, b).await?;
        let id = b.transfer.get();
        durable::request_spool_cleanup(b.user_id, b.transfer).await?;
        let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "disk-cache-cleanup", 60).await?;
        spool.cleanup(&cleanup).await?;
        spool.request_cache(b.user_id, id).await?;
        assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Progress);
        let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap();
        let path = root.path().join(format!("{key}.cache"));
        *spool.disk_fault.lock().unwrap() = Some(DiskFault::FileSync);
        let error = spool.fill_cache(&transport, b).await.unwrap_err();
        assert!(matches!(error.downcast_ref::<SpoolError>(), Some(SpoolError::DiskIo)));
        let status = spool.cache_status(b.user_id, id).await?;
        assert_eq!(status.state, "paused");
        assert_eq!(status.confirmed_bytes, PART.to_string());
        assert_eq!(std::fs::metadata(&path)?.len(), (2 * PART) as u64);
        assert_eq!(
            db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
                .scalar::<i32>()
                .await?,
            Some(0)
        );
        assert!(spool.verified_source(b.user_id, id).await.is_err());
        let before = transport.reads.lock().unwrap().len();
        assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Idle);
        assert_eq!(transport.reads.lock().unwrap().len(), before);
        spool.control_cache(b.user_id, id, CacheAction::Resume).await?;
        assert_eq!(spool.fill_cache_parallel(&transport, b, 2).await?, CacheTick::Ready);
        assert_eq!(std::fs::read(path)?, transport.data);
        assert_eq!(transport.publications.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[test]
    fn disk_errno_classification_distinguishes_capacity_and_io() {
        for errno in [rustix::io::Errno::NOSPC, rustix::io::Errno::DQUOT] {
            for error in [
                std::io::Error::from_raw_os_error(errno.raw_os_error()).into(),
                errno.into(),
            ] {
                assert!(matches!(
                    classify_disk_io(error).downcast_ref::<SpoolError>(),
                    Some(SpoolError::DiskSpace)
                ));
            }
        }
        for errno in [rustix::io::Errno::IO, rustix::io::Errno::ROFS, rustix::io::Errno::FBIG] {
            let error = classify_disk_io(std::io::Error::from_raw_os_error(errno.raw_os_error()).into());
            assert!(matches!(error.downcast_ref::<SpoolError>(), Some(SpoolError::DiskIo)));
        }
        assert!(
            classify_disk_io(DurableError::NotOwned.into())
                .downcast_ref::<DurableError>()
                .is_some()
        );
    }

    #[laravel::test(app = disk_test_app)]
    async fn disk_partial_write_and_sync_failures_keep_ingress_and_digest_checkpoint(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool) = fixture()?;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let (public, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(16)?,
                nz(4),
                nz(16),
                nz(1),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public).await?.id;
        let key = id.get();
        let name = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}")
            .scalar::<String>()
            .await?
            .unwrap();
        let path = root.path().join(format!("{name}.data"));
        let lease = durable::acquire_ingress(owner, id, 60).await?;
        spool.append_ingress(&lease, ByteCount::ZERO, b"abcd".to_vec()).await?;
        for (stage, offset, bytes) in [
            (DiskFault::PartialWrite, 4, b"efgh"),
            (DiskFault::FileSync, 8, b"ijkl"),
            (DiskFault::DirectorySync, 12, b"mnop"),
        ] {
            *spool.disk_fault.lock().unwrap() = Some(stage);
            let before = std::fs::read(&path)?;
            let err = spool
                .append_ingress(&lease, ByteCount::new(offset)?, bytes.to_vec())
                .await
                .unwrap_err();
            assert!(disk_failure(&err));
            assert_eq!(
                matches!(err.downcast_ref::<SpoolError>(), Some(SpoolError::DiskSpace)),
                stage == DiskFault::PartialWrite
            );
            assert_eq!(durable::tus_info(owner, &public).await?.offset.get(), offset);
            assert_eq!(
                db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={key}")
                    .scalar::<i64>()
                    .await?,
                Some((offset / 4) as i64)
            );
            let tail = std::fs::read(&path)?;
            assert_eq!(&tail[..offset as usize], before.as_slice());
            assert!(tail.len() > offset as usize);
            // Recover only the uncommitted tail, then retry the exact offset.
            spool
                .append_ingress(&lease, ByteCount::new(offset)?, bytes.to_vec())
                .await?;
            assert_eq!(durable::tus_info(owner, &public).await?.offset.get(), offset + 4);
            assert_eq!(std::fs::metadata(&path)?.len(), offset + 4);
        }
        durable::release_ingress(&lease).await?;
        assert_eq!(std::fs::read(path)?, b"abcdefghijklmnop");
        assert_eq!(durable::read_progress(owner, id).await?.confirmed, ByteCount::ZERO);
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn disk_capacity_floor_rejection_preserves_checkpoint_and_allows_resume(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool) = fixture()?;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let (public, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(8)?,
                nz(4),
                nz(16),
                nz(1),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public).await?.id;
        let key = id.get();
        let name = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}")
            .scalar::<String>()
            .await?
            .unwrap();
        let path = root.path().join(format!("{name}.data"));
        let lease = durable::acquire_ingress(owner, id, 60).await?;
        spool.append_ingress(&lease, ByteCount::ZERO, b"abcd".to_vec()).await?;
        durable::release_ingress(&lease).await?;
        let before = durable::read_progress(owner, id).await?;
        let digest =
            db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={key} AND part_index=0")
                .scalar::<Vec<u8>>()
                .await?
                .unwrap();

        // Exercise the real filesystem free-space guard without allocating
        // gigabytes or exhausting the host: impose a deliberately impossible floor.
        let limit = ByteCount::new(4 * 1024 * 1024)?;
        let constrained = Spool::open(root.path(), limit, limit, ByteCount::new(i64::MAX as u64)?)?;
        let lease = durable::acquire_ingress(owner, id, 60).await?;
        let error = constrained
            .append_ingress(&lease, ByteCount::new(4)?, b"efgh".to_vec())
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<SpoolError>(),
            Some(SpoolError::DiskSpace)
        ));
        durable::release_ingress(&lease).await?;
        assert_eq!(durable::read_progress(owner, id).await?, before);
        assert_eq!(durable::tus_info(owner, &public).await?.offset.get(), 4);
        assert_eq!(std::fs::read(&path)?, b"abcd");
        assert_eq!(
            db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={key}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        assert_eq!(
            db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={key} AND part_index=0")
                .scalar::<Vec<u8>>()
                .await?,
            Some(digest)
        );

        // Reopen with normal capacity settings and acquire a fresh ingress fence.
        let restored = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
        let lease = durable::acquire_ingress(owner, id, 60).await?;
        restored
            .append_ingress(&lease, ByteCount::new(4)?, b"efgh".to_vec())
            .await?;
        durable::release_ingress(&lease).await?;
        assert_eq!(durable::tus_info(owner, &public).await?.offset.get(), 8);
        assert_eq!(std::fs::read(&path)?, b"abcdefgh");
        assert_eq!(
            db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={key}")
                .scalar::<i64>()
                .await?,
            Some(2)
        );
        assert_eq!(
            db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={key} AND part_index=1")
                .scalar::<Vec<u8>>()
                .await?,
            Some(Sha256::digest(b"efgh").to_vec())
        );
        Ok(())
    }

    #[laravel::test(app = disk_test_app)]
    async fn disk_cleanup_sync_failure_keeps_reservation_until_receipt(_app: Application) -> laravel::Result<()> {
        let (root, spool) = fixture()?;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = spool.reserve(owner, FileSize::new(8)?, nz(4), nz(16), nz(1)).await?;
        let lease = durable::acquire(owner, id, "disk-write", 60).await?;
        spool.append(&lease, ByteCount::ZERO, b"abcd".to_vec()).await?;
        durable::request_cancellation(owner, id).await?;
        let settled = durable::acquire_finalization(owner, id, "disk-settle", 60).await?;
        durable::settle_cancellation(&settled).await?;
        durable::request_spool_cleanup(owner, id).await?;
        let cleanup = durable::acquire_cleanup(owner, id, "disk-clean", 60).await?;
        *spool.disk_fault.lock().unwrap() = Some(DiskFault::DirectorySync);
        let err = spool.cleanup(&cleanup).await.unwrap_err();
        assert!(matches!(err.downcast_ref::<SpoolError>(), Some(SpoolError::DiskIo)));
        let object = id.get();
        let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={object}")
            .scalar::<String>()
            .await?
            .unwrap();
        assert!(!root.path().join(format!("{key}.data")).exists());
        assert_eq!(
            durable::read_finalization(owner, id).await?.spool_state,
            "cleanup_pending"
        );
        assert_eq!(
            db::query!("SELECT cleaned_at IS NULL FROM upload_transfers WHERE id={object}")
                .scalar::<bool>()
                .await?,
            Some(true)
        );
        spool.cleanup(&cleanup).await?;
        assert_eq!(durable::read_finalization(owner, id).await?.spool_state, "cleaned");
        Ok(())
    }

    #[test]
    fn stable_root_identity_and_legacy_btrfs_upgrade_rules() {
        assert_eq!(
            stable_root_identity(55, 18732755, 0x1c01813e1375cb57),
            "fsid:1c01813e1375cb57:18732755"
        );
        assert_eq!(stable_root_identity(55, 18732755, 0), "55:18732755");

        // Same inode on anonymous/Btrfs mount (major == 0) upgrades safely even when st_dev shifts 54 -> 55.
        assert!(legacy_root_identity_matches(
            "54:18732755",
            55,
            18732755,
            0x1c01813e1375cb57
        ));
        assert!(legacy_root_identity_matches(
            "55:18732755",
            55,
            18732755,
            0x1c01813e1375cb57
        ));

        // Different inode, non-zero major change, zero fsid, or sentinel strings fail closed.
        assert!(!legacy_root_identity_matches(
            "54:999999",
            55,
            18732755,
            0x1c01813e1375cb57
        ));
        let real_dev_a = (8u64 << 8) | 1;
        let real_dev_b = (8u64 << 8) | 2;
        assert!(!legacy_root_identity_matches(
            &format!("{real_dev_a}:18732755"),
            real_dev_b,
            18732755,
            0x1c01813e1375cb57
        ));
        assert!(!legacy_root_identity_matches("54:18732755", 55, 18732755, 0));
        assert!(!legacy_root_identity_matches(
            "wrong-host-test",
            55,
            18732755,
            0x1c01813e1375cb57
        ));
        assert!(!legacy_root_identity_matches(
            "fsid:0000000000000001:18732755",
            55,
            18732755,
            0x1c01813e1375cb57
        ));
    }

    #[laravel::test(app = disk_test_app)]
    async fn legacy_anonymous_dev_budget_row_upgrades_to_fsid_while_wrong_root_fails(
        _app: Application,
    ) -> laravel::Result<()> {
        let (root, spool) = fixture()?;
        if spool.root_fsid == 0 {
            // Skip fsid-specific assertion if test tempdir filesystem has zero f_fsid.
            return Ok(());
        }
        assert!(spool.root_identity.starts_with("fsid:"));
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let _id = spool.reserve(owner, FileSize::new(8)?, nz(4), nz(16), nz(1)).await?;

        // Simulate a legacy row persisted on an anonymous mount (major == 0) whose minor device shifted
        // (e.g. 54 -> current), or an exact legacy dev:ino row on a block-backed mount (major != 0).
        let legacy_dev = if linux_dev_major(spool.root_dev) == 0 {
            (spool.root_dev & !0xff) | ((spool.root_dev + 1) & 0xff)
        } else {
            spool.root_dev
        };
        let legacy_identity = format!("{legacy_dev}:{}", spool.root_ino);
        db::query!("UPDATE upload_spool_budget SET root_identity={legacy_identity} WHERE singleton")
            .update()
            .await?;

        assert!(spool.retirement_root_matches().await?);
        let persisted = db::query!("SELECT root_identity FROM upload_spool_budget WHERE singleton")
            .scalar::<String>()
            .await?
            .unwrap();
        assert_eq!(persisted, spool.root_identity);

        // Wrong inode fails closed with SpoolError::Quota and does not rewrite the budget row.
        let wrong_ino = format!("{legacy_dev}:{}", spool.root_ino + 1);
        db::query!("UPDATE upload_spool_budget SET root_identity={wrong_ino} WHERE singleton")
            .update()
            .await?;
        let err = spool.retirement_root_matches().await.unwrap_err();
        assert!(matches!(err.downcast_ref::<SpoolError>(), Some(SpoolError::Quota)));

        // Wrong fsid also fails closed.
        db::query!("UPDATE upload_spool_budget SET root_identity='fsid:0000000000000000:1' WHERE singleton")
            .update()
            .await?;
        let err = spool.retirement_root_matches().await.unwrap_err();
        assert!(matches!(err.downcast_ref::<SpoolError>(), Some(SpoolError::Quota)));
        drop(root);
        Ok(())
    }
}

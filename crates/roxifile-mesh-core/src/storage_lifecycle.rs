//! Bounded Linux maintenance for expired, owned scoped-transfer journals.
use rustix::fs::{self as rfs, AtFlags, Mode, OFlags, ResolveFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, ReadDir},
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
};

use crate::{
    MeshError, MeshResult,
    client::PublicationReceipt,
    confined_fs::{ConfinedRoot, hex_lower},
    transfer_recovery::{MAX_JOURNAL, RESERVED_PREFIX, Record},
};

pub const GRACE_SECONDS: u64 = 86400;
const MAX_DEPTH: usize = 32;
const MAX_ENTRIES: usize = 64;

#[derive(Default, Debug)]
pub struct CleanupReport {
    pub scanned: usize,
    pub removed: usize,
    pub skipped: usize,
    pub released_payload_bytes: u64,
    pub receipt: Option<(PublicationReceipt, PathBuf)>,
}

#[derive(Default)]
pub struct JournalJanitor {
    // Directory cookies, not live handles, so idle maintenance cannot pin a removable mount.
    stack: Vec<Cursor>,
}

struct Cursor {
    path: PathBuf,
    offset: i64,
    identity: Option<(u64, u64)>,
}

fn invalid(message: &str) -> MeshError {
    MeshError::Protocol(format!("journal maintenance: {message}"))
}

fn open_directory(root: &File, relative: &Path) -> MeshResult<File> {
    Ok(rfs::openat2(
        root,
        relative,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .map(File::from)
    .map_err(std::io::Error::from)?)
}

fn list_fd(dir: &File) -> std::io::Result<ReadDir> {
    fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

fn owned_file(dir: &File, name: &str, write: bool) -> MeshResult<Option<File>> {
    let flags = if write { OFlags::RDWR } else { OFlags::RDONLY };
    let fd = match rfs::openat(
        dir,
        name,
        flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(e) => return Err(std::io::Error::from(e).into()),
    };
    let file = File::from(fd);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(invalid("unexpected journal file type or owner"));
    }
    Ok(Some(file))
}

fn unlink(dir: &File, name: &str) -> MeshResult<()> {
    match rfs::unlinkat(dir, name, AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(err) => Err(std::io::Error::from(err).into()),
    }
}

fn receipt_name(receipt: &PublicationReceipt) -> MeshResult<String> {
    Ok(format!(
        "{RESERVED_PREFIX}{}",
        hex_lower(&Sha256::digest(serde_json::to_vec(&(
            receipt.transfer_id,
            &receipt.ticket_fingerprint,
        ))?))
    ))
}

pub(crate) fn root_fd(root: &ConfinedRoot) -> MeshResult<File> {
    root.ensure_available()?;
    let fd = File::from(
        rfs::open(
            root.canonical_root(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(std::io::Error::from)?,
    );
    if !root.pin().matches_metadata(&fd.metadata()?) {
        return Err(MeshError::RootUnavailable(root.root_id));
    }
    Ok(fd)
}

fn read_record(dir: &File) -> MeshResult<Option<Record>> {
    let Some(journal) = owned_file(dir, "journal.json", false)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    journal.take(MAX_JOURNAL + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_JOURNAL {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn receipt_from_record(root: &ConfinedRoot, record: &Record) -> MeshResult<Option<PublicationReceipt>> {
    let b = &record.binding;
    if !record.verified
        || record.offset != b.size
        || record.prefix != b.sha256
        || b.root_id != root.root_id
        || b.transfer_id <= 0
        || [&b.sha256, &b.ticket_fingerprint]
            .iter()
            .any(|v| v.len() != 64 || !v.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
    {
        return Ok(None);
    }
    let size_bytes = i64::try_from(b.size).map_err(|_| invalid("receipt size overflow"))?;
    Ok(Some(PublicationReceipt {
        transfer_id: b.transfer_id,
        root_id: b.root_id,
        root_identity: root.pin().identity_label(),
        ticket_fingerprint: b.ticket_fingerprint.clone(),
        size_bytes,
        sha256: b.sha256.clone(),
    }))
}

fn receipt_one(root: &ConfinedRoot, fd: &File, relative: &Path) -> MeshResult<Option<PublicationReceipt>> {
    let dir = open_directory(fd, relative)?;
    let meta = dir.metadata()?;
    if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Ok(None);
    }
    let Some(lock) = owned_file(&dir, "lock", true)? else {
        return Ok(None);
    };
    if lock.try_lock().is_err() || owned_file(&dir, "receipt.ack", false)?.is_some() {
        return Ok(None);
    }
    let Some(record) = read_record(&dir)? else {
        return Ok(None);
    };
    let Some(receipt) = receipt_from_record(root, &record)? else {
        return Ok(None);
    };
    let path = ConfinedRoot::normalize_relative_path(&record.binding.path)?;
    if relative.file_name().and_then(|n| n.to_str()) != Some(receipt_name(&receipt)?.as_str())
        || relative.parent() != path.parent()
    {
        return Ok(None);
    }
    let parent = open_directory(
        fd,
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("invalid destination name"))?;
    let Some(mut file) = owned_file(&parent, name, false)? else {
        return Ok(None);
    };
    let before = file.metadata()?;
    if before.len() != record.binding.size {
        return Ok(None);
    }
    // A verified journal alone is not proof of publication. A persisted inode
    // or the original hard link must still match the visible destination.
    if let Some(published) = &record.published {
        if published.device != before.dev() || published.inode != before.ino() {
            return Ok(None);
        }
    } else {
        let Some(payload) = owned_file(&dir, "payload", false)? else {
            return Ok(None);
        };
        let payload = payload.metadata()?;
        if payload.dev() != before.dev() || payload.ino() != before.ino() {
            return Ok(None);
        }
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut remaining = before.len();
    while remaining > 0 {
        let n = remaining.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n])?;
        hash.update(&buf[..n]);
        remaining -= n as u64;
    }
    let after = file.metadata()?;
    let Some(current) = owned_file(&parent, name, false)? else {
        return Ok(None);
    };
    let current = current.metadata()?;
    let unchanged = |m: &std::fs::Metadata| {
        (
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        ) == (
            before.dev(),
            before.ino(),
            before.len(),
            before.mtime(),
            before.mtime_nsec(),
            before.ctime(),
            before.ctime_nsec(),
        )
    };
    if !unchanged(&after) || !unchanged(&current) || hex_lower(&hash.finalize()) != receipt.sha256 {
        return Ok(None);
    }
    root.ensure_available()?;
    // Ensure the parent is still the directory reached through the pinned root.
    let current_parent = open_directory(
        fd,
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?
    .metadata()?;
    let parent_meta = parent.metadata()?;
    if current_parent.dev() != parent_meta.dev() || current_parent.ino() != parent_meta.ino() {
        return Ok(None);
    }
    file.sync_all()?;
    parent.sync_all()?;
    Ok(Some(receipt))
}

/// Persist acknowledgement only after the authenticated server accepted the exact receipt.
/// This marker is metadata only; no final file is created, replaced or deleted.
pub fn acknowledge_receipt(root: &ConfinedRoot, receipt: &PublicationReceipt, relative: &Path) -> MeshResult<()> {
    let fd = root_fd(root)?;
    let dir = open_directory(&fd, relative)?;
    let meta = dir.metadata()?;
    if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Err(invalid("receipt journal owner changed"));
    }
    let lock = owned_file(&dir, "lock", true)?.ok_or_else(|| invalid("receipt journal lock missing"))?;
    lock.try_lock().map_err(|_| invalid("receipt journal busy"))?;
    let record = read_record(&dir)?.ok_or_else(|| invalid("receipt journal missing"))?;
    let path = ConfinedRoot::normalize_relative_path(&record.binding.path)?;
    if receipt_from_record(root, &record)?.as_ref() != Some(receipt)
        || relative.parent() != path.parent()
        || relative.file_name().and_then(|n| n.to_str()) != Some(receipt_name(receipt)?.as_str())
    {
        return Err(invalid("receipt journal binding changed"));
    }
    match rfs::openat(
        &dir,
        "receipt.ack",
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    ) {
        Ok(marker) => File::from(marker).sync_all()?,
        Err(rustix::io::Errno::EXIST) => {
            owned_file(&dir, "receipt.ack", false)?
                .ok_or_else(|| invalid("receipt acknowledgement missing"))?
                .sync_all()?;
        }
        Err(err) => return Err(std::io::Error::from(err).into()),
    }
    dir.sync_all()?;
    Ok(())
}

fn cleanup_one(root: &ConfinedRoot, root_fd: &File, relative: &Path, now: u64) -> MeshResult<Option<u64>> {
    let dir = open_directory(root_fd, relative)?;
    let meta = dir.metadata()?;
    if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Ok(None);
    }
    let Some(lock) = owned_file(&dir, "lock", true)? else {
        return Ok(None);
    };
    if lock.try_lock().is_err() {
        return Ok(None);
    }
    let Some(journal) = owned_file(&dir, "journal.json", false)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    journal.take(MAX_JOURNAL + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_JOURNAL {
        return Ok(None);
    }
    let record: Record = serde_json::from_slice(&bytes)?;
    // Never garbage-collect the sole evidence of a verified but unacknowledged
    // publication, including a crash between hard-link and journal marker.
    if record.verified && owned_file(&dir, "receipt.ack", false)?.is_none() {
        return Ok(None);
    }
    let binding = &record.binding;
    if binding.root_id != root.root_id
        || binding.transfer_id <= 0
        || binding.expires_at.saturating_add(GRACE_SECONDS) > now
        || binding.ticket_fingerprint.len() != 64
        || !binding
            .ticket_fingerprint
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || record.offset > binding.size
        || record.published.is_some() && !record.verified
        || record.verified && (record.offset != binding.size || record.prefix != binding.sha256)
    {
        return Ok(None);
    }
    let expected = format!(
        "{RESERVED_PREFIX}{}",
        hex_lower(&Sha256::digest(serde_json::to_vec(&(
            binding.transfer_id,
            &binding.ticket_fingerprint
        ))?))
    );
    let normalized = ConfinedRoot::normalize_relative_path(&binding.path)?;
    if relative.file_name().and_then(|n| n.to_str()) != Some(expected.as_str())
        || relative.parent() != normalized.parent()
    {
        return Ok(None);
    }
    // Never recurse into or delete unknown entries. This also preserves corrupt/orphan journals.
    for entry in list_fd(&dir)?.take(6) {
        let name = entry?.file_name();
        if !matches!(
            name.to_str(),
            Some("lock" | "journal.json" | "journal.next" | "payload" | "receipt.ack")
        ) {
            return Ok(None);
        }
    }
    let payload = owned_file(&dir, "payload", false)?;
    let _next = owned_file(&dir, "journal.next", false)?;
    let released = if let Some(payload) = &payload {
        let meta = payload.metadata()?;
        if meta.nlink() == 1 { meta.len() } else { 0 }
    } else {
        0
    };
    // Never unlink the destination path, including a published hard link.
    root.ensure_available()?;
    let parent = open_directory(
        root_fd,
        relative
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let name = relative.file_name().ok_or_else(|| invalid("missing journal name"))?;
    let current = open_directory(&parent, Path::new(name))?.metadata()?;
    if current.dev() != meta.dev() || current.ino() != meta.ino() {
        return Ok(None);
    }
    unlink(&dir, "payload")?;
    unlink(&dir, "journal.next")?;
    dir.sync_all()?;
    // The record is removed last; interrupted cleanup may leave an empty orphan for operator review.
    unlink(&dir, "journal.json")?;
    unlink(&dir, "receipt.ack")?;
    unlink(&dir, "lock")?;
    rfs::unlinkat(&parent, name, AtFlags::REMOVEDIR).map_err(std::io::Error::from)?;
    parent.sync_all()?;
    Ok(Some(released))
}

impl JournalJanitor {
    pub fn step(&mut self, root: &ConfinedRoot, now: u64) -> MeshResult<CleanupReport> {
        #[cfg(not(target_pointer_width = "64"))]
        {
            let _ = (root, now, &self.stack);
            return Err(invalid("bounded directory-cookie maintenance requires 64-bit Linux"));
        }
        #[cfg(target_pointer_width = "64")]
        self.scan(root, now)
    }

    #[cfg(target_pointer_width = "64")]
    fn scan(&mut self, root: &ConfinedRoot, now: u64) -> MeshResult<CleanupReport> {
        use std::os::unix::ffi::OsStrExt;
        if let Err(err) = root.ensure_available() {
            self.stack.clear();
            return Err(err);
        }
        let fd = File::from(
            rfs::open(
                root.canonical_root(),
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(std::io::Error::from)?,
        );
        if !root.pin().matches_metadata(&fd.metadata()?) {
            self.stack.clear();
            return Err(MeshError::RootUnavailable(root.root_id));
        }
        if self.stack.is_empty() {
            self.stack.push(Cursor {
                path: PathBuf::new(),
                offset: 0,
                identity: None,
            });
        }
        let mut report = CleanupReport::default();
        while report.scanned < MAX_ENTRIES {
            let Some(cursor) = self.stack.last_mut() else {
                break;
            };
            let parent = cursor.path.clone();
            let dir = match open_directory(
                &fd,
                if parent.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    &parent
                },
            ) {
                Ok(dir) => dir,
                Err(_) => {
                    self.stack.pop();
                    report.skipped += 1;
                    report.scanned += 1;
                    continue;
                }
            };
            let meta = dir.metadata()?;
            let identity = (meta.dev(), meta.ino());
            if cursor.identity != Some(identity) {
                cursor.offset = 0;
                cursor.identity = Some(identity);
            }
            let mut reader = rfs::Dir::new(dir).map_err(std::io::Error::from)?;
            if cursor.offset != 0 && reader.seek(cursor.offset).is_err() {
                // A mutated directory can invalidate a cookie. Revisit next sweep.
                self.stack.pop();
                report.skipped += 1;
                report.scanned += 1;
                continue;
            }
            let entry = match reader.read() {
                Some(Ok(entry)) => entry,
                Some(Err(_)) => {
                    self.stack.pop();
                    report.skipped += 1;
                    report.scanned += 1;
                    continue;
                }
                None => {
                    self.stack.pop();
                    continue;
                }
            };
            cursor.offset = entry.offset();
            report.scanned += 1;
            let name = std::ffi::OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "."
                || name == ".."
                || !matches!(entry.file_type(), rfs::FileType::Directory | rfs::FileType::Unknown)
            {
                continue;
            }
            let relative = parent.join(name);
            if name.to_string_lossy().starts_with(RESERVED_PREFIX) {
                if let Ok(Some(receipt)) = receipt_one(root, &fd, &relative) {
                    report.receipt = Some((receipt, relative));
                    break;
                }
                match cleanup_one(root, &fd, &relative, now) {
                    Ok(Some(released)) => {
                        report.removed += 1;
                        report.released_payload_bytes = report.released_payload_bytes.saturating_add(released);
                    }
                    _ => report.skipped += 1,
                }
            } else if self.stack.len() < MAX_DEPTH {
                self.stack.push(Cursor {
                    path: relative,
                    offset: 0,
                    identity: None,
                });
            }
        }
        Ok(report)
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;
    use crate::transfer_recovery::{Binding, Recovery};
    use tokio::io::AsyncWriteExt;

    fn binding(id: i64, root_id: i64, path: &str, data: &[u8], expires: u64) -> Binding {
        Binding {
            ticket_fingerprint: hex_lower(&Sha256::digest(id.to_be_bytes())),
            transfer_id: id,
            peer_id: "fixture".into(),
            root_id,
            path: path.into(),
            size: data.len() as u64,
            sha256: hex_lower(&Sha256::digest(data)),
            expires_at: expires,
        }
    }

    fn journal_path(parent: &Path, binding: &Binding) -> PathBuf {
        let key = hex_lower(&Sha256::digest(
            serde_json::to_vec(&(binding.transfer_id, &binding.ticket_fingerprint)).unwrap(),
        ));
        parent.join(format!("{RESERVED_PREFIX}{key}"))
    }

    async fn journal(parent: &Path, binding: &Binding, data: &[u8], publish: bool) -> (Recovery, tokio::fs::File) {
        let (mut recovery, mut file, mut hash) = Recovery::open(
            &parent.join(Path::new(&binding.path).file_name().unwrap()),
            binding.clone(),
        )
        .await
        .unwrap();
        file.write_all(data).await.unwrap();
        hash.update(data);
        recovery.checkpoint(&file, data.len() as u64, &hash).await.unwrap();
        if publish {
            recovery.publish(&file, &binding.sha256).await.unwrap();
        }
        (recovery, file)
    }

    #[tokio::test]
    async fn removes_only_expired_owned_unlocked_journals_and_preserves_final_file() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let nested = base.join("nested");
        fs::create_dir(&nested).unwrap();
        let root = ConfinedRoot::open(2, base).unwrap();
        let bytes = b"fixture partial bytes";
        let now = 200_000;
        let old = now - GRACE_SECONDS - 1;
        let expired = binding(1, 2, "nested/expired.bin", bytes, old);
        let completed = binding(2, 2, "completed.bin", bytes, old);
        let locked = binding(3, 2, "locked.bin", bytes, old);
        let live = binding(4, 2, "live.bin", bytes, now + 1);
        let unknown = binding(5, 2, "unknown.bin", bytes, old);
        let recent = binding(6, 2, "recent.bin", bytes, now - 1);
        let wrong_root = binding(7, 3, "wrong.bin", bytes, old);
        let malformed = binding(8, 2, "malformed.bin", bytes, old);
        let symlinked = binding(9, 2, "symlinked.bin", bytes, old);
        drop(journal(&nested, &expired, bytes, false).await);
        drop(journal(base, &completed, bytes, true).await);
        let relative = journal_path(base, &completed).strip_prefix(base).unwrap().to_owned();
        let receipt = receipt_one(&root, &root_fd(&root).unwrap(), &relative)
            .unwrap()
            .unwrap();
        acknowledge_receipt(&root, &receipt, &relative).unwrap();
        let locked_guard = journal(base, &locked, bytes, false).await;
        drop(journal(base, &live, bytes, false).await);
        drop(journal(base, &unknown, bytes, false).await);
        drop(journal(base, &recent, bytes, false).await);
        drop(journal(base, &wrong_root, bytes, false).await);
        drop(journal(base, &malformed, bytes, false).await);
        drop(journal(base, &symlinked, bytes, false).await);
        fs::write(journal_path(base, &unknown).join("user-note.txt"), b"keep me").unwrap();
        fs::write(journal_path(base, &malformed).join("journal.json"), b"not-json").unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("keep"), b"outside").unwrap();
        fs::remove_file(journal_path(base, &symlinked).join("payload")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("keep"),
            journal_path(base, &symlinked).join("payload"),
        )
        .unwrap();
        std::os::unix::fs::symlink(outside.path(), base.join("other-directory")).unwrap();
        let final_inode = fs::metadata(base.join("completed.bin")).unwrap().ino();
        let mut janitor = JournalJanitor::default();
        let mut removed = 0;
        let mut released = 0;
        for _ in 0..3 {
            let report = janitor.step(&root, now).unwrap();
            assert!(report.scanned <= MAX_ENTRIES);
            removed += report.removed;
            released += report.released_payload_bytes;
        }
        assert_eq!(removed, 2);
        assert_eq!(released, bytes.len() as u64);
        assert!(!journal_path(&nested, &expired).exists());
        assert!(!journal_path(base, &completed).exists());
        assert_eq!(fs::metadata(base.join("completed.bin")).unwrap().ino(), final_inode);
        assert_eq!(fs::read(base.join("completed.bin")).unwrap(), bytes);
        for b in [&locked, &live, &unknown, &recent, &wrong_root, &malformed, &symlinked] {
            assert!(
                journal_path(base, b).exists(),
                "unexpected cleanup for {}",
                b.transfer_id
            );
        }
        assert_eq!(fs::read(outside.path().join("keep")).unwrap(), b"outside");
        drop(locked_guard);
        assert_eq!(janitor.step(&root, now).unwrap().removed, 1);
        assert!(!journal_path(base, &locked).exists());
    }

    #[tokio::test]
    async fn receipt_survives_expiry_restart_and_rejects_changed_publication() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let root = ConfinedRoot::open(2, base).unwrap();
        let bytes = b"published receipt fixture";
        let ticket = binding(11, 2, "receipt.bin", bytes, 1);
        drop(journal(base, &ticket, bytes, true).await);
        let relative = journal_path(base, &ticket).strip_prefix(base).unwrap().to_owned();
        let target = base.join("receipt.bin");
        let inode = fs::metadata(&target).unwrap().ino();
        let first = JournalJanitor::default().step(&root, 200_000).unwrap().receipt.unwrap();
        // No server acknowledgement: restart and scan again, even after expiry.
        let second = JournalJanitor::default().step(&root, 300_000).unwrap().receipt.unwrap();
        assert_eq!(first, second);
        assert!(base.join(&relative).exists());
        fs::write(&target, vec![b'x'; bytes.len()]).unwrap();
        assert!(
            JournalJanitor::default()
                .step(&root, 300_000)
                .unwrap()
                .receipt
                .is_none()
        );
        assert!(base.join(&relative).exists());
        fs::write(&target, bytes).unwrap();
        let (receipt, path) = JournalJanitor::default().step(&root, 300_000).unwrap().receipt.unwrap();
        acknowledge_receipt(&root, &receipt, &path).unwrap();
        assert_eq!(JournalJanitor::default().step(&root, 300_000).unwrap().removed, 1);
        assert_eq!(fs::metadata(&target).unwrap().ino(), inode);
        assert_eq!(fs::read(&target).unwrap(), bytes);
    }

    #[tokio::test]
    async fn receipt_requires_original_visible_inode_after_link_crash() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let root = ConfinedRoot::open(2, base).unwrap();
        let bytes = b"link crash fixture";
        let ticket = binding(12, 2, "visible.bin", bytes, 1);
        drop(journal(base, &ticket, bytes, false).await);
        let directory = journal_path(base, &ticket);
        let mut record: Record = serde_json::from_slice(&fs::read(directory.join("journal.json")).unwrap()).unwrap();
        record.verified = true;
        fs::write(directory.join("journal.json"), serde_json::to_vec(&record).unwrap()).unwrap();
        let target = base.join("visible.bin");
        assert!(
            JournalJanitor::default()
                .step(&root, 200_000)
                .unwrap()
                .receipt
                .is_none()
        );
        fs::write(&target, bytes).unwrap();
        assert!(
            JournalJanitor::default()
                .step(&root, 200_000)
                .unwrap()
                .receipt
                .is_none()
        );
        fs::remove_file(&target).unwrap();
        fs::hard_link(directory.join("payload"), &target).unwrap();
        let (receipt, path) = JournalJanitor::default().step(&root, 200_000).unwrap().receipt.unwrap();
        acknowledge_receipt(&root, &receipt, &path).unwrap();
        assert_eq!(JournalJanitor::default().step(&root, 200_000).unwrap().removed, 1);
        assert_eq!(fs::read(&target).unwrap(), bytes);
    }

    #[tokio::test]
    async fn bounded_scan_resumes_and_rejects_replaced_root_until_original_returns() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("shared");
        let parked = temp.path().join("parked");
        fs::create_dir(&base).unwrap();
        let root = ConfinedRoot::open(2, &base).unwrap();
        for n in 0..150 {
            fs::write(base.join(format!("ordinary-{n}")), b"untouched").unwrap();
        }
        let bytes = b"staged";
        let ticket = binding(10, 2, "old.bin", bytes, 1);
        drop(journal(&base, &ticket, bytes, false).await);
        let mut janitor = JournalJanitor::default();
        let first = janitor.step(&root, 200_000).unwrap();
        assert_eq!(first.scanned, MAX_ENTRIES);
        fs::rename(&base, &parked).unwrap();
        fs::create_dir(&base).unwrap();
        fs::write(base.join("replacement"), b"keep").unwrap();
        assert!(janitor.step(&root, 200_000).is_err());
        assert!(root.list_dir(None).await.is_err());
        assert!(root.prepare_write_target("never-create").await.is_err());
        assert!(!base.join("never-create").exists());
        assert_eq!(fs::read(base.join("replacement")).unwrap(), b"keep");
        fs::remove_file(base.join("replacement")).unwrap();
        fs::remove_dir(&base).unwrap();
        fs::rename(&parked, &base).unwrap();
        root.ensure_available().unwrap();
        for _ in 0..4 {
            assert!(janitor.step(&root, 200_000).unwrap().scanned <= MAX_ENTRIES);
        }
        assert!(!journal_path(&base, &ticket).exists());
        assert_eq!(fs::read(base.join("ordinary-149")).unwrap(), b"untouched");
    }
}

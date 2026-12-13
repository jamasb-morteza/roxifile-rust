//! Durable state for scoped transfers. The journal and payload share the destination filesystem.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::{MeshError, MeshResult, confined_fs::hex_lower};

pub(crate) const RESERVED_PREFIX: &str = ".roxifile-transfer-";
pub(crate) const MAX_JOURNAL: u64 = 8192;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Binding {
    pub ticket_fingerprint: String,
    pub transfer_id: i64,
    pub peer_id: String,
    pub root_id: i64,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub expires_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    pub(crate) binding: Binding,
    pub(crate) offset: u64,
    pub(crate) prefix: String,
    pub(crate) verified: bool,
    #[serde(default)]
    pub(crate) published: Option<FileIdentity>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    pub(crate) device: u64,
    pub(crate) inode: u64,
}

pub(crate) struct Recovery {
    directory: PathBuf,
    payload: PathBuf,
    final_path: PathBuf,
    record: Record,
    _lock: std::fs::File,
    directory_identity: FileIdentity,
    parent_identity: FileIdentity,
}

fn invalid(message: &str) -> MeshError {
    MeshError::Protocol(format!("recovery journal: {message}"))
}

async fn sync_directory(path: &Path) -> MeshResult<()> {
    #[cfg(unix)]
    File::open(path).await?.sync_all().await?;
    #[cfg(not(unix))]
    return Err(invalid("durable scoped transfer requires Unix directory sync"));
    #[cfg(unix)]
    Ok(())
}

async fn regular(path: &Path) -> MeshResult<std::fs::Metadata> {
    let meta = fs::symlink_metadata(path).await?;
    if !meta.is_file() {
        return Err(invalid("expected regular file"));
    }
    Ok(meta)
}

async fn absent(path: &Path) -> MeshResult<bool> {
    match fs::symlink_metadata(path).await {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

async fn identity(path: &Path) -> MeshResult<FileIdentity> {
    let meta = regular(path).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            device: meta.dev(),
            inode: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        Err(invalid("file identity unsupported"))
    }
}

async fn directory_identity(path: &Path) -> MeshResult<FileIdentity> {
    let meta = fs::symlink_metadata(path).await?;
    if !meta.is_dir() {
        return Err(invalid("expected directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            device: meta.dev(),
            inode: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        Err(invalid("directory identity unsupported"))
    }
}

async fn directory_identity_of_parent(path: &Path) -> MeshResult<FileIdentity> {
    directory_identity(path.parent().ok_or_else(|| invalid("missing parent"))?).await
}

async fn same_file(a: &Path, b: &Path) -> MeshResult<bool> {
    Ok(identity(a).await? == identity(b).await?)
}

impl Recovery {
    pub async fn open(final_path: &Path, binding: Binding) -> MeshResult<(Self, File, Sha256)> {
        // The current no-replace publication contract uses Linux filesystem semantics.
        // Android SAF/SELinux and other platforms need their own validated publication adapter.
        if !cfg!(target_os = "linux") {
            return Err(invalid("durable scoped publication is only supported on Linux"));
        }
        let parent = final_path
            .parent()
            .ok_or_else(|| invalid("destination parent missing"))?;
        let key = hex_lower(&Sha256::digest(serde_json::to_vec(&(
            binding.transfer_id,
            &binding.ticket_fingerprint,
        ))?));
        let directory = parent.join(format!("{RESERVED_PREFIX}{key}"));
        let payload = directory.join("payload");
        let journal = directory.join("journal.json");
        let fresh = absent(&directory).await?;
        if fresh {
            if !absent(final_path).await? {
                return Err(invalid("destination already exists"));
            }
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&directory)?;
            sync_directory(parent).await?;
        }
        let meta = fs::symlink_metadata(&directory).await?;
        if !meta.is_dir() {
            return Err(invalid("journal directory is not a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.mode() & 0o077 != 0 {
                return Err(invalid("journal directory is not private"));
            }
        }
        // An OS file lock prevents another local agent process from owning this journal.
        let lock_path = directory.join("lock");
        let lock = if fresh {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)?
        } else {
            regular(&lock_path).await?;
            std::fs::OpenOptions::new().write(true).open(&lock_path)?
        };
        lock.try_lock().map_err(|_| invalid("transfer already owned"))?;

        let record = if fresh {
            let file = OpenOptions::new().write(true).create_new(true).open(&payload).await?;
            file.sync_all().await?;
            Record {
                binding: binding.clone(),
                offset: 0,
                prefix: hex_lower(&Sha256::digest([])),
                verified: false,
                published: None,
            }
        } else {
            if regular(&journal).await?.len() > MAX_JOURNAL {
                return Err(invalid("oversized journal"));
            }
            serde_json::from_slice::<Record>(&fs::read(&journal).await?)?
        };
        let mut original = record.binding.clone();
        original.expires_at = binding.expires_at;
        if original != binding
            || record.published.is_some() && !record.verified
            || record.offset > binding.size
            || record.verified && (record.offset != binding.size || record.prefix != binding.sha256)
        {
            return Err(invalid("ticket or source version changed"));
        }
        if let Some(published) = &record.published {
            if absent(final_path).await? || &identity(final_path).await? != published {
                return Err(invalid("published destination was removed or replaced"));
            }
        } else if !absent(final_path).await? && (!record.verified || !same_file(&payload, final_path).await?) {
            return Err(invalid("destination already exists or publication identity changed"));
        }
        let directory_identity = directory_identity(&directory).await?;
        let parent_identity = directory_identity_of_parent(final_path).await?;
        let mut recovery = Self {
            directory_identity,
            parent_identity,
            directory,
            payload,
            final_path: final_path.to_owned(),
            record,
            _lock: lock,
        };
        if fresh || recovery.record.binding.expires_at < binding.expires_at {
            recovery.record.binding.expires_at = binding.expires_at;
            recovery.persist(&recovery.record).await?;
        }
        let data_path = if recovery.record.published.is_some() {
            &recovery.final_path
        } else {
            &recovery.payload
        };
        let meta = regular(data_path).await?;
        if meta.len() < recovery.record.offset || recovery.record.verified && meta.len() != recovery.record.offset {
            return Err(invalid("checkpoint payload length changed"));
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(recovery.record.published.is_none())
            .open(data_path)
            .await?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut remaining = recovery.record.offset;
        while remaining != 0 {
            let count = remaining.min(buffer.len() as u64) as usize;
            file.read_exact(&mut buffer[..count]).await?;
            hasher.update(&buffer[..count]);
            remaining -= count as u64;
        }
        if hex_lower(&hasher.clone().finalize()) != recovery.record.prefix {
            return Err(invalid("checkpoint payload digest changed"));
        }
        if !recovery.record.verified {
            // Discard only the uncommitted tail after a process/power interruption.
            file.set_len(recovery.record.offset).await?;
        }
        file.seek(std::io::SeekFrom::Start(recovery.record.offset)).await?;
        Ok((recovery, file, hasher))
    }

    pub async fn renew_expiry(&mut self, expires_at: u64) -> MeshResult<()> {
        if expires_at > self.record.binding.expires_at {
            let mut next = self.record.clone();
            next.binding.expires_at = expires_at;
            self.persist(&next).await?;
            self.record = next;
        }
        Ok(())
    }

    pub fn offset(&self) -> u64 {
        self.record.offset
    }
    pub fn prefix(&self) -> &str {
        &self.record.prefix
    }

    async fn ensure_paths(&self) -> MeshResult<()> {
        if directory_identity(&self.directory).await? != self.directory_identity
            || directory_identity_of_parent(&self.final_path).await? != self.parent_identity
        {
            return Err(invalid("destination directory changed"));
        }
        Ok(())
    }

    async fn persist(&self, record: &Record) -> MeshResult<()> {
        self.ensure_paths().await?;
        let journal = self.directory.join("journal.json");
        let temp = self.directory.join("journal.next");
        if !absent(&temp).await? {
            regular(&temp).await?;
            fs::remove_file(&temp).await?;
        }
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temp).await?;
        file.write_all(&serde_json::to_vec(record)?).await?;
        file.sync_all().await?;
        drop(file);
        fs::rename(&temp, &journal).await?;
        sync_directory(&self.directory).await
    }

    pub async fn checkpoint(&mut self, file: &File, offset: u64, hash: &Sha256) -> MeshResult<()> {
        self.ensure_paths().await?;
        if self.record.verified || offset < self.record.offset || offset > self.record.binding.size {
            return Err(invalid("invalid checkpoint"));
        }
        file.sync_data().await?;
        let mut next = self.record.clone();
        next.offset = offset;
        next.prefix = hex_lower(&hash.clone().finalize());
        self.persist(&next).await?;
        self.record = next;
        Ok(())
    }

    pub async fn acknowledge(&self) -> MeshResult<()> {
        self.ensure_paths().await?;
        if self.record.published.is_none() {
            return Err(invalid("publication not recorded"));
        }
        let marker = self.directory.join("receipt.ack");
        match OpenOptions::new().write(true).create_new(true).open(&marker).await {
            Ok(file) => file.sync_all().await?,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                regular(&marker).await?;
            }
            Err(err) => return Err(err.into()),
        }
        sync_directory(&self.directory).await
    }

    pub async fn publish(&mut self, file: &File, sha256: &str) -> MeshResult<()> {
        self.ensure_paths().await?;
        if sha256 != self.record.binding.sha256 || file.metadata().await?.len() != self.record.binding.size {
            return Err(invalid("source digest or size mismatch"));
        }
        file.sync_all().await?;
        if !self.record.verified {
            let mut next = self.record.clone();
            next.offset = next.binding.size;
            next.prefix = sha256.to_owned();
            next.verified = true;
            self.persist(&next).await?;
            self.record = next;
        }
        self.ensure_paths().await?;
        if let Some(published) = &self.record.published {
            if &identity(&self.final_path).await? != published {
                return Err(invalid("publication identity changed"));
            }
        } else {
            if absent(&self.final_path).await? {
                fs::hard_link(&self.payload, &self.final_path).await?;
            } else if !same_file(&self.payload, &self.final_path).await? {
                return Err(invalid("publication identity changed"));
            }
            sync_directory(self.final_path.parent().ok_or_else(|| invalid("missing parent"))?).await?;
            let mut next = self.record.clone();
            next.published = Some(identity(&self.final_path).await?);
            self.persist(&next).await?;
            self.record = next;
        }
        // Once the publication identity is durable, the journal retains metadata only.
        // On a crash after the marker but before unlink, retry cleans the same inode.
        if !absent(&self.payload).await? {
            if !same_file(&self.payload, &self.final_path).await? {
                return Err(invalid("journal payload identity changed"));
            }
            fs::remove_file(&self.payload).await?;
            sync_directory(&self.directory).await?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn binding(bytes: &[u8]) -> Binding {
        Binding {
            ticket_fingerprint: "fixture-ticket-fingerprint".into(),
            transfer_id: 1,
            peer_id: "fixture-peer".into(),
            root_id: 2,
            path: "output.bin".into(),
            size: bytes.len() as u64,
            sha256: hex_lower(&Sha256::digest(bytes)),
            expires_at: 4_000_000_000,
        }
    }

    #[tokio::test]
    async fn exclusive_lock_uncommitted_tail_and_corrupted_prefix() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("output.bin");
        let bytes = b"durable prefix plus uncommitted tail";
        let bound = binding(bytes);
        let (mut journal, mut file, mut hash) = Recovery::open(&target, bound.clone()).await.unwrap();
        assert!(Recovery::open(&target, bound.clone()).await.is_err());
        let committed = 14;
        file.write_all(&bytes[..committed]).await.unwrap();
        hash.update(&bytes[..committed]);
        journal.checkpoint(&file, committed as u64, &hash).await.unwrap();
        file.write_all(&bytes[committed..]).await.unwrap();
        file.sync_all().await.unwrap();
        let payload = journal.payload.clone();
        drop(file);
        drop(journal);
        let (journal, file, _) = Recovery::open(&target, bound.clone()).await.unwrap();
        assert_eq!(journal.offset(), committed as u64);
        assert_eq!(file.metadata().await.unwrap().len(), committed as u64);
        drop(file);
        drop(journal);
        std::fs::write(&payload, vec![b'x'; committed]).unwrap();
        assert!(Recovery::open(&target, bound).await.is_err());
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn reconciles_link_before_receipt_and_does_not_replace_existing_inode() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("output.bin");
        let bytes = b"verified publication fixture";
        let bound = binding(bytes);
        let (mut journal, mut file, mut hash) = Recovery::open(&target, bound.clone()).await.unwrap();
        file.write_all(bytes).await.unwrap();
        hash.update(bytes);
        journal.checkpoint(&file, bytes.len() as u64, &hash).await.unwrap();
        // Recreate the exact durable boundary after the verified record and hard link,
        // before publication identity was committed. No production fault hook.
        let mut verified = journal.record.clone();
        verified.verified = true;
        journal.persist(&verified).await.unwrap();
        fs::hard_link(&journal.payload, &target).await.unwrap();
        sync_directory(temp.path()).await.unwrap();
        let inode = std::fs::metadata(&target).unwrap().ino();
        drop(file);
        drop(journal);
        let (mut journal, file, _) = Recovery::open(&target, bound.clone()).await.unwrap();
        journal.publish(&file, &bound.sha256).await.unwrap();
        assert_eq!(std::fs::metadata(&target).unwrap().ino(), inode);
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert!(!journal.payload.exists());
        drop(file);
        drop(journal);
        let replacement = temp.path().join("replacement.bin");
        std::fs::write(&replacement, bytes).unwrap();
        std::fs::rename(replacement, &target).unwrap();
        assert!(Recovery::open(&target, bound).await.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
    }
}

#[cfg(all(test, not(target_os = "linux")))]
#[tokio::test]
async fn unsupported_platform_rejects_scoped_publication_without_writes() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("output.bin");
    let binding = Binding {
        ticket_fingerprint: "fixture".into(),
        transfer_id: 1,
        peer_id: "fixture".into(),
        root_id: 1,
        path: "output.bin".into(),
        size: 0,
        sha256: hex_lower(&Sha256::digest([])),
        expires_at: 4_000_000_000,
    };
    let result = Recovery::open(&target, binding).await;
    assert!(matches!(result, Err(MeshError::Protocol(message)) if message.contains("only supported on Linux")));
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
}

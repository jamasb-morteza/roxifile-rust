use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::RwLock;

use crate::{MeshError, MeshResult};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfinedFileEntry {
    pub name: String,
    pub relative_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_unix: Option<i64>,
}

/// A filesystem root explicitly shared with the RoxiFile Storage Mesh.
/// Every access is canonicalized and checked against `canonical_root` to prevent
/// symlink escapes, `..` traversal, and arbitrary host filesystem reads/writes.
#[derive(Clone, Debug)]
pub struct ConfinedRoot {
    pub root_id: i64,
    canonical_root: PathBuf,
    #[cfg(target_os = "linux")]
    pin: RootPin,
}

/// Linux root identity is deliberately not rebound automatically on a changed mount.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RootPin {
    configured_path: PathBuf,
    canonical_path: PathBuf,
    device: u64,
    inode: u64,
}

#[cfg(target_os = "linux")]
impl RootPin {
    pub fn capture(path: &Path) -> MeshResult<Self> {
        use std::os::unix::fs::MetadataExt;
        let configured_path = std::path::absolute(path)?;
        let canonical_path = std::fs::canonicalize(&configured_path)?;
        let meta = std::fs::metadata(&canonical_path)?;
        if !meta.is_dir() {
            return Err(MeshError::PathViolation("root is not a directory".into()));
        }
        Ok(Self {
            configured_path,
            canonical_path,
            device: meta.dev(),
            inode: meta.ino(),
        })
    }

    pub fn matches_path(&self, path: &Path) -> bool {
        std::path::absolute(path).is_ok_and(|path| path == self.configured_path)
    }

    pub fn identity_label(&self) -> String {
        format!("linux-dev-{}-ino-{}", self.device, self.inode)
    }

    pub fn matches_metadata(&self, meta: &std::fs::Metadata) -> bool {
        use std::os::unix::fs::MetadataExt;
        meta.is_dir() && meta.dev() == self.device && meta.ino() == self.inode
    }
}

impl ConfinedRoot {
    #[cfg(target_os = "linux")]
    pub fn from_pin(root_id: i64, pin: RootPin) -> Self {
        Self {
            root_id,
            canonical_root: pin.canonical_path.clone(),
            pin,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn pin(&self) -> &RootPin {
        &self.pin
    }

    pub fn ensure_available(&self) -> MeshResult<()> {
        #[cfg(target_os = "linux")]
        {
            let actual = RootPin::capture(&self.pin.configured_path);
            if actual.as_ref().ok() != Some(&self.pin) {
                return Err(MeshError::RootUnavailable(self.root_id));
            }
        }
        #[cfg(not(target_os = "linux"))]
        if !self.canonical_root.is_dir() {
            return Err(MeshError::RootUnavailable(self.root_id));
        }
        Ok(())
    }

    pub fn open(root_id: i64, host_path: impl AsRef<Path>) -> MeshResult<Self> {
        #[cfg(target_os = "linux")]
        let pin = RootPin::capture(host_path.as_ref())?;
        #[cfg(target_os = "linux")]
        let canonical_root = pin.canonical_path.clone();
        #[cfg(not(target_os = "linux"))]
        let canonical_root = std::fs::canonicalize(host_path.as_ref())?;
        if !canonical_root.is_dir() {
            return Err(MeshError::PathViolation(
                "shared root path must be an existing directory".to_owned(),
            ));
        }
        Ok(Self {
            root_id,
            canonical_root,
            #[cfg(target_os = "linux")]
            pin,
        })
    }

    #[cfg(target_os = "linux")]
    pub fn capacity_bytes(&self) -> MeshResult<(u64, u64)> {
        use rustix::fs::{self, Mode, OFlags};
        self.ensure_available()?;
        let fd = std::fs::File::from(
            fs::open(
                &self.canonical_root,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(std::io::Error::from)?,
        );
        if !self.pin.matches_metadata(&fd.metadata()?) {
            return Err(MeshError::RootUnavailable(self.root_id));
        }
        let stat = fs::fstatvfs(&fd).map_err(std::io::Error::from)?;
        Ok((
            stat.f_blocks.saturating_mul(stat.f_frsize),
            stat.f_bavail.saturating_mul(stat.f_frsize),
        ))
    }

    pub fn canonical_root(&self) -> &Path {
        &self.canonical_root
    }

    /// Normalizes a confined relative path (`foo/bar.txt`) while rejecting leading slashes,
    /// backslashes, control/NUL chars, `.`, `..`, Windows drive prefixes, and `.roxifile.part` suffixes.
    pub fn normalize_relative_path(raw: &str) -> MeshResult<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 512 || trimmed.chars().any(|c| c.is_control() || c == '\0') {
            return Err(MeshError::PathViolation("empty or control-character path".to_owned()));
        }
        if trimmed.starts_with('/') || trimmed.contains('\\') || trimmed.contains(':') {
            return Err(MeshError::PathViolation(
                "absolute prefix, backslash, or drive separator rejected".to_owned(),
            ));
        }
        let mut rel = PathBuf::new();
        for seg in trimmed.split('/').filter(|s| !s.is_empty()) {
            if seg.starts_with(crate::transfer_recovery::RESERVED_PREFIX) || seg.ends_with(".roxifile.part") {
                return Err(MeshError::PathViolation("internal transfer state path".into()));
            }
            if seg == "." || seg == ".." {
                return Err(MeshError::PathViolation("parent traversal segment rejected".to_owned()));
            }
            let p = Path::new(seg);
            let mut comps = p.components();
            match (comps.next(), comps.next()) {
                (Some(Component::Normal(os)), None) => rel.push(os),
                _ => {
                    return Err(MeshError::PathViolation("non-normal path component".to_owned()));
                }
            }
        }
        if rel.as_os_str().is_empty() {
            return Err(MeshError::PathViolation("resolved relative path is empty".to_owned()));
        }
        Ok(rel)
    }

    /// Resolves an existing file or directory strictly inside this root (blocks symlink escapes).
    pub async fn resolve_existing(&self, raw_rel: &str) -> MeshResult<PathBuf> {
        self.ensure_available()?;
        let rel = Self::normalize_relative_path(raw_rel)?;
        let candidate = self.canonical_root.join(&rel);
        let canonical = fs::canonicalize(&candidate).await?;
        if !canonical.starts_with(&self.canonical_root) {
            return Err(MeshError::PathViolation(
                "symlink or path escaped confined root".to_owned(),
            ));
        }
        let relative = canonical
            .strip_prefix(&self.canonical_root)
            .map_err(|_| MeshError::PathViolation("escaped root".into()))?;
        if relative.components().any(|c| {
            c.as_os_str()
                .to_string_lossy()
                .starts_with(crate::transfer_recovery::RESERVED_PREFIX)
        }) {
            return Err(MeshError::PathViolation("internal transfer state path".into()));
        }
        Ok(canonical)
    }

    /// Validates a destination write path, creating confined subdirectories safely after verifying
    /// each existing ancestor does not symlink outside `canonical_root`.
    pub async fn prepare_write_target(&self, raw_rel: &str) -> MeshResult<PathBuf> {
        self.prepare_write_target_internal(raw_rel, false).await
    }

    pub(crate) fn verify_volume(&self, metadata: &std::fs::Metadata) -> MeshResult<()> {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.dev() != self.pin.device {
                return Err(MeshError::PathViolation(
                    "destination crosses reserved storage volume".into(),
                ));
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = metadata;
        Ok(())
    }

    async fn prepare_write_target_internal(&self, raw_rel: &str, scoped: bool) -> MeshResult<PathBuf> {
        self.ensure_available()?;
        let rel = Self::normalize_relative_path(raw_rel)?;
        let mut cur = self.canonical_root.clone();
        let components: Vec<_> = rel.components().collect();
        for (idx, comp) in components.iter().enumerate() {
            let is_last = idx + 1 == components.len();
            cur.push(comp);
            if !is_last {
                match fs::symlink_metadata(&cur).await {
                    Ok(meta) => {
                        if scoped {
                            self.verify_volume(&meta)?;
                        }
                        if meta.file_type().is_symlink() {
                            return Err(MeshError::PathViolation(
                                "cannot traverse through symlink directory on write".to_owned(),
                            ));
                        }
                        let canon = fs::canonicalize(&cur).await?;
                        if !canon.starts_with(&self.canonical_root) || !canon.is_dir() {
                            return Err(MeshError::PathViolation(
                                "parent path is not a confined directory".to_owned(),
                            ));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        fs::create_dir(&cur).await?;
                    }
                    Err(e) => return Err(MeshError::Io(e)),
                }
            } else if let Ok(meta) = fs::symlink_metadata(&cur).await
                && meta.file_type().is_symlink()
            {
                return Err(MeshError::PathViolation(
                    "refusing to overwrite symlink at target path".to_owned(),
                ));
            }
        }
        Ok(cur)
    }

    pub async fn part_file_path(&self, raw_rel: &str) -> MeshResult<(PathBuf, PathBuf)> {
        self.part_file_path_internal(raw_rel, false).await
    }

    pub(crate) async fn part_file_path_internal(&self, raw_rel: &str, scoped: bool) -> MeshResult<(PathBuf, PathBuf)> {
        let final_path = self.prepare_write_target_internal(raw_rel, scoped).await?;
        if scoped {
            let parent = final_path
                .parent()
                .ok_or_else(|| MeshError::PathViolation("missing destination parent".into()))?;
            self.verify_volume(&fs::metadata(parent).await?)?;
        }
        let mut part_os = final_path.as_os_str().to_os_string();
        part_os.push(".roxifile.part");
        Ok((final_path, PathBuf::from(part_os)))
    }

    pub async fn stat(&self, raw_rel: &str) -> MeshResult<ConfinedFileEntry> {
        let rel = Self::normalize_relative_path(raw_rel)?;
        let canonical = self.resolve_existing(raw_rel).await?;
        let meta = fs::metadata(&canonical).await?;
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        let name = rel.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        Ok(ConfinedFileEntry {
            name,
            relative_path: rel.to_string_lossy().replace('\\', "/"),
            is_dir: meta.is_dir(),
            size_bytes: if meta.is_file() { meta.len() } else { 0 },
            modified_unix,
        })
    }

    pub async fn list_dir(&self, raw_rel: Option<&str>) -> MeshResult<Vec<ConfinedFileEntry>> {
        self.ensure_available()?;
        let base_dir = match raw_rel.map(str::trim).filter(|s| !s.is_empty() && *s != ".") {
            Some(rel) => self.resolve_existing(rel).await?,
            None => self.canonical_root.clone(),
        };
        let mut entries = fs::read_dir(&base_dir).await?;
        let mut out = Vec::new();
        while let Some(entry) = entries.next_entry().await? {
            let file_name = entry.file_name();
            let name_str = file_name.to_string_lossy();
            if name_str.ends_with(".roxifile.part") || name_str.starts_with(crate::transfer_recovery::RESERVED_PREFIX) {
                continue;
            }
            let meta = entry.metadata().await?;
            let Ok(canon) = fs::canonicalize(entry.path()).await else {
                continue;
            };
            if !canon.starts_with(&self.canonical_root) {
                continue;
            }
            let rel_path = canon
                .strip_prefix(&self.canonical_root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if rel_path
                .split('/')
                .any(|seg| seg.starts_with(crate::transfer_recovery::RESERVED_PREFIX))
            {
                continue;
            }
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);
            out.push(ConfinedFileEntry {
                name: name_str.into_owned(),
                relative_path: rel_path,
                is_dir: meta.is_dir(),
                size_bytes: if meta.is_file() { meta.len() } else { 0 },
                modified_unix,
            });
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
        Ok(out)
    }

    pub async fn read_range(&self, raw_rel: &str, offset: u64, len: usize) -> MeshResult<Vec<u8>> {
        let path = self.resolve_existing(raw_rel).await?;
        let mut file = File::open(&path).await?;
        file.seek(std::io::SeekFrom::Start(offset)).await?;
        let capped = len.min(4 * 1024 * 1024);
        let mut buf = vec![0u8; capped];
        let mut read_total = 0usize;
        while read_total < capped {
            let n = file.read(&mut buf[read_total..]).await?;
            if n == 0 {
                break;
            }
            read_total += n;
        }
        buf.truncate(read_total);
        Ok(buf)
    }

    pub async fn sha256_file(&self, path: &Path) -> MeshResult<(String, u64)> {
        self.ensure_available()?;
        let mut file = File::open(path).await?;
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 65536];
        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total += n as u64;
        }
        Ok((hex_lower(&hasher.finalize()), total))
    }
}

pub fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[derive(Clone, Default)]
pub struct RootRegistry {
    roots: Arc<RwLock<HashMap<i64, ConfinedRoot>>>,
}

impl RootRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn register(&self, root: ConfinedRoot) {
        self.roots.write().await.insert(root.root_id, root);
    }

    pub async fn get(&self, root_id: i64) -> MeshResult<ConfinedRoot> {
        let root = self
            .roots
            .read()
            .await
            .get(&root_id)
            .cloned()
            .ok_or(MeshError::RootUnavailable(root_id))?;
        root.ensure_available()?;
        Ok(root)
    }

    pub async fn registered_ids(&self) -> Vec<i64> {
        self.roots.read().await.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn confined_root_blocks_traversal_and_symlink_escape() {
        let base = tempfile::tempdir().unwrap();
        let shared = base.path().join("shared");
        let outside = base.path().join("secret");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("token.txt"), b"top-secret").unwrap();
        std::fs::write(shared.join("hello.txt"), b"hello-mesh").unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("token.txt"), shared.join("escape-link")).unwrap();

        let root = ConfinedRoot::open(7, &shared).unwrap();
        assert_eq!(root.read_range("hello.txt", 0, 32).await.unwrap(), b"hello-mesh");

        for bad in ["../secret/token.txt", "/etc/passwd", "a\\b", "C:\\x", "sub/./x"] {
            assert!(matches!(
                root.resolve_existing(bad).await,
                Err(MeshError::PathViolation(_))
            ));
        }

        #[cfg(unix)]
        assert!(matches!(
            root.resolve_existing("escape-link").await,
            Err(MeshError::PathViolation(_))
        ));
    }
}

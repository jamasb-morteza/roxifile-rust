//! Files for the Linux Telegram bridge are anchored to the selected mount, including at publication.
use crate::{
    MeshError, MeshResult,
    confined_fs::{ConfinedRoot, hex_lower},
    storage_lifecycle::root_fd,
};
use rustix::fs::{self, Mode, OFlags, RenameFlags, ResolveFlags};
use sha2::{Digest, Sha256};
use std::{ffi::OsString, fs::File, io, os::unix::fs::MetadataExt, path::Path};

const RESOLVE: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_XDEV);

fn invalid(reason: &str) -> MeshError {
    MeshError::PathViolation(reason.into())
}

fn open_file(parent: &File, name: &Path, flags: OFlags) -> io::Result<File> {
    let mode = if flags.contains(OFlags::CREATE) {
        Mode::RUSR | Mode::WUSR
    } else {
        Mode::empty()
    };
    Ok(fs::openat2(
        parent,
        name,
        flags | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        mode,
        RESOLVE,
    )?
    .into())
}

pub fn open_source(root: &ConfinedRoot, path: &str) -> MeshResult<tokio::fs::File> {
    let relative = ConfinedRoot::normalize_relative_path(path)?;
    let file = open_file(&root_fd(root)?, &relative, OFlags::RDONLY)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(invalid("expected a single regular source file"));
    }
    Ok(tokio::fs::File::from_std(file))
}

pub struct Target {
    parent: File,
    name: OsString,
    partial: String,
    staged: Option<tokio::fs::File>,
}

impl Target {
    pub fn open(root: &ConfinedRoot, path: &str, request_id: &str, can_recover: bool) -> MeshResult<Self> {
        let relative = ConfinedRoot::normalize_relative_path(path)?;
        let name = relative
            .file_name()
            .ok_or_else(|| invalid("missing target"))?
            .to_owned();
        let mut parent = root_fd(root)?;
        for part in relative.parent().ok_or_else(|| invalid("missing parent"))?.iter() {
            let path = Path::new(part);
            let flags = OFlags::RDONLY | OFlags::DIRECTORY;
            parent = match open_file(&parent, path, flags) {
                Ok(dir) => dir,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    fs::mkdirat(&parent, part, Mode::RWXU).map_err(io::Error::from)?;
                    parent.sync_all()?;
                    open_file(&parent, path, flags)?
                }
                Err(e) => return Err(e.into()),
            };
        }
        let key = hex_lower(&Sha256::digest(request_id.as_bytes()));
        let partial = format!(".roxifile-transfer-telegram-{key}.part");
        let stage = match open_file(&parent, Path::new(&name), OFlags::RDONLY) {
            Ok(_) if can_recover => None,
            Ok(_) => return Err(invalid("destination already exists")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let flags = OFlags::RDWR | OFlags::CREATE;
                let f = open_file(&parent, Path::new(&partial), flags)?;
                f.try_lock().map_err(|_| MeshError::PeerNotReady)?;
                let m = f.metadata()?;
                if !m.is_file()
                    || m.nlink() != 1
                    || m.uid() != rustix::process::geteuid().as_raw()
                    || m.mode() & 0o077 != 0
                {
                    return Err(invalid("unexpected staging file"));
                }
                parent.sync_all()?;
                Some(tokio::fs::File::from_std(f))
            }
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            parent,
            name,
            partial,
            staged: stage,
        })
    }

    pub fn stage(&mut self) -> Option<&mut tokio::fs::File> {
        self.staged.as_mut()
    }

    pub async fn publish(&self, root: &ConfinedRoot, path: &str) -> MeshResult<tokio::fs::File> {
        root.ensure_available()?;
        if let Some(file) = &self.staged {
            let meta = file.metadata().await?;
            let stage = open_file(&self.parent, Path::new(&self.partial), OFlags::RDONLY)?.metadata()?;
            if meta.ino() != stage.ino() || meta.nlink() != 1 || !meta.is_file() {
                return Err(invalid("staged file changed"));
            }
            let relative = ConfinedRoot::normalize_relative_path(path)?;
            let dir = root_fd(root)?;
            let dir = match relative.parent().filter(|p| !p.as_os_str().is_empty()) {
                Some(parent) => open_file(&dir, parent, OFlags::RDONLY | OFlags::DIRECTORY)?,
                None => dir,
            };
            if self.parent.metadata()?.ino() != dir.metadata()?.ino() {
                return Err(invalid("target directory changed"));
            }
            fs::renameat_with(
                &self.parent,
                self.partial.as_str(),
                &dir,
                &self.name,
                RenameFlags::NOREPLACE,
            )
            .map_err(|e| {
                if e == rustix::io::Errno::EXIST {
                    invalid("destination already exists")
                } else {
                    MeshError::Io(e.into())
                }
            })?;
            dir.sync_all()?;
        }
        let final_file = open_source(root, path)?;
        if let Some(file) = &self.staged
            && file.metadata().await?.ino() != final_file.metadata().await?.ino()
        {
            return Err(invalid("published destination changed"));
        }
        Ok(final_file)
    }
}

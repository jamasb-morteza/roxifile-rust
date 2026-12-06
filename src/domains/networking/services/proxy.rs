//! Operator-only SOCKS5 configuration. Never include a URL in diagnostics.
use crate::domains::telegram::registry::SessionError;
use rustix::fs::{self, Mode, OFlags};
use std::{ffi::OsString, fs::File, io::Read, os::unix::fs::MetadataExt, path::Path};

const MAX_URL: usize = 2048;

#[derive(Clone, PartialEq, Eq)]
pub struct ProxyRoute(String);

impl ProxyRoute {
    pub fn parse(raw: &str) -> Result<Self, SessionError> {
        if raw.len() > MAX_URL
            || !raw.starts_with("socks5://")
            || raw.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return Err(SessionError::Unavailable);
        }
        let url = url::Url::parse(raw).map_err(|_| SessionError::Unavailable)?;
        if url.scheme() != "socks5"
            || url.host().is_none()
            || url.port().is_none_or(|p| p == 0)
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
            || url.username().len() > 255
            || url.password().is_some_and(|p| p.len() > 255)
            || (url.username().is_empty() && url.password().is_some())
        {
            return Err(SessionError::Unavailable);
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[cfg(feature = "grammers-client")]
    pub(crate) fn into_url(self) -> String {
        self.0
    }
}

/// Grammers 0.12 wraps SOCKS negotiation/connect errors directly as the
/// inner io::Error payload before handing the requested RPC to the sender.
/// Generic socket errors (including ConnectionAborted) are NOT evidence.
#[cfg(feature = "grammers-client")]
pub(crate) fn before_dispatch(error: &grammers_client::InvocationError) -> bool {
    matches!(error, grammers_client::InvocationError::Io(io)
        if io.get_ref().is_some_and(|inner| inner.is::<tokio_socks::Error>()))
}

/// A pinned owner-only directory and a replaceable owner-only file. The
/// operator publishes a complete new value with an atomic rename.
pub struct ProxyFile {
    directory: File,
    name: OsString,
}

impl ProxyFile {
    pub fn open(path: &Path) -> Result<Self, SessionError> {
        let parent = path
            .parent()
            .filter(|p| p.is_absolute())
            .ok_or(SessionError::Unavailable)?;
        let name = path.file_name().ok_or(SessionError::Unavailable)?.to_owned();
        let directory = File::from(
            fs::open(
                parent,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| SessionError::Unavailable)?,
        );
        let control = Self { directory, name };
        control.check_directory()?;
        Ok(control)
    }

    fn check_directory(&self) -> Result<(), SessionError> {
        let meta = self.directory.metadata().map_err(|_| SessionError::Unavailable)?;
        if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o777 != 0o700 {
            return Err(SessionError::Unavailable);
        }
        Ok(())
    }

    pub fn read(&self) -> Result<ProxyRoute, SessionError> {
        // The pinned directory can lose its private permissions after open.
        // Do not accept another route until the operator restores the contract.
        self.check_directory()?;
        let file = File::from(
            fs::openat(
                &self.directory,
                &self.name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| SessionError::Unavailable)?,
        );
        let meta = file.metadata().map_err(|_| SessionError::Unavailable)?;
        if !meta.is_file()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o777 != 0o600
            || meta.nlink() != 1
            || meta.len() > (MAX_URL + 2) as u64
        {
            return Err(SessionError::Unavailable);
        }
        let mut bytes = Vec::new();
        file.take((MAX_URL + 3) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| SessionError::Unavailable)?;
        if bytes.len() > MAX_URL + 2 {
            return Err(SessionError::Unavailable);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| SessionError::Unavailable)?;
        let text = text.strip_suffix('\n').unwrap_or(text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        self.check_directory()?;
        ProxyRoute::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[cfg(feature = "grammers-client")]
    #[test]
    fn proxy_failure_evidence_requires_the_typed_socks_setup_error() {
        use grammers_client::InvocationError;
        use std::io::{Error, ErrorKind};
        let typed = InvocationError::Io(Error::new(
            ErrorKind::ConnectionAborted,
            tokio_socks::Error::ConnectionRefused,
        ));
        assert!(before_dispatch(&typed));
        // Identical error kind or display text is insufficient.
        let generic = InvocationError::Io(Error::new(ErrorKind::ConnectionAborted, "Connection refused"));
        assert!(!before_dispatch(&generic));
        assert!(!before_dispatch(&InvocationError::Io(Error::from(
            ErrorKind::ConnectionReset
        ))));
        assert!(!before_dispatch(&InvocationError::Io(Error::from(ErrorKind::TimedOut))));
        assert!(!before_dispatch(&InvocationError::Dropped("response dropped")));
    }

    #[test]
    fn proxy_route_is_strict_and_has_no_direct_fallback() {
        for raw in [
            "socks5://127.0.0.1:2080",
            "socks5://[::1]:2080",
            "socks5://user:pass@example.test:1080",
        ] {
            assert!(ProxyRoute::parse(raw).is_ok());
        }
        for raw in [
            "",
            "direct",
            "http://localhost:80",
            "socks5://",
            "socks5://localhost",
            "socks5://localhost:0",
            "socks5://localhost:65536",
            "socks5://localhost:80/path",
            "socks5://localhost:80?x=1",
            "socks5://localhost:80#x",
            "socks5://localhost:80\nsocks5://localhost:81",
            "socks5://:pass@localhost:80",
        ] {
            assert!(ProxyRoute::parse(raw).is_err());
        }
    }

    #[test]
    fn already_open_proxy_directory_must_remain_private() {
        let root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.path().join("proxy");
        std::fs::write(&path, "socks5://127.0.0.1:2080").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let control = ProxyFile::open(&path).unwrap();
        assert!(control.read().is_ok());
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(control.read().is_err());
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(control.read().is_ok());
    }

    #[test]
    fn private_file_observes_atomic_replacement_and_rejects_unsafe_inputs() {
        let root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.path().join("proxy");
        let next = root.path().join("next");
        let put = |path: &Path, contents: &str| {
            std::fs::write(path, contents).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        };
        put(&path, "socks5://127.0.0.1:2080\n");
        let control = ProxyFile::open(&path).unwrap();
        let first = control.read().unwrap();
        put(&next, "socks5://127.0.0.1:2081");
        std::fs::rename(&next, &path).unwrap();
        assert!(control.read().unwrap() != first);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(control.read().is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(control.read().is_err());
        put(&next, "socks5://127.0.0.1:2081");
        symlink(&next, &path).unwrap();
        assert!(control.read().is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&next, &path).unwrap();
        assert!(control.read().is_err());
        std::fs::remove_file(&path).unwrap();
        put(&path, &"a".repeat(2051));
        assert!(control.read().is_err());
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ProxyFile::open(&path).is_err());
    }
}

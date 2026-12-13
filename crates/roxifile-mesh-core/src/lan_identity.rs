//! TLS 1.3 mutual authentication with RFC 7250 Ed25519 raw public keys.
//! The control plane pins public keys; possession of a transfer ticket alone
//! cannot authenticate an endpoint. No CA, hostname override or TLS fallback.
use crate::{MeshError, MeshResult, confined_fs::hex_lower};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig, SignatureScheme,
    client::{
        AlwaysResolvesClientRawPublicKeys, Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer, UnixTime},
    server::{
        AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
    sign::CertifiedKey,
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::net::TcpStream;

const ALPN: &[u8] = b"roxifile/lan-auth/2";
const ED25519_SPKI_PREFIX: &[u8] = &[0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];

fn invalid() -> MeshError {
    MeshError::UnauthorizedTicket
}
fn tls_error(err: impl std::fmt::Display) -> MeshError {
    MeshError::Protocol(format!("LAN TLS: {err}"))
}

pub fn valid_public_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn public_key(cert: &CertificateDer<'_>) -> Result<String, Error> {
    let raw = cert
        .as_ref()
        .strip_prefix(ED25519_SPKI_PREFIX)
        .filter(|v| v.len() == 32)
        .ok_or(Error::InvalidCertificate(CertificateError::BadEncoding))?;
    Ok(hex_lower(raw))
}

#[derive(Clone)]
pub struct LanIdentity {
    certified: Arc<CertifiedKey>,
    public: String,
}

impl LanIdentity {
    fn from_pkcs8(bytes: &[u8]) -> MeshResult<Self> {
        let pair = Ed25519KeyPair::from_pkcs8(bytes).map_err(tls_error)?;
        let provider = rustls::crypto::ring::default_provider();
        let signing = provider
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(bytes.to_vec())))
            .map_err(tls_error)?;
        let spki = signing.public_key().ok_or_else(invalid)?;
        let cert = CertificateDer::from(spki.as_ref().to_vec());
        let public = public_key(&cert).map_err(tls_error)?;
        if public != hex_lower(pair.public_key().as_ref()) {
            return Err(invalid());
        }
        Ok(Self {
            certified: Arc::new(CertifiedKey::new(vec![cert], signing)),
            public,
        })
    }

    pub fn public_key(&self) -> &str {
        &self.public
    }

    pub fn enrollment_proof(&self, device_id: &str) -> MeshResult<String> {
        let signer = self
            .certified
            .key
            .choose_scheme(&[SignatureScheme::ED25519])
            .ok_or_else(invalid)?;
        let message = format!("roxifile/lan-identity/2:{device_id}:{}", self.public);
        Ok(hex_lower(&signer.sign(message.as_bytes()).map_err(tls_error)?))
    }

    pub fn control_session_proof(&self, device_id: &str, session_hash: &str, timestamp: i64) -> MeshResult<String> {
        if !valid_public_key(session_hash) {
            return Err(invalid());
        }
        let signer = self
            .certified
            .key
            .choose_scheme(&[SignatureScheme::ED25519])
            .ok_or_else(invalid)?;
        let message = format!("roxifile/control-session/1:{device_id}:{session_hash}:{timestamp}");
        Ok(hex_lower(&signer.sign(message.as_bytes()).map_err(tls_error)?))
    }

    pub fn identity_path(config: &Path, server: &str, device_id: &str) -> MeshResult<PathBuf> {
        let mut hash = Sha256::new();
        hash.update(server.trim_end_matches('/').as_bytes());
        hash.update([0]);
        hash.update(device_id.as_bytes());
        let mut name = config.file_name().ok_or_else(invalid)?.to_os_string();
        name.push(format!(".lan-{}.key", &hex_lower(&hash.finalize())[..24]));
        Ok(config.with_file_name(name))
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub fn load_or_create(path: &Path) -> MeshResult<Self> {
        use rustix::fs::{Mode, OFlags};
        use std::{
            io::{Read, Write},
            os::unix::fs::{MetadataExt, OpenOptionsExt},
        };
        match rustix::fs::open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        ) {
            Ok(fd) => {
                let mut file = std::fs::File::from(fd);
                let meta = file.metadata()?;
                if !meta.is_file()
                    || meta.uid() != rustix::process::geteuid().as_raw()
                    || meta.mode() & 0o077 != 0
                    || meta.nlink() != 1
                    || meta.len() > 256
                    || meta.len() == 0
                {
                    return Err(tls_error("invalid private key file"));
                }
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)?;
                Self::from_pkcs8(&bytes)
            }
            Err(rustix::io::Errno::NOENT) => {
                let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(tls_error)?;
                let identity = Self::from_pkcs8(key.as_ref())?;
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(path)?;
                file.write_all(key.as_ref())?;
                file.sync_all()?;
                let parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                std::fs::File::open(parent)?.sync_all()?;
                Ok(identity)
            }
            Err(err) => Err(tls_error(err)),
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn generate() -> Self {
        Self::from_pkcs8(Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap().as_ref()).unwrap()
    }

    pub async fn connect(
        &self,
        stream: TcpStream,
        expected: &str,
    ) -> MeshResult<tokio_rustls::client::TlsStream<TcpStream>> {
        if !valid_public_key(expected) || expected == self.public {
            return Err(invalid());
        }
        let mut config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(tls_error)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedKeys(vec![expected.to_owned()])))
            .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(self.certified.clone())));
        config.alpn_protocols = vec![ALPN.to_vec()];
        config.resumption = Resumption::disabled();
        config.enable_early_data = false;
        let name = ServerName::try_from("roxifile-lan.invalid").map_err(tls_error)?;
        let tls = tokio::time::timeout(
            Duration::from_secs(8),
            tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, stream),
        )
        .await
        .map_err(|_| MeshError::PeerNotReady)?
        .map_err(tls_error)?;
        if tls.get_ref().1.alpn_protocol() != Some(ALPN) {
            return Err(invalid());
        }
        Ok(tls)
    }

    pub async fn accept(
        &self,
        stream: TcpStream,
        allowed: Vec<String>,
    ) -> MeshResult<(tokio_rustls::server::TlsStream<TcpStream>, String)> {
        let allowed: Vec<_> = allowed
            .into_iter()
            .filter(|k| valid_public_key(k) && k != &self.public)
            .collect();
        if allowed.is_empty() {
            return Err(invalid());
        }
        let mut config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(tls_error)?
            .with_client_cert_verifier(Arc::new(PinnedKeys(allowed)))
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(self.certified.clone())));
        config.alpn_protocols = vec![ALPN.to_vec()];
        config.session_storage = Arc::new(NoServerSessionStorage {});
        config.send_tls13_tickets = 0;
        config.max_early_data_size = 0;
        let tls = tokio::time::timeout(
            Duration::from_secs(8),
            tokio_rustls::TlsAcceptor::from(Arc::new(config)).accept(stream),
        )
        .await
        .map_err(|_| MeshError::PeerNotReady)?
        .map_err(tls_error)?;
        let conn = tls.get_ref().1;
        if conn.alpn_protocol() != Some(ALPN) {
            return Err(invalid());
        }
        let cert = conn.peer_certificates().and_then(|v| v.first()).ok_or_else(invalid)?;
        let peer = public_key(cert).map_err(tls_error)?;
        Ok((tls, peer))
    }
}

#[derive(Debug)]
struct PinnedKeys(Vec<String>);
impl PinnedKeys {
    fn check(&self, cert: &CertificateDer<'_>, chain: &[CertificateDer<'_>]) -> Result<(), Error> {
        if !chain.is_empty() || !self.0.contains(&public_key(cert)?) {
            return Err(Error::InvalidCertificate(CertificateError::UnknownIssuer));
        }
        Ok(())
    }
    fn signature(
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        if sig.scheme != SignatureScheme::ED25519 {
            return Err(Error::General("LAN Ed25519 signature required".into()));
        }
        rustls::crypto::verify_tls13_signature_with_raw_key(
            msg,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            sig,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
}
impl ServerCertVerifier for PinnedKeys {
    fn requires_raw_public_keys(&self) -> bool {
        true
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(cert, chain)?;
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 required".into()))
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Self::signature(msg, cert, sig)
    }
}
impl ClientCertVerifier for PinnedKeys {
    fn requires_raw_public_keys(&self) -> bool {
        true
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
    fn verify_client_cert(
        &self,
        cert: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(cert, chain)?;
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 required".into()))
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Self::signature(msg, cert, sig)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn identity_persists_and_fails_closed_for_unsafe_key_files() {
        let root = tempfile::tempdir().unwrap();
        let path =
            LanIdentity::identity_path(&root.path().join("agent.json"), "https://fixture.invalid", "123").unwrap();
        let first = LanIdentity::load_or_create(&path).unwrap();
        let second = LanIdentity::load_or_create(&path).unwrap();
        assert_eq!(first.public_key(), second.public_key());
        assert_eq!(
            first.enrollment_proof("123").unwrap(),
            second.enrollment_proof("123").unwrap()
        );
        assert_ne!(
            first.enrollment_proof("123").unwrap(),
            second.enrollment_proof("124").unwrap()
        );
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let link = root.path().join("link.key");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(LanIdentity::load_or_create(&link).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(LanIdentity::load_or_create(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::write(&path, b"invalid key").unwrap();
        assert!(LanIdentity::load_or_create(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"invalid key");
    }
}

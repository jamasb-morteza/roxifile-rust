pub mod android_ffi;
pub mod client;
pub mod confined_fs;
pub mod lan_discovery;
pub mod lan_identity;
pub mod pairing;
pub mod power;
pub mod protocol;
pub mod qos;
pub mod remote_fs;
#[cfg(target_os = "linux")]
pub mod storage_lifecycle;
#[cfg(target_os = "linux")]
pub mod telegram_files;
mod transfer_recovery;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum MeshError {
    #[error("path confinement violation: {0}")]
    PathViolation(String),
    #[error("root {0} is not registered or unavailable")]
    RootUnavailable(i64),
    #[error("direct Mesh peer is not ready")]
    PeerNotReady,
    #[error("destination has insufficient free space for the transfer and reserved capacity")]
    InsufficientCapacity,
    #[error("unauthorized or invalid transfer ticket")]
    UnauthorizedTicket,
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("integrity mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("transfer blocked by power policy: {0}")]
    PowerPolicyBlocked(String),
    #[error("control plane error ({status}): {message}")]
    ControlPlane { status: u16, message: String },
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("http error: {0}")]
    Http(String),
}

impl From<reqwest::Error> for MeshError {
    fn from(err: reqwest::Error) -> Self {
        use std::error::Error;
        let mut msg = err.to_string();
        let mut cur = err.source();
        while let Some(cause) = cur {
            msg.push_str(" -> ");
            msg.push_str(&cause.to_string());
            cur = cause.source();
        }
        Self::Http(msg)
    }
}

pub type MeshResult<T> = Result<T, MeshError>;

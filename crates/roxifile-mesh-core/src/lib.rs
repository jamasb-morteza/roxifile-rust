pub mod android_ffi;
pub mod client;
pub mod confined_fs;
pub mod lan_discovery;
pub mod power;
pub mod protocol;
pub mod remote_fs;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum MeshError {
    #[error("path confinement violation: {0}")]
    PathViolation(String),
    #[error("root {0} is not registered or unavailable")]
    RootUnavailable(i64),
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
    Http(#[from] reqwest::Error),
}

pub type MeshResult<T> = Result<T, MeshError>;

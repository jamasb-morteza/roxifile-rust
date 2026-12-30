use thiserror::Error;

#[derive(Debug, Error)]
pub enum MobileCoreError {
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("cache budget exceeded: need {required_bytes} bytes, available {available_bytes} bytes")]
    BudgetExceeded { required_bytes: u64, available_bytes: u64 },
    #[error("power policy blocked workload: {0}")]
    PowerPolicyBlocked(String),
    #[error("integrity mismatch: expected {expected}, got {actual}")]
    IntegrityMismatch { expected: String, actual: String },
    #[error("not found: {0}")]
    NotFound(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("mesh error: {0}")]
    Mesh(#[from] roxifile_mesh_core::MeshError),
}

pub type MobileResult<T> = Result<T, MobileCoreError>;

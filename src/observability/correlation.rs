//! Low-cardinality error classification, correlation context, and structured spans (`ROXI-19B.03–.06`).
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    Auth,
    Validation,
    NotFound,
    Conflict,
    RateLimit,
    Quota,
    Database,
    Network,
    Provider,
    Internal,
}

impl ErrorClass {
    pub const ALL: [Self; 10] = [
        Self::Auth,
        Self::Validation,
        Self::NotFound,
        Self::Conflict,
        Self::RateLimit,
        Self::Quota,
        Self::Database,
        Self::Network,
        Self::Provider,
        Self::Internal,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Validation => "validation",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::RateLimit => "rate_limit",
            Self::Quota => "quota",
            Self::Database => "database",
            Self::Network => "network",
            Self::Provider => "provider",
            Self::Internal => "internal",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ErrorClassSnapshot {
    pub auth: u64,
    pub validation: u64,
    pub not_found: u64,
    pub conflict: u64,
    pub rate_limit: u64,
    pub quota: u64,
    pub database: u64,
    pub network: u64,
    pub provider: u64,
    pub internal: u64,
}

impl ErrorClassSnapshot {
    pub fn count(self, class: ErrorClass) -> u64 {
        match class {
            ErrorClass::Auth => self.auth,
            ErrorClass::Validation => self.validation,
            ErrorClass::NotFound => self.not_found,
            ErrorClass::Conflict => self.conflict,
            ErrorClass::RateLimit => self.rate_limit,
            ErrorClass::Quota => self.quota,
            ErrorClass::Database => self.database,
            ErrorClass::Network => self.network,
            ErrorClass::Provider => self.provider,
            ErrorClass::Internal => self.internal,
        }
    }
}

static ERR_AUTH: AtomicU64 = AtomicU64::new(0);
static ERR_VALIDATION: AtomicU64 = AtomicU64::new(0);
static ERR_NOT_FOUND: AtomicU64 = AtomicU64::new(0);
static ERR_CONFLICT: AtomicU64 = AtomicU64::new(0);
static ERR_RATE_LIMIT: AtomicU64 = AtomicU64::new(0);
static ERR_QUOTA: AtomicU64 = AtomicU64::new(0);
static ERR_DATABASE: AtomicU64 = AtomicU64::new(0);
static ERR_NETWORK: AtomicU64 = AtomicU64::new(0);
static ERR_PROVIDER: AtomicU64 = AtomicU64::new(0);
static ERR_INTERNAL: AtomicU64 = AtomicU64::new(0);

fn counter(class: ErrorClass) -> &'static AtomicU64 {
    match class {
        ErrorClass::Auth => &ERR_AUTH,
        ErrorClass::Validation => &ERR_VALIDATION,
        ErrorClass::NotFound => &ERR_NOT_FOUND,
        ErrorClass::Conflict => &ERR_CONFLICT,
        ErrorClass::RateLimit => &ERR_RATE_LIMIT,
        ErrorClass::Quota => &ERR_QUOTA,
        ErrorClass::Database => &ERR_DATABASE,
        ErrorClass::Network => &ERR_NETWORK,
        ErrorClass::Provider => &ERR_PROVIDER,
        ErrorClass::Internal => &ERR_INTERNAL,
    }
}

pub fn classify_http_status(status: u16) -> Option<ErrorClass> {
    if status < 400 {
        return None;
    }
    Some(match status {
        401 | 403 | 419 => ErrorClass::Auth,
        400 | 422 => ErrorClass::Validation,
        404 | 405 => ErrorClass::NotFound,
        409 => ErrorClass::Conflict,
        413 | 507 => ErrorClass::Quota,
        429 => ErrorClass::RateLimit,
        502..=504 => ErrorClass::Provider,
        _ => ErrorClass::Internal,
    })
}

pub fn classify_error(err: &laravel::Error) -> ErrorClass {
    let text = format!("{err:#}").to_ascii_lowercase();
    if text.contains("40p01")
        || text.contains("40001")
        || text.contains("deadlock")
        || text.contains("sqlx")
        || text.contains("databaseerror")
        || text.contains("postgres")
    {
        return ErrorClass::Database;
    }
    if text.contains("flood_wait") || text.contains("rate limit") || text.contains("too many") {
        return ErrorClass::RateLimit;
    }
    if text.contains("quota") || text.contains("insufficient storage") {
        return ErrorClass::Quota;
    }
    if text.contains("timed out")
        || text.contains("timeout")
        || text.contains("connection refused")
        || text.contains("socks")
        || text.contains("proxy")
        || text.contains("broken pipe")
        || text.contains("dns")
    {
        return ErrorClass::Network;
    }
    if text.contains("telegram") || text.contains("mtproto") || text.contains("s3") || text.contains("provider") {
        return ErrorClass::Provider;
    }
    classify_http_status(err.status().as_u16()).unwrap_or(ErrorClass::Internal)
}

pub fn record_error_class(class: ErrorClass) {
    counter(class).fetch_add(1, Ordering::Relaxed);
}

pub fn record_error(err: &laravel::Error) -> ErrorClass {
    let class = classify_error(err);
    record_error_class(class);
    class
}

pub fn record_http_status(status: u16) -> Option<ErrorClass> {
    let class = classify_http_status(status)?;
    record_error_class(class);
    Some(class)
}

pub fn error_class_snapshot() -> ErrorClassSnapshot {
    ErrorClassSnapshot {
        auth: ERR_AUTH.load(Ordering::Relaxed),
        validation: ERR_VALIDATION.load(Ordering::Relaxed),
        not_found: ERR_NOT_FOUND.load(Ordering::Relaxed),
        conflict: ERR_CONFLICT.load(Ordering::Relaxed),
        rate_limit: ERR_RATE_LIMIT.load(Ordering::Relaxed),
        quota: ERR_QUOTA.load(Ordering::Relaxed),
        database: ERR_DATABASE.load(Ordering::Relaxed),
        network: ERR_NETWORK.load(Ordering::Relaxed),
        provider: ERR_PROVIDER.load(Ordering::Relaxed),
        internal: ERR_INTERNAL.load(Ordering::Relaxed),
    }
}

pub fn reset_metrics() {
    for class in ErrorClass::ALL {
        counter(class).store(0, Ordering::Relaxed);
    }
}

pub fn worker_identifier(role: &str, slot: Option<i64>) -> String {
    let clean: String = role
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    let label = if clean.is_empty() { "worker" } else { clean.as_str() };
    let pid = std::process::id();
    match slot {
        Some(s) => format!("{label}:pid{pid}:slot{s}"),
        None => format!("{label}:pid{pid}"),
    }
}

fn add_context(key: &'static str, value: String) {
    if laravel::context::Context::current().is_some() {
        laravel::context::add(key, value);
    }
}

pub fn bind_transfer_context(transfer_id: i64, worker_id: &str) {
    add_context("transfer_id", transfer_id.to_string());
    add_context("worker_id", worker_id.to_owned());
}

pub fn bind_workflow_context(workflow_name: &str, workflow_id: &str, request_id: &str) {
    add_context("workflow_name", workflow_name.to_owned());
    add_context("workflow_id", workflow_id.to_owned());
    add_context("request_id", request_id.to_owned());
}

pub fn transfer_span(transfer_id: i64, owner_id: i64, worker_id: &str) -> tracing::Span {
    tracing::info_span!("transfer.tick", transfer_id, owner_id, worker_id)
}

pub fn workflow_span(workflow_name: &'static str, workflow_id: &str, request_id: &str) -> tracing::Span {
    tracing::info_span!("workflow.run", workflow_name, workflow_id, request_id)
}

pub fn worker_span(worker_id: &str, session_id: Option<i64>) -> tracing::Span {
    tracing::info_span!("worker.supervise", worker_id, session_id)
}

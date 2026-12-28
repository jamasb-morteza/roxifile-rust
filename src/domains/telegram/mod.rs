//! Internal owner-scoped Telegram session registry.
pub mod actions;
pub mod dto;
pub mod http;
pub mod models;
pub mod services;
pub use actions::{connections, deletion, discovery, orchestration, provider, publication, registry, remote_audit};
pub use services::{
    browser_auth, circuit, discovery as discovery_service, flood,
    privacy::{self, TELEGRAM_CLIENT_DEVICE_MODEL},
    rpc,
};
pub(crate) mod jobs;
#[cfg(feature = "grammers-client")]
pub use services::{runtime, session};

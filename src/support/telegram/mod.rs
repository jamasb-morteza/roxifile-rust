//! Internal owner-scoped Telegram session registry.
pub mod deletion;
pub mod provider;
pub mod proxy;
pub mod proxy_probe;
pub mod proxy_registry;
pub mod publication;
pub mod registry;
pub mod remote_audit;
#[cfg(feature = "grammers-client")]
pub mod runtime;
#[cfg(feature = "grammers-client")]
pub mod session;

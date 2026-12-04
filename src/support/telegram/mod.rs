//! Internal owner-scoped Telegram session registry.
pub mod provider;
pub mod publication;
pub mod registry;
#[cfg(feature = "grammers-client")]
pub mod runtime;
#[cfg(feature = "grammers-client")]
pub mod session;

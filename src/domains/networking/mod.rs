//! Owner-scoped proxy configuration and diagnostics.
pub mod actions;
pub mod services;
pub use actions::{proxy_probe, proxy_registry};
pub use services::proxy;

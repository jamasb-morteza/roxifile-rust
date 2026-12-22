//! Owner-scoped proxy configuration and diagnostics.
pub mod actions;
pub mod dto;
pub mod http;
pub mod models;
pub mod services;
pub use actions::{proxy_probe, proxy_registry, web_proxies};
pub use services::proxy;

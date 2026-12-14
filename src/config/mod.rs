mod budgets;
mod cors;
mod database;
pub mod services;
mod spool;
mod tus;
pub use budgets::ResourceBudgets;
pub use services::GoogleOneTapConfig;
pub use spool::SpoolStorage;
pub use tus::TusProtocol;
mod telegram;
pub use telegram::{TelegramAuth, TelegramLogin, TelegramSystemMessaging};

#[derive(Clone, laravel::config::Section)]
pub struct MaintenanceQueue {
    #[env("ROXIFILE_MAINTENANCE_QUEUE", default = false)]
    pub enabled: bool,
}

#[derive(Clone, laravel::config::Section)]
pub struct StorageQuota {
    /// Initial per-owner Telegram storage quota; persisted on first binding.
    #[env("ROXIFILE_STORAGE_DEFAULT_USER_LIMIT_BYTES", default = 10737418240)]
    pub default_user_limit_bytes: u64,
}

#[derive(Clone, laravel::config::Section)]
pub struct MeshSecurity {
    #[env("ROXIFILE_TRUSTED_PROXY_IPS", default = "")]
    pub trusted_proxy_ips: String,
}

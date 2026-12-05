mod cors;
mod database;
pub mod services;
mod spool;
mod tus;
pub use spool::SpoolStorage;
pub use tus::TusProtocol;
mod telegram;
pub use telegram::TelegramLogin;

#[derive(Clone, laravel::config::Section)]
pub struct MaintenanceQueue {
    #[env("ROXIFILE_MAINTENANCE_QUEUE", default = false)]
    pub enabled: bool,
}

use laravel::config::Section;

/// Configurable runtime resource budgets across transfers, database pools,
/// OS handles, background queues, spool disk, and metadata caches (`ROXI-18D`).
#[derive(Clone, Debug, Section)]
pub struct ResourceBudgets {
    #[env("ROXIFILE_BUDGET_MAX_ACTIVE_TRANSFERS", default = 64)]
    pub max_active_transfers: u64,

    #[env("ROXIFILE_BUDGET_MAX_TELEGRAM_SESSIONS", default = 32)]
    pub max_active_telegram_sessions: u64,

    #[env("ROXIFILE_BUDGET_MAX_IN_FLIGHT_PARTS", default = 128)]
    pub max_in_flight_parts: u64,

    #[env("ROXIFILE_BUDGET_MAX_OPEN_FDS", default = 4096)]
    pub max_open_fds: u64,

    #[env("DB_MAX_CONNECTIONS", default = 10)]
    pub max_db_connections: u32,

    #[env("ROXIFILE_BUDGET_MAX_PENDING_JOBS", default = 5000)]
    pub max_pending_jobs: u64,

    #[env("ROXIFILE_BUDGET_MAX_PROCESS_MEMORY_BYTES", default = 1073741824)]
    pub max_process_memory_bytes: u64,

    #[env("ROXIFILE_BUDGET_MAX_CACHE_ENTRIES", default = 10000)]
    pub max_cache_entries: u64,

    #[env("ROXIFILE_BUDGET_MAX_CACHE_VALUE_BYTES", default = 262144)]
    pub max_cache_value_bytes: u64,
}

impl ResourceBudgets {
    pub fn normalized(&self) -> Self {
        Self {
            max_active_transfers: self.max_active_transfers.max(1),
            max_active_telegram_sessions: self.max_active_telegram_sessions.max(1),
            max_in_flight_parts: self.max_in_flight_parts.max(1),
            max_open_fds: self.max_open_fds.max(1),
            max_db_connections: self.max_db_connections.max(1),
            max_pending_jobs: self.max_pending_jobs.max(1),
            max_process_memory_bytes: self.max_process_memory_bytes.max(1),
            max_cache_entries: self.max_cache_entries.max(1),
            max_cache_value_bytes: self.max_cache_value_bytes.max(1024),
        }
    }
}

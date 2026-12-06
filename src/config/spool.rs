use crate::domains::transfers::{ByteCount, durable::spool::Spool};
use laravel::config::Section;
use std::path::Path;

#[derive(Clone, Section)]
pub struct SpoolStorage {
    /// Must be a dedicated private directory on persistent local storage.
    #[env("ROXIFILE_SPOOL_PATH", default = "storage/app/private/spool")]
    pub path: String,

    /// Maximum reserved spool bytes across all users.
    #[env("ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES", default = 107374182400)]
    pub global_limit_bytes: u64,

    /// Maximum reserved spool bytes for one user.
    #[env("ROXIFILE_SPOOL_USER_LIMIT_BYTES", default = 10737418240)]
    pub user_limit_bytes: u64,

    /// Keep this much free space available on the spool filesystem.
    #[env("ROXIFILE_SPOOL_MIN_FREE_BYTES", default = 1073741824)]
    pub min_free_bytes: u64,
}

impl SpoolStorage {
    pub fn open(&self) -> laravel::Result<Spool> {
        Spool::open(
            Path::new(&self.path),
            ByteCount::new(self.global_limit_bytes)?,
            ByteCount::new(self.user_limit_bytes)?,
            ByteCount::new(self.min_free_bytes)?,
        )
    }
}

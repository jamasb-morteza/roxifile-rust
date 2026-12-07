use laravel::config::Section;

#[derive(Clone, Section)]
pub struct TusProtocol {
    /// Experimental protected registration.
    #[env("ROXIFILE_TUS_PROTECTED_REGISTRATION", default = false)]
    pub protected_registration: bool,
    /// Experimental local size-checked ingress only; never provider dispatch.
    #[env("ROXIFILE_TUS_PROTECTED_HEADER_INGRESS", default = false)]
    pub protected_header_ingress: bool,
    /// Conservative single-file limit for the initial MTProto upload profile.
    #[env("ROXIFILE_TUS_MAX_FILE_BYTES", default = 2097152000)]
    pub max_file_bytes: u64,

    /// Telegram-compatible source part size; PATCH requests may contain multiple parts.
    #[env("ROXIFILE_TUS_PART_SIZE_BYTES", default = 524288)]
    pub part_size_bytes: u32,

    #[env("ROXIFILE_TUS_PROVIDER_PART_LIMIT", default = 4000)]
    pub provider_part_limit: u32,

    #[env("ROXIFILE_TUS_PARALLEL_PARTS", default = 4)]
    pub parallel_parts: u32,

    /// Global in-flight multipart buffers across processes on the private spool.
    #[env("ROXIFILE_UPLOAD_GLOBAL_PARALLEL_PARTS", default = 16)]
    pub global_parallel_parts: u32,

    /// Shared multipart limit for one verified Telegram account.
    #[env("ROXIFILE_UPLOAD_ACCOUNT_PARALLEL_PARTS", default = 8)]
    pub account_parallel_parts: u32,

    /// Shared multipart limit for one persisted storage connection.
    #[env("ROXIFILE_UPLOAD_CONNECTION_PARALLEL_PARTS", default = 8)]
    pub connection_parallel_parts: u32,

    /// Shared multipart limit for one verified Telegram data center.
    #[env("ROXIFILE_UPLOAD_DC_PARALLEL_PARTS", default = 8)]
    pub dc_parallel_parts: u32,

    /// Advisory host memory headroom for opt-in adaptive upload width.
    #[env("ROXIFILE_ADAPTIVE_MEMORY_FLOOR_MIB", default = 256)]
    pub adaptive_memory_floor_mib: u32,

    /// Observational telemetry only; never alters transfer admission.
    #[env("ROXIFILE_TRANSFER_CONCURRENCY_MONITORING", default = true)]
    pub concurrency_monitoring: bool,

    /// Experimental, owner-scoped audio playback feedback (opt-in).
    #[env("ROXIFILE_MUSIC_AWARE_ADAPTIVE", default = false)]
    pub music_aware_adaptive: bool,

    #[env("ROXIFILE_TUS_UPLOAD_TTL_SECONDS", default = 86400)]
    pub upload_ttl_seconds: u32,

    #[env("ROXIFILE_TUS_MAX_METADATA_BYTES", default = 8192)]
    pub max_metadata_bytes: u32,
}

impl TusProtocol {
    pub fn validate(&self) -> laravel::Result<()> {
        use crate::domains::transfers::durable::spool::MAX_CHUNK;
        use std::num::NonZeroU32;

        if self.max_file_bytes > i64::MAX as u64
            || NonZeroU32::new(self.part_size_bytes).is_none()
            || self.part_size_bytes as usize > MAX_CHUNK
            || NonZeroU32::new(self.provider_part_limit).is_none()
            || self.max_file_bytes > u64::from(self.part_size_bytes) * u64::from(self.provider_part_limit)
            || self.parallel_parts == 0
            || self.parallel_parts > 1024
            || !(1..=128).contains(&self.global_parallel_parts)
            || !(1..=128).contains(&self.account_parallel_parts)
            || !(1..=128).contains(&self.connection_parallel_parts)
            || !(1..=128).contains(&self.dc_parallel_parts)
            || !(16..=1048576).contains(&self.adaptive_memory_floor_mib)
            || !(60..=604800).contains(&self.upload_ttl_seconds)
            || self.max_metadata_bytes == 0
            || self.max_metadata_bytes > 65536
        {
            return Err(laravel::abort_with(500, "Invalid TUS configuration."));
        }

        Ok(())
    }
}

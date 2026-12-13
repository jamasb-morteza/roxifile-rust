use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MeshQosPolicy {
    pub revision: i64,
    pub global_limit: i64,
    pub account_limit: i64,
    pub direction_limit: i64,
    pub peer_limit: i64,
    pub free_reserve_mib: i64,
    pub upload_mib: i64,
    pub download_mib: i64,
    pub adaptive_enabled: bool,
    pub fleet_mib: i64,
}

impl MeshQosPolicy {
    pub fn validate(&self) -> laravel::Result<()> {
        if self.revision < 1
            || !(1..=256).contains(&self.global_limit)
            || !(1..=self.global_limit).contains(&self.account_limit)
            || !(1..=self.account_limit).contains(&self.direction_limit)
            || !(1..=self.account_limit).contains(&self.peer_limit)
            || !(64..=1048576).contains(&self.free_reserve_mib)
            || !(1..=1024).contains(&self.upload_mib)
            || !(1..=1024).contains(&self.download_mib)
            || (self.fleet_mib != 0 && !(32..=16384).contains(&self.fleet_mib))
        {
            return Err(laravel::abort_with(422, "Invalid Mesh QoS policy limits."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, laravel::validation::Validate)]
pub struct AgentLaneSample {
    pub bytes_per_second: u64,
    pub effective_bytes_per_second: u64,
    pub reason: String,
    pub paced: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, laravel::validation::Validate)]
pub struct AgentQosSample {
    pub revision: i64,
    pub window_ms: u64,
    pub upload: AgentLaneSample,
    pub download: AgentLaneSample,
}

impl AgentQosSample {
    pub fn valid(&self) -> bool {
        self.revision > 0
            && (1000..=120000).contains(&self.window_ms)
            && [&self.upload, &self.download].iter().all(|lane| {
                lane.bytes_per_second <= 16 * 1024 * 1024 * 1024
                    && ((lane.effective_bytes_per_second == 0 && lane.reason == "lease_wait")
                        || ((1..=1024 * 1024 * 1024).contains(&lane.effective_bytes_per_second)
                            && lane.reason != "lease_wait"))
                    && matches!(
                        lane.reason.as_str(),
                        "local_limit"
                            | "central_limit"
                            | "io_backpressure"
                            | "interactive_read"
                            | "fleet_share"
                            | "music_playback"
                            | "music_buffer_risk"
                            | "lease_wait"
                    )
            })
    }
}

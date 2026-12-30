use roxifile_mesh_core::power::{DevicePowerState, PowerPolicy, PowerProfile};
use serde::{Deserialize, Serialize};

use crate::error::{MobileCoreError, MobileResult};

pub const MIN_STREAM_BUFFER_BYTES: usize = 16 * 1024;
pub const DEFAULT_STREAM_BUFFER_BYTES: usize = 64 * 1024;
pub const MAX_STREAM_BUFFER_BYTES: usize = 1024 * 1024;
pub const DEFAULT_MIN_BATTERY_PERCENT: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobilePlatform {
    Android,
    Ios,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileWorkload {
    InteractivePlayback,
    UserDownload,
    CameraBackup,
    OfflinePlaylistSync,
    MeshLanTransfer,
    MeshBackgroundHost,
}

#[derive(Clone, Copy, Debug)]
pub struct MobilePowerBudget {
    policy: PowerPolicy,
    stream_buffer_bytes: usize,
    max_concurrent_battery: usize,
    max_concurrent_charging_wifi: usize,
}

impl Default for MobilePowerBudget {
    fn default() -> Self {
        Self::new(DEFAULT_MIN_BATTERY_PERCENT, true, DEFAULT_STREAM_BUFFER_BYTES)
    }
}

impl MobilePowerBudget {
    pub fn new(min_battery_percent: u8, require_wifi_for_bulk: bool, stream_buffer_bytes: usize) -> Self {
        let mut policy = PowerPolicy::for_profile(PowerProfile::AndroidLowPower);
        policy.min_battery_percent = min_battery_percent.min(100);
        policy.require_wifi_for_bulk = require_wifi_for_bulk;
        let clamped_buffer = stream_buffer_bytes.clamp(MIN_STREAM_BUFFER_BYTES, MAX_STREAM_BUFFER_BYTES);
        Self {
            policy,
            stream_buffer_bytes: clamped_buffer,
            max_concurrent_battery: 1,
            max_concurrent_charging_wifi: 2,
        }
    }

    pub fn stream_buffer_bytes(&self) -> usize {
        self.stream_buffer_bytes
    }

    pub fn max_concurrent_for(&self, state: DevicePowerState) -> usize {
        if state.charging && state.on_wifi {
            self.max_concurrent_charging_wifi
        } else {
            self.max_concurrent_battery
        }
    }

    pub fn check_workload(
        &self,
        platform: MobilePlatform,
        workload: MobileWorkload,
        state: DevicePowerState,
    ) -> MobileResult<()> {
        match workload {
            MobileWorkload::InteractivePlayback => Ok(()),
            MobileWorkload::UserDownload => {
                let limit = self.max_concurrent_for(state);
                if state.active_transfers >= limit {
                    Err(MobileCoreError::PowerPolicyBlocked(format!(
                        "active transfers {} reached mobile concurrency limit {limit}",
                        state.active_transfers
                    )))
                } else {
                    Ok(())
                }
            }
            MobileWorkload::MeshBackgroundHost if platform == MobilePlatform::Ios => {
                Err(MobileCoreError::PowerPolicyBlocked(
                    "iOS does not permit always-on arbitrary background Mesh hosting".to_owned(),
                ))
            }
            MobileWorkload::CameraBackup
            | MobileWorkload::OfflinePlaylistSync
            | MobileWorkload::MeshLanTransfer
            | MobileWorkload::MeshBackgroundHost => {
                let mut scoped = self.policy;
                scoped.max_concurrent_transfers = self.max_concurrent_for(state);
                scoped
                    .check_transfer_allowed(state)
                    .map_err(|err| MobileCoreError::PowerPolicyBlocked(err.to_string()))
            }
        }
    }

    pub fn recommended_wake_interval_secs(&self, state: DevicePowerState) -> u64 {
        self.policy.next_poll_interval(state).as_secs()
    }

    pub fn should_hold_foreground_service(&self, state: DevicePowerState) -> bool {
        state.active_transfers > 0
    }
}

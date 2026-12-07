use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{MeshError, MeshResult};

/// Controls battery, network, and wake behavior across desktop and mobile agents.
/// Designed explicitly so the P1 native Android Rust agent (UniFFI/JNI) performs
/// zero busy-polling and sleeps in Android Doze unless transfers are active.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerProfile {
    Desktop,
    AndroidLowPower,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct DevicePowerState {
    pub on_wifi: bool,
    pub battery_percent: u8,
    pub charging: bool,
    pub active_transfers: usize,
}

impl Default for DevicePowerState {
    fn default() -> Self {
        Self {
            on_wifi: true,
            battery_percent: 100,
            charging: true,
            active_transfers: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PowerPolicy {
    pub profile: PowerProfile,
    pub min_battery_percent: u8,
    pub require_wifi_for_bulk: bool,
    pub max_concurrent_transfers: usize,
    pub chunk_size_bytes: usize,
}

impl PowerPolicy {
    pub fn for_profile(profile: PowerProfile) -> Self {
        match profile {
            PowerProfile::Desktop => Self {
                profile,
                min_battery_percent: 0,
                require_wifi_for_bulk: false,
                max_concurrent_transfers: 4,
                chunk_size_bytes: 64 * 1024,
            },
            PowerProfile::AndroidLowPower => Self {
                profile,
                min_battery_percent: 20,
                require_wifi_for_bulk: true,
                max_concurrent_transfers: 1,
                chunk_size_bytes: 64 * 1024,
            },
        }
    }

    /// Computes adaptive control-plane wake interval without busy-polling.
    pub fn next_poll_interval(&self, state: DevicePowerState) -> Duration {
        match self.profile {
            PowerProfile::Desktop => {
                if state.active_transfers > 0 {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(30)
                }
            }
            PowerProfile::AndroidLowPower => {
                if state.active_transfers > 0 {
                    Duration::from_secs(3)
                } else if state.charging && state.on_wifi {
                    Duration::from_secs(60)
                } else {
                    // Long Doze-friendly sleep when phone is idle on battery.
                    Duration::from_secs(180)
                }
            }
        }
    }

    pub fn check_transfer_allowed(&self, state: DevicePowerState) -> MeshResult<()> {
        if self.require_wifi_for_bulk && !state.on_wifi {
            return Err(MeshError::PowerPolicyBlocked(
                "metered cellular network; waiting for Wi-Fi".to_owned(),
            ));
        }
        if !state.charging && state.battery_percent < self.min_battery_percent {
            return Err(MeshError::PowerPolicyBlocked(format!(
                "battery {}% is below low-power floor {}%",
                state.battery_percent, self.min_battery_percent
            )));
        }
        if state.active_transfers >= self.max_concurrent_transfers {
            return Err(MeshError::PowerPolicyBlocked(
                "concurrent transfer limit reached for current power profile".to_owned(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_low_power_enforces_battery_wifi_and_doze_sleep() {
        let policy = PowerPolicy::for_profile(PowerProfile::AndroidLowPower);

        let idle_battery = DevicePowerState {
            on_wifi: true,
            battery_percent: 65,
            charging: false,
            active_transfers: 0,
        };
        assert_eq!(policy.next_poll_interval(idle_battery), Duration::from_secs(180));
        assert!(policy.check_transfer_allowed(idle_battery).is_ok());

        let cellular = DevicePowerState {
            on_wifi: false,
            battery_percent: 90,
            charging: false,
            active_transfers: 0,
        };
        assert!(matches!(
            policy.check_transfer_allowed(cellular),
            Err(MeshError::PowerPolicyBlocked(_))
        ));

        let low_battery = DevicePowerState {
            on_wifi: true,
            battery_percent: 12,
            charging: false,
            active_transfers: 0,
        };
        assert!(matches!(
            policy.check_transfer_allowed(low_battery),
            Err(MeshError::PowerPolicyBlocked(_))
        ));
    }
}

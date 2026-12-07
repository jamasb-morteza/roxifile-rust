use std::sync::{Arc, RwLock};

use crate::MeshResult;
use crate::confined_fs::RootRegistry;
use crate::power::{DevicePowerState, PowerPolicy, PowerProfile};
use crate::protocol::ActiveTickets;

/// Battery-aware lifecycle controller exposed for Kotlin/Android UniFFI or JNI bindings.
/// Enforces Android Doze-friendly sleep intervals and strictly scopes Foreground Services
/// to periods with active transfers (`active_transfers > 0`).
#[derive(Clone)]
pub struct AndroidMeshAgentController {
    policy: PowerPolicy,
    state: Arc<RwLock<DevicePowerState>>,
    pub roots: RootRegistry,
    pub tickets: ActiveTickets,
}

impl AndroidMeshAgentController {
    pub fn new(min_battery_percent: u8, require_wifi_for_bulk: bool) -> Self {
        let mut policy = PowerPolicy::for_profile(PowerProfile::AndroidLowPower);
        policy.min_battery_percent = min_battery_percent;
        policy.require_wifi_for_bulk = require_wifi_for_bulk;
        Self {
            policy,
            state: Arc::new(RwLock::new(DevicePowerState::default())),
            roots: RootRegistry::new(),
            tickets: ActiveTickets::new(),
        }
    }

    pub fn update_power_state(&self, on_wifi: bool, battery_percent: u8, charging: bool, active_transfers: usize) {
        if let Ok(mut guard) = self.state.write() {
            *guard = DevicePowerState {
                on_wifi,
                battery_percent: battery_percent.min(100),
                charging,
                active_transfers,
            };
        }
    }

    pub fn current_state(&self) -> DevicePowerState {
        self.state.read().map(|g| *g).unwrap_or_default()
    }

    pub fn can_run_transfer(&self) -> MeshResult<()> {
        self.policy.check_transfer_allowed(self.current_state())
    }

    pub fn recommended_doze_sleep_secs(&self) -> u64 {
        self.policy.next_poll_interval(self.current_state()).as_secs()
    }

    /// Android Foreground Service must only run while active transfers are in flight.
    pub fn should_hold_foreground_service(&self) -> bool {
        self.current_state().active_transfers > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshError;

    #[test]
    fn android_controller_scopes_foreground_service_and_power_floors() {
        let ctrl = AndroidMeshAgentController::new(25, true);

        // Idle on Wi-Fi + battery -> no Foreground Service, long Doze sleep.
        ctrl.update_power_state(true, 80, false, 0);
        assert!(!ctrl.should_hold_foreground_service());
        assert_eq!(ctrl.recommended_doze_sleep_secs(), 180);
        assert!(ctrl.can_run_transfer().is_ok());

        // Active transfer -> Foreground Service enabled, faster poll interval.
        ctrl.update_power_state(true, 80, false, 1);
        assert!(ctrl.should_hold_foreground_service());
        assert_eq!(ctrl.recommended_doze_sleep_secs(), 3);

        // Low battery & not charging -> blocked cleanly.
        ctrl.update_power_state(true, 15, false, 0);
        assert!(matches!(ctrl.can_run_transfer(), Err(MeshError::PowerPolicyBlocked(_))));
    }
}

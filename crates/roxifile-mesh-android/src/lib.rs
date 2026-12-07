use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

use roxifile_mesh_core::android_ffi::AndroidMeshAgentController;
use roxifile_mesh_core::client::{HeartbeatRequest, MeshControlClient, PairRequest};
use serde::Serialize;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static CONTROLLER: OnceLock<AndroidMeshAgentController> = OnceLock::new();

fn runtime() -> Option<&'static tokio::runtime::Runtime> {
    if let Some(rt) = RUNTIME.get() {
        return Some(rt);
    }
    // Bounded 2-thread worker pool minimizes mobile CPU/RAM wake overhead.
    let built = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("roxifile-android")
        .enable_all()
        .build()
        .ok()?;
    Some(RUNTIME.get_or_init(|| built))
}

fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Caller must pass a valid NUL-terminated UTF-8 C string pointer.
    let raw = unsafe { CStr::from_ptr(ptr) }.to_str().ok()?.trim();
    if raw.is_empty() { None } else { Some(raw.to_owned()) }
}

fn json_to_cstr(value: impl Serialize) -> *mut c_char {
    let encoded = serde_json::to_string(&value).unwrap_or_else(|_| "{\"ok\":false}".to_owned());
    CString::new(encoded)
        .unwrap_or_else(|_| CString::new("{\"ok\":false}").expect("static fallback"))
        .into_raw()
}

/// Initializes the shared low-power Android storage controller. Safe to call multiple times.
#[unsafe(no_mangle)]
pub extern "C" fn roxifile_mesh_init(min_battery_percent: u8, require_wifi_for_bulk: bool) -> bool {
    let _ = CONTROLLER.get_or_init(|| AndroidMeshAgentController::new(min_battery_percent, require_wifi_for_bulk));
    runtime().is_some()
}

/// Evaluates whether direct transfers are permitted under the configured mobile battery/Wi-Fi policy.
#[unsafe(no_mangle)]
pub extern "C" fn roxifile_mesh_can_transfer(
    on_wifi: bool,
    battery_percent: u8,
    charging: bool,
    active_transfers: u32,
) -> bool {
    let ctrl = CONTROLLER.get_or_init(|| AndroidMeshAgentController::new(20, true));
    ctrl.update_power_state(on_wifi, battery_percent, charging, active_transfers as usize);
    ctrl.can_run_transfer().is_ok()
}

/// Returns the recommended Doze-safe sleep interval in seconds for WorkManager scheduling.
#[unsafe(no_mangle)]
pub extern "C" fn roxifile_mesh_doze_sleep_secs(
    on_wifi: bool,
    battery_percent: u8,
    charging: bool,
    active_transfers: u32,
) -> u64 {
    let ctrl = CONTROLLER.get_or_init(|| AndroidMeshAgentController::new(20, true));
    ctrl.update_power_state(on_wifi, battery_percent, charging, active_transfers as usize);
    ctrl.recommended_doze_sleep_secs()
}

/// Returns `true` ONLY while transfers are active so the Kotlin Foreground Service shuts down immediately when idle.
#[unsafe(no_mangle)]
pub extern "C" fn roxifile_mesh_should_hold_foreground(active_transfers: u32) -> bool {
    active_transfers > 0
}

/// Exchanges a one-time `rxp_...` pairing code with the Control Plane and returns JSON `{ ok, device_id, device_name, auth_token }` or `{ ok: false, error }`.
///
/// # Safety
/// Every non-null pointer argument must be a valid NUL-terminated UTF-8 string. Returned pointer must be freed via [`roxifile_mesh_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_pair(
    server_url: *const c_char,
    pairing_code: *const c_char,
    device_name: *const c_char,
) -> *mut c_char {
    #[derive(Serialize)]
    struct PairOut {
        ok: bool,
        device_id: Option<String>,
        device_name: Option<String>,
        auth_token: Option<String>,
        error: Option<String>,
    }

    let Some(server) = cstr_to_string(server_url) else {
        return json_to_cstr(PairOut {
            ok: false,
            device_id: None,
            device_name: None,
            auth_token: None,
            error: Some("Missing server URL.".to_owned()),
        });
    };
    let Some(code) = cstr_to_string(pairing_code) else {
        return json_to_cstr(PairOut {
            ok: false,
            device_id: None,
            device_name: None,
            auth_token: None,
            error: Some("Missing pairing code.".to_owned()),
        });
    };
    let name = cstr_to_string(device_name);
    let Some(rt) = runtime() else {
        return json_to_cstr(PairOut {
            ok: false,
            device_id: None,
            device_name: None,
            auth_token: None,
            error: Some("Tokio runtime unavailable.".to_owned()),
        });
    };

    let result = rt.block_on(async move {
        let client = MeshControlClient::new(&server)?;
        client
            .pair(&PairRequest {
                pairing_code: code,
                device_name: name,
                agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                iroh_node_id: None,
                public_key_spki: None,
            })
            .await
    });

    match result {
        Ok(paired) => json_to_cstr(PairOut {
            ok: true,
            device_id: Some(paired.device.id),
            device_name: Some(paired.device.name),
            auth_token: Some(paired.auth_token),
            error: None,
        }),
        Err(err) => json_to_cstr(PairOut {
            ok: false,
            device_id: None,
            device_name: None,
            auth_token: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Runs one low-power Control Plane heartbeat + pending transfer check cycle, returning JSON `{ ok, active_transfers, doze_sleep_secs, error }`.
///
/// # Safety
/// `server_url` and `auth_token` must be valid NUL-terminated UTF-8 strings. Returned pointer must be freed via [`roxifile_mesh_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_sync_cycle(
    server_url: *const c_char,
    auth_token: *const c_char,
    on_wifi: bool,
    battery_percent: u8,
    charging: bool,
) -> *mut c_char {
    #[derive(Serialize)]
    struct SyncOut {
        ok: bool,
        active_transfers: usize,
        doze_sleep_secs: u64,
        error: Option<String>,
    }

    let ctrl = CONTROLLER.get_or_init(|| AndroidMeshAgentController::new(20, true));
    ctrl.update_power_state(on_wifi, battery_percent, charging, 0);
    if let Err(err) = ctrl.can_run_transfer() {
        return json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            error: Some(err.to_string()),
        });
    }

    let (Some(server), Some(token)) = (cstr_to_string(server_url), cstr_to_string(auth_token)) else {
        return json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            error: Some("Missing server URL or device token.".to_owned()),
        });
    };
    let Some(rt) = runtime() else {
        return json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            error: Some("Tokio runtime unavailable.".to_owned()),
        });
    };

    let cycle_res = rt.block_on(async move {
        let client = MeshControlClient::new(&server)?;
        let _dev = client
            .heartbeat(
                &token,
                &HeartbeatRequest {
                    connection_type: if on_wifi { "lan" } else { "relay" }.to_owned(),
                    agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                    iroh_node_id: None,
                    relay_url: None,
                    lan_addrs: vec![],
                    roots: vec![],
                },
            )
            .await?;
        client.pending_transfers(&token).await
    });

    match cycle_res {
        Ok(pending) => {
            let count = pending.len();
            ctrl.update_power_state(on_wifi, battery_percent, charging, count);
            json_to_cstr(SyncOut {
                ok: true,
                active_transfers: count,
                doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
                error: None,
            })
        }
        Err(err) => json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            error: Some(err.to_string()),
        }),
    }
}

/// Frees a C string previously allocated by `roxifile_mesh_pair` or `roxifile_mesh_sync_cycle`.
///
/// # Safety
/// Pointer must be either null or returned by this library and never freed twice.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: Caller passes pointer previously created via `CString::into_raw`.
    let _ = unsafe { CString::from_raw(ptr) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_abi_power_policy_and_null_guards_work() {
        assert!(roxifile_mesh_init(20, true));
        assert!(roxifile_mesh_can_transfer(true, 80, false, 0));
        assert!(!roxifile_mesh_can_transfer(false, 80, false, 0));
        assert!(!roxifile_mesh_can_transfer(true, 10, false, 0));
        assert_eq!(roxifile_mesh_doze_sleep_secs(true, 80, false, 0), 180);
        assert_eq!(roxifile_mesh_doze_sleep_secs(true, 80, false, 1), 3);
        assert!(!roxifile_mesh_should_hold_foreground(0));
        assert!(roxifile_mesh_should_hold_foreground(1));

        // Null pointer input returns clean JSON error instead of panicking/UB.
        let ptr = unsafe { roxifile_mesh_pair(std::ptr::null(), std::ptr::null(), std::ptr::null()) };
        let msg = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned();
        assert!(msg.contains("\"ok\":false"));
        unsafe { roxifile_mesh_free_string(ptr) };
        unsafe { roxifile_mesh_free_string(std::ptr::null_mut()) };
    }
}

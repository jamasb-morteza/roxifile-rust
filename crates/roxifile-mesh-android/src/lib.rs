use std::ffi::{CStr, CString, c_char};
use std::net::SocketAddr;
use std::sync::OnceLock;

use roxifile_mesh_core::android_ffi::AndroidMeshAgentController;
use roxifile_mesh_core::client::{HeartbeatRequest, MeshControlClient, PairRequest, TransferProgressUpdate};
use roxifile_mesh_core::confined_fs::ConfinedRoot;
use roxifile_mesh_core::protocol::{LanSendRequest, send_file_over_lan};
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
    struct PendingTransferSummary {
        id: String,
        role: String,
        source_root_id: String,
        source_path: String,
        dest_root_id: String,
        dest_path: String,
        peer_lan_addrs: Vec<String>,
        transfer_ticket: String,
        expected_sha256: Option<String>,
    }

    #[derive(Serialize)]
    struct SyncOut {
        ok: bool,
        active_transfers: usize,
        doze_sleep_secs: u64,
        pending_transfers: Vec<PendingTransferSummary>,
        error: Option<String>,
    }

    let ctrl = CONTROLLER.get_or_init(|| AndroidMeshAgentController::new(20, true));
    ctrl.update_power_state(on_wifi, battery_percent, charging, 0);
    if let Err(err) = ctrl.can_run_transfer() {
        return json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            pending_transfers: vec![],
            error: Some(err.to_string()),
        });
    }

    let (Some(server), Some(token)) = (cstr_to_string(server_url), cstr_to_string(auth_token)) else {
        return json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            pending_transfers: vec![],
            error: Some("Missing server URL or device token.".to_owned()),
        });
    };
    let Some(rt) = runtime() else {
        return json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            pending_transfers: vec![],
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
            let summaries = pending
                .into_iter()
                .map(|t| PendingTransferSummary {
                    id: t.id,
                    role: t.role,
                    source_root_id: t.source_root_id,
                    source_path: t.source_path,
                    dest_root_id: t.dest_root_id,
                    dest_path: t.dest_path,
                    peer_lan_addrs: t.peer_lan_addrs,
                    transfer_ticket: t.transfer_ticket,
                    expected_sha256: t.expected_sha256,
                })
                .collect();
            ctrl.update_power_state(on_wifi, battery_percent, charging, count);
            json_to_cstr(SyncOut {
                ok: true,
                active_transfers: count,
                doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
                pending_transfers: summaries,
                error: None,
            })
        }
        Err(err) => json_to_cstr(SyncOut {
            ok: false,
            active_transfers: 0,
            doze_sleep_secs: ctrl.recommended_doze_sleep_secs(),
            pending_transfers: vec![],
            error: Some(err.to_string()),
        }),
    }
}

/// Transfers a locally staged SAF file to a peer LAN address using X25519 + ChaCha20-Poly1305 E2EE,
/// reporting progress to the Control Plane and returning JSON `{ ok, bytes_transferred, verified_sha256, error }`.
///
/// # Safety
/// Every non-null pointer argument must be a valid NUL-terminated UTF-8 string. Returned pointer must be freed via [`roxifile_mesh_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_send_staged_file(
    server_url: *const c_char,
    auth_token: *const c_char,
    transfer_id: i64,
    peer_addr: *const c_char,
    ticket_secret: *const c_char,
    staged_dir: *const c_char,
    staged_filename: *const c_char,
    dest_root_id: i64,
    dest_rel_path: *const c_char,
    expected_sha256: *const c_char,
) -> *mut c_char {
    #[derive(Serialize)]
    struct SendOut {
        ok: bool,
        bytes_transferred: u64,
        verified_sha256: Option<String>,
        error: Option<String>,
    }

    let err_out = |msg: String| {
        json_to_cstr(SendOut {
            ok: false,
            bytes_transferred: 0,
            verified_sha256: None,
            error: Some(msg),
        })
    };

    let (Some(server), Some(token), Some(peer_raw), Some(ticket), Some(dir), Some(filename), Some(dest_path)) = (
        cstr_to_string(server_url),
        cstr_to_string(auth_token),
        cstr_to_string(peer_addr),
        cstr_to_string(ticket_secret),
        cstr_to_string(staged_dir),
        cstr_to_string(staged_filename),
        cstr_to_string(dest_rel_path),
    ) else {
        return err_out("Missing required staged transfer argument.".to_owned());
    };
    let expected = cstr_to_string(expected_sha256);

    let Ok(peer_sock) = peer_raw.parse::<SocketAddr>() else {
        return err_out("Invalid peer LAN socket address.".to_owned());
    };
    let Some(rt) = runtime() else {
        return err_out("Tokio runtime unavailable.".to_owned());
    };

    let res = rt.block_on(async move {
        let source_root = ConfinedRoot::open(1, &dir)?;
        let client = MeshControlClient::new(&server)?;
        let _ = client
            .report_transfer_progress(
                &token,
                transfer_id,
                &TransferProgressUpdate {
                    status: "in_progress".to_owned(),
                    transport_mode: Some("lan_direct".to_owned()),
                    transferred_bytes: 0,
                    size_bytes: None,
                    verified_sha256: None,
                    error_message: None,
                },
            )
            .await;

        let outcome = send_file_over_lan(LanSendRequest {
            peer_addr: peer_sock,
            transfer_id,
            ticket_secret: &ticket,
            source_root: &source_root,
            source_rel_path: &filename,
            dest_root_id,
            dest_rel_path: &dest_path,
            expected_sha256: expected.as_deref(),
        })
        .await;

        match outcome {
            Ok(done) => {
                let bytes = i64::try_from(done.bytes_transferred).unwrap_or(i64::MAX);
                let _ = client
                    .report_transfer_progress(
                        &token,
                        transfer_id,
                        &TransferProgressUpdate {
                            status: "completed".to_owned(),
                            transport_mode: Some("lan_direct".to_owned()),
                            transferred_bytes: bytes,
                            size_bytes: Some(bytes),
                            verified_sha256: Some(done.verified_sha256.clone()),
                            error_message: None,
                        },
                    )
                    .await;
                Ok(done)
            }
            Err(err) => {
                let _ = client
                    .report_transfer_progress(
                        &token,
                        transfer_id,
                        &TransferProgressUpdate {
                            status: "failed".to_owned(),
                            transport_mode: Some("lan_direct".to_owned()),
                            transferred_bytes: 0,
                            size_bytes: None,
                            verified_sha256: None,
                            error_message: Some(err.to_string()),
                        },
                    )
                    .await;
                Err(err)
            }
        }
    });

    match res {
        Ok(done) => json_to_cstr(SendOut {
            ok: true,
            bytes_transferred: done.bytes_transferred,
            verified_sha256: Some(done.verified_sha256),
            error: None,
        }),
        Err(err) => err_out(err.to_string()),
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

    #[test]
    fn staged_file_ffi_transfers_over_loopback_and_rejects_nulls() {
        let null_ptr = unsafe {
            roxifile_mesh_send_staged_file(
                std::ptr::null(),
                std::ptr::null(),
                1,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        let null_json = unsafe { CStr::from_ptr(null_ptr) }.to_str().unwrap().to_owned();
        assert!(null_json.contains("\"ok\":false"));
        unsafe { roxifile_mesh_free_string(null_ptr) };

        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();
        let payload = b"android-saf-staged-payload-ok";
        std::fs::write(src_dir.path().join("staged.bin"), payload).unwrap();

        let tickets = roxifile_mesh_core::protocol::ActiveTickets::new();
        let dst_reg = roxifile_mesh_core::confined_fs::RootRegistry::new();
        let rt = runtime().unwrap();
        let mut handle = rt.block_on(async {
            dst_reg.register(ConfinedRoot::open(2, dst_dir.path()).unwrap()).await;
            tickets.insert(77, "android-secret-ticket".to_owned()).await;
            roxifile_mesh_core::protocol::start_lan_receiver(
                "127.0.0.1:0".parse().unwrap(),
                dst_reg.clone(),
                tickets.clone(),
            )
            .await
            .unwrap()
        });

        let c_server = CString::new("http://127.0.0.1:9").unwrap();
        let c_token = CString::new("rxm_test_token").unwrap();
        let c_peer = CString::new(handle.local_addr.to_string()).unwrap();
        let c_ticket = CString::new("android-secret-ticket").unwrap();
        let c_dir = CString::new(src_dir.path().to_string_lossy().as_ref()).unwrap();
        let c_file = CString::new("staged.bin").unwrap();
        let c_dest = CString::new("from-phone/photo.bin").unwrap();

        let out_ptr = unsafe {
            roxifile_mesh_send_staged_file(
                c_server.as_ptr(),
                c_token.as_ptr(),
                77,
                c_peer.as_ptr(),
                c_ticket.as_ptr(),
                c_dir.as_ptr(),
                c_file.as_ptr(),
                2,
                c_dest.as_ptr(),
                std::ptr::null(),
            )
        };
        let out_json = unsafe { CStr::from_ptr(out_ptr) }.to_str().unwrap().to_owned();
        unsafe { roxifile_mesh_free_string(out_ptr) };
        handle.shutdown();

        assert!(out_json.contains("\"ok\":true"), "got: {out_json}");
        assert_eq!(
            std::fs::read(dst_dir.path().join("from-phone/photo.bin")).unwrap(),
            payload
        );
    }
}

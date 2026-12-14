use std::ffi::{CStr, CString, c_char};
use std::net::SocketAddr;
use std::sync::OnceLock;

use roxifile_mesh_core::android_ffi::AndroidMeshAgentController;
use roxifile_mesh_core::client::{
    HeartbeatRequest, MeshControlClient, MeshIndexEntryPayload, MobileBackupPolicySummary, PairRequest,
    SyncIndexRequest, TransferProgressUpdate,
};
use roxifile_mesh_core::confined_fs::ConfinedRoot;
use roxifile_mesh_core::lan_identity::LanIdentity;
use roxifile_mesh_core::protocol::{LanSendRequest, send_file_over_authenticated_lan, send_file_over_lan};

fn load_lan_identity(dir: &str, server: &str, device: &str) -> roxifile_mesh_core::MeshResult<LanIdentity> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let path = std::path::Path::new(dir);
        if !path.is_absolute() || !path.is_dir() {
            return Err(roxifile_mesh_core::MeshError::Protocol(
                "Private identity directory required".into(),
            ));
        }
        // Serialize local creation when WorkManager and the foreground service overlap.
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK
            .lock()
            .map_err(|_| roxifile_mesh_core::MeshError::Protocol("Identity lock unavailable".into()))?;
        LanIdentity::load_or_create(&LanIdentity::identity_path(&path.join("mesh"), server, device)?)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let _ = (dir, server, device);
        Err(roxifile_mesh_core::MeshError::Protocol(
            "LAN identity storage unsupported".into(),
        ))
    }
}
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
    sync_cycle(server_url, auth_token, on_wifi, battery_percent, charging, None)
}

/// Identity-aware sync. The directory is app-private, persistent and excluded from backup.
/// # Safety
/// All non-null pointer arguments must be valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_sync_cycle_v2(
    server_url: *const c_char,
    auth_token: *const c_char,
    on_wifi: bool,
    battery_percent: u8,
    charging: bool,
    identity_dir: *const c_char,
) -> *mut c_char {
    sync_cycle(
        server_url,
        auth_token,
        on_wifi,
        battery_percent,
        charging,
        Some(cstr_to_string(identity_dir).unwrap_or_default()),
    )
}

fn sync_cycle(
    server_url: *const c_char,
    auth_token: *const c_char,
    on_wifi: bool,
    battery_percent: u8,
    charging: bool,
    identity_dir: Option<String>,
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
        let client = if identity_dir.is_some() {
            MeshControlClient::new_with_process_session(&server)?
        } else {
            MeshControlClient::new(&server)?
        };
        let identity = if let Some(dir) = identity_dir.as_deref() {
            let id = client.identity_id(&token).await?;
            Some((load_lan_identity(dir, &server, &id)?, id))
        } else {
            None
        };
        let (key, proof) = if let Some((identity, id)) = identity.as_ref() {
            (
                Some(identity.public_key().to_owned()),
                Some(identity.enrollment_proof(id)?),
            )
        } else {
            (None, None)
        };
        let _dev = client
            .heartbeat_with_identity(
                &token,
                &HeartbeatRequest {
                    lan_protocol_version: Some(if key.is_some() { 2 } else { 0 }),
                    lan_public_key: key,
                    lan_key_proof: proof,
                    qos_session: None,
                    qos_sample: None,
                    quic_protocol_version: None,
                    connection_type: if on_wifi { "lan" } else { "relay" }.to_owned(),
                    agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                    iroh_node_id: None,
                    relay_url: None,
                    lan_addrs: vec![],
                    roots: vec![],
                },
                identity.as_ref().map(|(identity, id)| (identity, id.as_str())),
            )
            .await?;
        client.pending_transfers(&token).await
    });

    match cycle_res {
        Ok(pending) => {
            let count = pending.len();
            let summaries = pending
                .into_iter()
                .filter(|t| t.transport_mode == "lan_direct")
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
    send_staged_file(
        server_url,
        auth_token,
        transfer_id,
        peer_addr,
        ticket_secret,
        staged_dir,
        staged_filename,
        dest_root_id,
        dest_rel_path,
        expected_sha256,
        None,
    )
}

/// Send with a registered LAN identity; a v2 transfer never falls back to legacy transport.
/// # Safety
/// All non-null pointer arguments must be valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn roxifile_mesh_send_staged_file_v2(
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
    identity_dir: *const c_char,
) -> *mut c_char {
    send_staged_file(
        server_url,
        auth_token,
        transfer_id,
        peer_addr,
        ticket_secret,
        staged_dir,
        staged_filename,
        dest_root_id,
        dest_rel_path,
        expected_sha256,
        Some(cstr_to_string(identity_dir).unwrap_or_default()),
    )
}

#[allow(clippy::too_many_arguments)]
fn send_staged_file(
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
    identity_dir: Option<String>,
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
        let client = if identity_dir.is_some() {
            MeshControlClient::new_with_process_session(&server)?
        } else {
            MeshControlClient::new(&server)?
        };
        let job = client
            .pending_transfers(&token)
            .await?
            .into_iter()
            .find(|job| {
                job.id.parse::<i64>() == Ok(transfer_id)
                    && job.role == "source"
                    && job.transport_mode == "lan_direct"
                    && job.transfer_ticket == ticket
                    && job.dest_root_id.parse::<i64>() == Ok(dest_root_id)
                    && job.dest_path == dest_path
                    && job
                        .peer_lan_addrs
                        .iter()
                        .any(|addr| addr.parse::<SocketAddr>() == Ok(peer_sock))
            })
            .ok_or(roxifile_mesh_core::MeshError::UnauthorizedTicket)?;
        let lan_identity = if job.lan_authenticated {
            let dir = identity_dir
                .as_deref()
                .ok_or(roxifile_mesh_core::MeshError::UnauthorizedTicket)?;
            let identity = load_lan_identity(dir, &server, &job.source_device_id)?;
            if !job.lan_scoped
                || job.local_lan_public_key.as_deref() != Some(identity.public_key())
                || !job
                    .peer_lan_public_key
                    .as_deref()
                    .is_some_and(roxifile_mesh_core::lan_identity::valid_public_key)
            {
                return Err(roxifile_mesh_core::MeshError::UnauthorizedTicket);
            }
            Some(identity)
        } else {
            // New app versions refuse old scoped-LAN destinations. Legacy ABI remains
            // available only for legacy jobs negotiated by the control plane.
            if identity_dir.is_some() && job.lan_scoped {
                return Err(roxifile_mesh_core::MeshError::UnauthorizedTicket);
            }
            None
        };
        if expected
            .as_deref()
            .is_some_and(|hash| job.expected_sha256.as_deref() != Some(hash))
        {
            return Err(roxifile_mesh_core::MeshError::UnauthorizedTicket);
        }
        let path = source_root.resolve_existing(&filename).await?;
        let meta = tokio::fs::metadata(path).await?;
        if !meta.is_file() {
            return Err(roxifile_mesh_core::MeshError::UnauthorizedTicket);
        }
        let size = i64::try_from(meta.len())
            .map_err(|_| roxifile_mesh_core::MeshError::Protocol("invalid staged size".into()))?;
        client
            .report_transfer_progress(
                &token,
                transfer_id,
                &TransferProgressUpdate {
                    status: "in_progress".to_owned(),
                    transport_mode: Some("lan_direct".to_owned()),
                    transferred_bytes: 0,
                    size_bytes: Some(size),
                    verified_sha256: None,
                    error_message: None,
                },
            )
            .await?;

        let request = LanSendRequest {
            peer_addr: peer_sock,
            transfer_id,
            ticket_secret: &ticket,
            source_root: &source_root,
            source_rel_path: &filename,
            dest_root_id,
            dest_rel_path: &dest_path,
            expected_sha256: job.expected_sha256.as_deref(),
        };
        let outcome = if job.lan_scoped {
            let watch = async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let valid = client.pending_transfers(&token).await?.iter().any(|current| {
                        current.id == job.id
                            && current.role == "source"
                            && current.lan_scoped
                            && current.lan_authenticated == job.lan_authenticated
                            && current.local_lan_public_key == job.local_lan_public_key
                            && current.peer_lan_public_key == job.peer_lan_public_key
                            && current.transport_mode == job.transport_mode
                            && current.transfer_ticket == job.transfer_ticket
                            && current.dest_path == job.dest_path
                            && current.dest_root_id == job.dest_root_id
                            && current.source_root_id == job.source_root_id
                            && current.source_path == job.source_path
                            && current
                                .peer_lan_addrs
                                .iter()
                                .any(|addr| addr.parse::<SocketAddr>() == Ok(peer_sock))
                    });
                    if !valid {
                        return Err(roxifile_mesh_core::MeshError::PeerNotReady);
                    }
                }
            };
            let send = async {
                match (lan_identity.as_ref(), job.peer_lan_public_key.as_deref()) {
                    (Some(identity), Some(peer)) => send_file_over_authenticated_lan(request, identity, peer).await,
                    _ if !job.lan_authenticated => send_file_over_lan(request).await,
                    _ => Err(roxifile_mesh_core::MeshError::UnauthorizedTicket),
                }
            };
            tokio::select! { biased; result = watch => result, result = send => result }
        } else {
            send_file_over_lan(request).await
        };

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
                            status: if job.lan_scoped
                                && matches!(
                                    &err,
                                    roxifile_mesh_core::MeshError::PeerNotReady
                                        | roxifile_mesh_core::MeshError::Io(_)
                                        | roxifile_mesh_core::MeshError::Http(_)
                                        | roxifile_mesh_core::MeshError::InsufficientCapacity
                                        | roxifile_mesh_core::MeshError::RootUnavailable(_)
                                ) {
                                "pending"
                            } else {
                                "failed"
                            }
                            .to_owned(),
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

async fn establish_v2_session(
    server: &str,
    token: &str,
    identity_dir: &str,
) -> roxifile_mesh_core::MeshResult<MeshControlClient> {
    let client = MeshControlClient::new_with_process_session(server)?;
    let device_id = client.identity_id(token).await?;
    let identity = load_lan_identity(identity_dir, server, &device_id)?;
    client
        .heartbeat_with_identity(
            token,
            &HeartbeatRequest {
                lan_protocol_version: Some(2),
                lan_public_key: Some(identity.public_key().to_owned()),
                lan_key_proof: Some(identity.enrollment_proof(&device_id)?),
                qos_session: None,
                qos_sample: None,
                quic_protocol_version: None,
                connection_type: "lan".to_owned(),
                agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                iroh_node_id: None,
                relay_url: None,
                lan_addrs: vec![],
                roots: vec![],
            },
            Some((&identity, device_id.as_str())),
        )
        .await?;
    Ok(client)
}

/// Synchronizes SAF-confined root metadata entries with the Control Plane under an authenticated v2 session.
///
/// # Safety
/// Every pointer argument must be a valid NUL-terminated UTF-8 string. Returned pointer must be freed via [`roxifile_mesh_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_sync_index_v2(
    server_url: *const c_char,
    auth_token: *const c_char,
    root_id: i64,
    entries_json: *const c_char,
    identity_dir: *const c_char,
) -> *mut c_char {
    #[derive(Serialize)]
    struct IndexOut {
        ok: bool,
        root_id: Option<String>,
        upserted: usize,
        deleted: usize,
        error: Option<String>,
    }

    let err_out = |msg: String| {
        json_to_cstr(IndexOut {
            ok: false,
            root_id: None,
            upserted: 0,
            deleted: 0,
            error: Some(msg),
        })
    };

    let (Some(server), Some(token), Some(raw_entries), Some(id_dir)) = (
        cstr_to_string(server_url),
        cstr_to_string(auth_token),
        cstr_to_string(entries_json),
        cstr_to_string(identity_dir),
    ) else {
        return err_out("Missing server URL, device token, entries JSON, or identity directory.".to_owned());
    };

    if root_id <= 0 {
        return err_out("Invalid root_id.".to_owned());
    }

    let upserts: Vec<MeshIndexEntryPayload> = match serde_json::from_str(&raw_entries) {
        Ok(items) => items,
        Err(err) => return err_out(format!("Invalid index entries JSON: {err}")),
    };

    let Some(rt) = runtime() else {
        return err_out("Tokio runtime unavailable.".to_owned());
    };

    match rt.block_on(async move {
        let client = establish_v2_session(&server, &token, &id_dir).await?;
        client
            .sync_index(
                &token,
                &SyncIndexRequest {
                    root_id,
                    upserts,
                    deletes: vec![],
                },
            )
            .await
    }) {
        Ok(res) => json_to_cstr(IndexOut {
            ok: true,
            root_id: Some(res.root_id),
            upserted: res.upserted,
            deleted: res.deleted,
            error: None,
        }),
        Err(err) => err_out(err.to_string()),
    }
}

/// Fetches enabled mobile photo backup policies and existing backed-up SHA-256 hashes under an authenticated v2 session.
///
/// # Safety
/// Every pointer argument must be a valid NUL-terminated UTF-8 string. Returned pointer must be freed via [`roxifile_mesh_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roxifile_mesh_photo_backup_policy_v2(
    server_url: *const c_char,
    auth_token: *const c_char,
    identity_dir: *const c_char,
) -> *mut c_char {
    #[derive(Serialize)]
    struct PolicyOut {
        ok: bool,
        policies: Vec<MobileBackupPolicySummary>,
        backed_up_sha256_hex: Vec<String>,
        error: Option<String>,
    }

    let err_out = |msg: String| {
        json_to_cstr(PolicyOut {
            ok: false,
            policies: vec![],
            backed_up_sha256_hex: vec![],
            error: Some(msg),
        })
    };

    let (Some(server), Some(token), Some(id_dir)) = (
        cstr_to_string(server_url),
        cstr_to_string(auth_token),
        cstr_to_string(identity_dir),
    ) else {
        return err_out("Missing server URL, device token, or identity directory.".to_owned());
    };

    let Some(rt) = runtime() else {
        return err_out("Tokio runtime unavailable.".to_owned());
    };

    match rt.block_on(async move {
        let client = establish_v2_session(&server, &token, &id_dir).await?;
        client.photo_backup_policy(&token).await
    }) {
        Ok(manifest) => json_to_cstr(PolicyOut {
            ok: true,
            policies: manifest.policies,
            backed_up_sha256_hex: manifest.backed_up_sha256_hex,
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

        run_staged_ffi_fixture(false, false);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn staged_android_ffi_interoperates_with_scoped_linux_receiver() {
        run_staged_ffi_fixture(true, false);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn staged_android_ffi_interoperates_with_authenticated_linux_receiver() {
        run_staged_ffi_fixture(true, true);
    }

    fn run_staged_ffi_fixture(scoped: bool, authenticated: bool) {
        use roxifile_mesh_core::protocol::{ActiveTickets, PublicationControl, ScopedTransferTicket};
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();
        let payload = b"android-saf-staged-payload-ok";
        std::fs::write(src_dir.path().join("staged.bin"), payload).unwrap();
        let tickets = ActiveTickets::new();
        let dst_reg = roxifile_mesh_core::confined_fs::RootRegistry::new();
        let rt = runtime().unwrap();
        let (listener, server) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            (listener, url)
        });
        let identity_dir = tempfile::tempdir().unwrap();
        let source_key = if authenticated {
            Some(load_lan_identity(identity_dir.path().to_str().unwrap(), &server, "1").unwrap())
        } else {
            None
        };
        let dest_key = if authenticated {
            Some(load_lan_identity(identity_dir.path().to_str().unwrap(), &server, "2").unwrap())
        } else {
            None
        };
        let mut handle = rt.block_on(async {
            dst_reg.register(ConfinedRoot::open(2, dst_dir.path()).unwrap()).await;
            if scoped {
                let expiry = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
                    + 120;
                tickets
                    .replace_scoped([ScopedTransferTicket {
                        transfer_id: 77,
                        secret: "android-secret-ticket".into(),
                        peer_id: source_key
                            .as_ref()
                            .map(|k| format!("lan-key:{}", k.public_key()))
                            .unwrap_or("lan-device:1".into()),
                        dest_root_id: 2,
                        dest_path: "from-phone/photo.bin".into(),
                        size_bytes: Some(payload.len() as u64),
                        expected_sha256: None,
                        expires_at_unix: expiry,
                    }])
                    .await;
                let control = PublicationControl {
                    client: MeshControlClient::new(&server).unwrap(),
                    bearer: "rxm_dest_fixture".into(),
                };
                if let Some(key) = dest_key.clone() {
                    roxifile_mesh_core::protocol::start_authenticated_lan_receiver(
                        "127.0.0.1:0".parse().unwrap(),
                        dst_reg.clone(),
                        tickets.clone(),
                        control,
                        key,
                    )
                    .await
                    .unwrap()
                } else {
                    roxifile_mesh_core::protocol::start_scoped_lan_receiver(
                        "127.0.0.1:0".parse().unwrap(),
                        dst_reg.clone(),
                        tickets.clone(),
                        control,
                    )
                    .await
                    .unwrap()
                }
            } else {
                tickets.insert(77, "android-secret-ticket".into()).await;
                roxifile_mesh_core::protocol::start_lan_receiver(
                    "127.0.0.1:0".parse().unwrap(),
                    dst_reg.clone(),
                    tickets.clone(),
                )
                .await
                .unwrap()
            }
        });
        let peer = handle.local_addr.to_string();
        let mock=rt.spawn(async move {
            let mut steps=vec![("pending","rxm_test_token"),("pending","rxm_test_token"),("in_progress","rxm_test_token")];
            if scoped { steps.extend([("publishing","rxm_dest_fixture"),("completed","rxm_dest_fixture")]); }
            steps.push(("completed","rxm_test_token"));
            for (step,token) in steps {
                let (stream,_) = listener.accept().await.unwrap();
                let mut reader=BufReader::new(stream);
                let mut first=String::new();reader.read_line(&mut first).await.unwrap();
                let mut length=0usize;let mut authorized=false;
                loop {
                    let mut line=String::new();reader.read_line(&mut line).await.unwrap();
                    if line=="\r\n" {break;}
                    if let Some(value)=line.to_ascii_lowercase().strip_prefix("content-length:") {length=value.trim().parse().unwrap();}
                    if line.to_ascii_lowercase().starts_with("authorization:") {
                        authorized=line.trim().ends_with(&format!("Bearer {token}"));
                    }
                }
                assert!(authorized);
                let mut data=vec![0;length];reader.read_exact(&mut data).await.unwrap();
                let body=if step=="pending" {
                    assert!(first.contains("/api/v1/mesh/transfers/pending"));
                    serde_json::json!({"data":[{
                        "id":"77","role":"source","source_device_id":"1","source_root_id":"1","source_path":"photo.bin",
                        "dest_device_id":"2","dest_root_id":"2","dest_path":"from-phone/photo.bin","peer_device_id":"2",
                        "peer_lan_addrs":[peer],"transport_mode":"lan_direct","lan_scoped":scoped,"lan_authenticated":authenticated,
                        "local_lan_public_key":source_key.as_ref().map(|k|k.public_key()),"peer_lan_public_key":dest_key.as_ref().map(|k|k.public_key()),"status":"pending","transfer_ticket":"android-secret-ticket"
                    }]})
                } else {
                    assert!(first.contains("/api/v1/mesh/transfers/77/progress"));
                    let data:serde_json::Value=serde_json::from_slice(&data).unwrap();
                    assert_eq!(data["status"],step);
                    assert_eq!(data["size_bytes"],payload.len());
                    serde_json::json!({})
                };
                let body=body.to_string();
                reader.get_mut().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).as_bytes()).await.unwrap();
            }
        });
        let c_server = CString::new(server).unwrap();
        let c_token = CString::new("rxm_test_token").unwrap();
        let c_peer = CString::new(handle.local_addr.to_string()).unwrap();
        let c_dir = CString::new(src_dir.path().to_string_lossy().as_ref()).unwrap();
        let c_file = CString::new("staged.bin").unwrap();
        let c_dest = CString::new("from-phone/photo.bin").unwrap();
        let c_identity = CString::new(identity_dir.path().to_str().unwrap()).unwrap();
        let run = |ticket: &str| {
            let c_ticket = CString::new(ticket).unwrap();
            let out = unsafe {
                if authenticated {
                    roxifile_mesh_send_staged_file_v2(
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
                        c_identity.as_ptr(),
                    )
                } else {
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
                }
            };
            let json = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_owned();
            unsafe { roxifile_mesh_free_string(out) };
            json
        };
        assert!(run("wrong-ticket").contains("\"ok\":false"));
        assert!(!dst_dir.path().join("from-phone/photo.bin").exists());
        let out = run("android-secret-ticket");
        assert!(out.contains("\"ok\":true"), "got: {out}");
        rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(5), mock)
                .await
                .unwrap()
                .unwrap()
        });
        handle.shutdown();
        assert_eq!(
            std::fs::read(dst_dir.path().join("from-phone/photo.bin")).unwrap(),
            payload
        );
    }

    #[test]
    fn android_ffi_sync_index_and_photo_backup_policy_v2_work() {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

        let rt = runtime().unwrap();
        let (listener, server) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            (listener, url)
        });

        let mock = rt.spawn(async move {
            for expected_path in [
                "/api/v1/mesh/identity",
                "/api/v1/mesh/heartbeat",
                "/api/v1/mesh/index",
                "/api/v1/mesh/identity",
                "/api/v1/mesh/heartbeat",
                "/api/v1/mesh/photo-backup-policy",
            ] {
                let (stream, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                reader.read_line(&mut first).await.unwrap();
                assert!(first.contains(expected_path), "unexpected request: {first}");

                let mut len = 0usize;
                let mut has_session = false;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).await.unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    if line.to_ascii_lowercase().starts_with("x-roxifile-session:") {
                        has_session = true;
                    }
                }
                assert!(has_session, "missing x-roxifile-session header");
                let mut body_bytes = vec![0u8; len];
                if len > 0 {
                    reader.read_exact(&mut body_bytes).await.unwrap();
                }

                let resp = match expected_path {
                    "/api/v1/mesh/identity" => serde_json::json!({ "device_id": "42" }).to_string(),
                    "/api/v1/mesh/heartbeat" => serde_json::json!({
                        "device": {
                            "id": "42",
                            "name": "Phone QA",
                            "platform": "android",
                            "connection_type": "lan",
                            "online": true,
                            "lan_addrs": [],
                            "roots": []
                        }
                    })
                    .to_string(),
                    "/api/v1/mesh/index" => {
                        let parsed: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
                        assert_eq!(parsed["root_id"], 9);
                        assert_eq!(parsed["upserts"][0]["relative_path"], "DCIM/photo_01.jpg");
                        serde_json::json!({ "root_id": "9", "upserted": 1, "deleted": 0 }).to_string()
                    }
                    "/api/v1/mesh/photo-backup-policy" => serde_json::json!({
                        "policies": [{
                            "id": "3",
                            "device_id": "42",
                            "source_root_id": "9",
                            "enabled": true,
                            "destination_kind": "telegram",
                            "wifi_only": true,
                            "charging_only": false,
                            "min_battery_percent": 30,
                            "include_videos": false,
                            "pending_media_count": "2"
                        }],
                        "backed_up_sha256_hex": ["aa".repeat(32)]
                    })
                    .to_string(),
                    _ => unreachable!(),
                };

                reader
                    .get_mut()
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp.len(),
                            resp
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        });

        let id_dir = tempfile::tempdir().unwrap();
        let c_server = CString::new(server).unwrap();
        let c_token = CString::new("rxm_android_qa").unwrap();
        let c_entries = CString::new(
            serde_json::json!([{
                "relative_path": "DCIM/photo_01.jpg",
                "mime_type": "image/jpeg",
                "size_bytes": 4096,
                "sha256_hex": "bb".repeat(32),
                "modified_at_unix": 1734150100,
                "is_directory": false
            }])
            .to_string(),
        )
        .unwrap();
        let c_id_dir = CString::new(id_dir.path().to_str().unwrap()).unwrap();

        let sync_ptr = unsafe {
            roxifile_mesh_sync_index_v2(
                c_server.as_ptr(),
                c_token.as_ptr(),
                9,
                c_entries.as_ptr(),
                c_id_dir.as_ptr(),
            )
        };
        let sync_json = unsafe { CStr::from_ptr(sync_ptr) }.to_str().unwrap().to_owned();
        unsafe { roxifile_mesh_free_string(sync_ptr) };
        assert!(sync_json.contains("\"ok\":true"), "sync failed: {sync_json}");
        assert!(sync_json.contains("\"upserted\":1"), "sync payload: {sync_json}");

        let pol_ptr =
            unsafe { roxifile_mesh_photo_backup_policy_v2(c_server.as_ptr(), c_token.as_ptr(), c_id_dir.as_ptr()) };
        let pol_json = unsafe { CStr::from_ptr(pol_ptr) }.to_str().unwrap().to_owned();
        unsafe { roxifile_mesh_free_string(pol_ptr) };
        assert!(pol_json.contains("\"ok\":true"), "policy failed: {pol_json}");
        assert!(
            pol_json.contains("\"pending_media_count\":\"2\""),
            "policy payload: {pol_json}"
        );

        rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(5), mock)
                .await
                .unwrap()
                .unwrap()
        });
    }
}

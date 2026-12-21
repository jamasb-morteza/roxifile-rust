use std::path::PathBuf;
use std::sync::Arc;

use roxifile_mesh_core::client::{CreateAgentRootRequest, MeshControlClient};
use roxifile_mesh_core::pairing::random_hex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, RwLock, watch};

use crate::{
    AgentConfig, ConfiguredRoot, RuntimeStatus, ServeOptions, default_shared_folder, expand_tilde,
    install_user_systemd_service, is_user_service_active, is_user_service_installed, is_user_systemd_available,
    load_agent_config, pair_and_register_root, run_serve, sanitize_root_metadata, save_agent_config,
    uninstall_user_systemd_service,
};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 32 * 1024;

struct ManagedWorker {
    shutdown: watch::Sender<bool>,
    handle: tokio::task::JoinHandle<()>,
    client: Option<MeshControlClient>,
}

struct AppState {
    config_path: PathBuf,
    port: u16,
    csrf_token: String,
    initial_link: Mutex<Option<String>>,
    status: Arc<RwLock<RuntimeStatus>>,
    worker: Mutex<Option<ManagedWorker>>,
}

#[derive(Serialize)]
struct StatusResponse {
    paired: bool,
    server_url: Option<String>,
    device_id: Option<String>,
    device_name: Option<String>,
    online: bool,
    running: bool,
    last_error: Option<String>,
    initial_link: Option<String>,
    roots: Vec<RootDto>,
    default_folder: String,
    systemd_supported: bool,
    systemd_installed: bool,
    systemd_active: bool,
}

#[derive(Serialize)]
struct RootDto {
    root_id: i64,
    label: String,
    path: String,
}

#[derive(Deserialize)]
struct ConnectBody {
    link: String,
    folder: Option<String>,
    device_name: Option<String>,
    #[serde(default)]
    install_service: bool,
}

#[derive(Deserialize)]
struct AddRootBody {
    folder: String,
    label: Option<String>,
}

#[derive(Deserialize)]
struct ServiceBody {
    enabled: bool,
}

#[derive(Deserialize)]
struct ListDirsBody {
    path: Option<String>,
}

#[derive(Serialize)]
struct DirEntryDto {
    name: String,
    path: String,
}

#[derive(Serialize)]
struct ShortcutDto {
    label: String,
    path: String,
}

#[derive(Serialize)]
struct ListDirsResponse {
    path: String,
    parent: Option<String>,
    dirs: Vec<DirEntryDto>,
    shortcuts: Vec<ShortcutDto>,
}

enum PickOutcome {
    Selected(String),
    Cancelled,
    Unsupported,
}

#[cfg(any(target_os = "linux", test))]
const XDG_PORTAL_PICKER_PY: &str = r#"import os, secrets, sys, urllib.parse
try:
    import gi
    gi.require_version('Gio', '2.0')
    from gi.repository import Gio, GLib
except Exception:
    sys.exit(20)

try:
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    unique = bus.get_unique_name()
    if not unique:
        sys.exit(20)
    sender = unique.lstrip(':').replace('.', '_')
    token = 'roxi_' + secrets.token_hex(8)
    expected_path = f'/org/freedesktop/portal/desktop/request/{sender}/{token}'
    loop = GLib.MainLoop()
    result = {'code': 20, 'path': ''}

    def on_response(_conn, _sender, _obj_path, _iface, _signal, params):
        try:
            code, data = params.unpack()
        except Exception:
            result['code'] = 20
            loop.quit()
            return
        if code == 0:
            uris = data.get('uris') or []
            if uris:
                parsed = urllib.parse.urlparse(uris[0])
                if parsed.scheme == 'file':
                    result['path'] = urllib.parse.unquote(parsed.path)
                    result['code'] = 0
                else:
                    result['code'] = 20
            else:
                result['code'] = 10
        else:
            result['code'] = 10
        loop.quit()

    sub_ids = [
        bus.signal_subscribe(
            'org.freedesktop.portal.Desktop',
            'org.freedesktop.portal.Request',
            'Response',
            expected_path,
            None,
            Gio.DBusSignalFlags.NONE,
            on_response,
        )
    ]

    opts = {
        'handle_token': GLib.Variant('s', token),
        'directory': GLib.Variant('b', True),
        'modal': GLib.Variant('b', True),
    }
    reply = bus.call_sync(
        'org.freedesktop.portal.Desktop',
        '/org/freedesktop/portal/desktop',
        'org.freedesktop.portal.FileChooser',
        'OpenFile',
        GLib.Variant('(ssa{sv})', ('', 'Select RoxiFile Folder', opts)),
        GLib.VariantType('(o)'),
        Gio.DBusCallFlags.NONE,
        -1,
        None,
    )
    returned_path = reply.unpack()[0]
    if returned_path and returned_path != expected_path:
        sub_ids.append(
            bus.signal_subscribe(
                'org.freedesktop.portal.Desktop',
                'org.freedesktop.portal.Request',
                'Response',
                returned_path,
                None,
                Gio.DBusSignalFlags.NONE,
                on_response,
            )
        )

    def on_timeout():
        result['code'] = 10
        loop.quit()
        return False

    GLib.timeout_add_seconds(300, on_timeout)
    loop.run()
    for sid in sub_ids:
        bus.signal_unsubscribe(sid)
    if result['code'] == 0 and result['path']:
        sys.stdout.write(result['path'])
        sys.stdout.flush()
    sys.exit(result['code'])
except Exception:
    sys.exit(20)
"#;

fn sanitize_initial_link(raw: Option<String>) -> Option<String> {
    let candidate = raw?;
    let trimmed = candidate.trim();
    if roxifile_mesh_core::pairing::parse_pairing_link(trimmed).is_ok() {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

pub(crate) async fn run_local_app(
    config_path: PathBuf,
    port: u16,
    open_browser: bool,
    initial_link: Option<String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let listener = match TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
    };
    let bound_port = listener.local_addr()?.port();
    let csrf_token = random_hex(32)?;

    let state = Arc::new(AppState {
        config_path: config_path.clone(),
        port: bound_port,
        csrf_token,
        initial_link: Mutex::new(sanitize_initial_link(initial_link)),
        status: Arc::new(RwLock::new(RuntimeStatus::default())),
        worker: Mutex::new(None),
    });

    if config_path.exists()
        && !is_user_service_active()
        && let Ok(cfg) = load_agent_config(&config_path)
    {
        start_worker(&state, cfg).await;
    }

    let url = format!("http://127.0.0.1:{bound_port}/");
    println!("RoxiFile Mesh setup UI running at {url}");
    if open_browser {
        spawn_open_browser(&url);
    }

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    continue;
                };
                let state = state.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(stream, state).await;
                });
            }
        }
    }

    stop_worker(&state).await;
    Ok(())
}

async fn start_worker(state: &Arc<AppState>, cfg: AgentConfig) {
    stop_worker(state).await;
    let client = build_client(&cfg.server_url).ok();
    let (tx, rx) = watch::channel(false);
    let config_path = state.config_path.clone();
    let status = state.status.clone();
    {
        let mut st = status.write().await;
        st.running = true;
        st.last_error = None;
    }
    let worker_client = client.clone();
    let handle = tokio::spawn(async move {
        let opts = ServeOptions::default_with_config(config_path);
        let result = run_serve(cfg, opts, worker_client, Some(rx), Some(status.clone())).await;
        let mut st = status.write().await;
        st.running = false;
        st.online = false;
        if let Err(err) = result {
            st.last_error = Some(err.to_string());
        }
    });
    *state.worker.lock().await = Some(ManagedWorker {
        shutdown: tx,
        handle,
        client,
    });
}

async fn stop_worker(state: &Arc<AppState>) {
    let existing = state.worker.lock().await.take();
    if let Some(worker) = existing {
        let _ = worker.shutdown.send(true);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), worker.handle).await;
    }
    let mut st = state.status.write().await;
    st.running = false;
    st.online = false;
}

fn build_client(server_url: &str) -> Result<MeshControlClient, roxifile_mesh_core::MeshError> {
    #[cfg(target_os = "linux")]
    {
        MeshControlClient::new_with_process_session(server_url)
    }
    #[cfg(not(target_os = "linux"))]
    {
        MeshControlClient::new(server_url)
    }
}

fn is_allowed_host(host: Option<&str>, port: u16) -> bool {
    let Some(host) = host.map(str::trim) else {
        return false;
    };
    host.eq_ignore_ascii_case(&format!("127.0.0.1:{port}")) || host.eq_ignore_ascii_case(&format!("localhost:{port}"))
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn handle_connection(mut stream: TcpStream, state: Arc<AppState>) -> std::io::Result<()> {
    let Some((method, path, headers, body)) = read_http_request(&mut stream).await? else {
        return Ok(());
    };
    let host = header_value(&headers, "host");
    if !is_allowed_host(host, state.port) {
        return write_json(
            &mut stream,
            403,
            &serde_json::json!({ "error": "Invalid host header." }),
        )
        .await;
    }

    if method == "POST" {
        let token = header_value(&headers, "x-roxi-local-token").unwrap_or("");
        if !constant_time_eq(token, &state.csrf_token) {
            return write_json(
                &mut stream,
                403,
                &serde_json::json!({ "error": "Missing or invalid security token." }),
            )
            .await;
        }
    }

    match (method.as_str(), path.as_str()) {
        ("GET", "/") => {
            let html = render_page(&state.csrf_token);
            write_response(&mut stream, 200, "text/html; charset=utf-8", html.as_bytes()).await
        }
        ("GET", "/api/status") => {
            let status = build_status(&state).await;
            write_json(&mut stream, 200, &status).await
        }
        ("POST", "/api/connect") => handle_connect(&mut stream, &state, &body).await,
        ("POST", "/api/roots") => handle_add_root(&mut stream, &state, &body).await,
        ("POST", "/api/service") => handle_service(&mut stream, &state, &body).await,
        ("POST", "/api/disconnect") => handle_disconnect(&mut stream, &state).await,
        ("POST", "/api/pick-folder") => handle_pick_folder(&mut stream).await,
        ("POST", "/api/list-dirs") => handle_list_dirs(&mut stream, &body).await,
        _ => write_json(&mut stream, 404, &serde_json::json!({ "error": "Not found." })).await,
    }
}

async fn build_status(state: &Arc<AppState>) -> StatusResponse {
    let cfg = load_agent_config(&state.config_path).ok();
    let initial_link = if cfg.is_none() {
        state.initial_link.lock().await.clone()
    } else {
        None
    };
    let rt = state.status.read().await.clone();
    let systemd_supported = is_user_systemd_available();
    let systemd_installed = is_user_service_installed();
    let systemd_active = is_user_service_active();
    let running = rt.running || systemd_active;
    let online = rt.online || systemd_active;
    StatusResponse {
        paired: cfg.is_some(),
        server_url: cfg.as_ref().map(|c| c.server_url.clone()),
        device_id: cfg.as_ref().map(|c| c.device_id.clone()),
        device_name: cfg.as_ref().map(|c| c.device_name.clone()),
        online,
        running,
        last_error: rt.last_error,
        initial_link,
        roots: cfg
            .map(|c| {
                c.roots
                    .into_iter()
                    .map(|r| RootDto {
                        root_id: r.root_id,
                        label: r.label,
                        path: r.path.display().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        default_folder: default_shared_folder().display().to_string(),
        systemd_supported,
        systemd_installed,
        systemd_active,
    }
}

async fn handle_connect(stream: &mut TcpStream, state: &Arc<AppState>, body: &[u8]) -> std::io::Result<()> {
    let parsed: ConnectBody = match serde_json::from_slice(body) {
        Ok(b) => b,
        Err(_) => return write_json(stream, 400, &serde_json::json!({ "error": "Invalid JSON body." })).await,
    };
    let folder = parsed
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(expand_tilde)
        .unwrap_or_else(default_shared_folder);
    stop_worker(state).await;
    if is_user_service_installed() {
        let _ = uninstall_user_systemd_service();
    }

    let cfg = match pair_and_register_root(
        &parsed.link,
        &folder,
        parsed.device_name.as_deref(),
        None,
        &state.config_path,
    )
    .await
    {
        Ok(cfg) => cfg,
        Err(err) => return write_json(stream, 400, &serde_json::json!({ "error": err.to_string() })).await,
    };

    *state.initial_link.lock().await = None;
    let mut warning: Option<String> = None;
    if parsed.install_service && is_user_systemd_available() {
        if let Err(err) = install_user_systemd_service(&state.config_path) {
            warning = Some(err.to_string());
            start_worker(state, cfg).await;
        }
    } else {
        start_worker(state, cfg).await;
    }

    let mut status = serde_json::to_value(build_status(state).await).unwrap_or_default();
    if let Some(w) = warning {
        status["warning"] = serde_json::json!(w);
    }
    write_json(stream, 200, &status).await
}

async fn handle_add_root(stream: &mut TcpStream, state: &Arc<AppState>, body: &[u8]) -> std::io::Result<()> {
    let parsed: AddRootBody = match serde_json::from_slice(body) {
        Ok(b) => b,
        Err(_) => return write_json(stream, 400, &serde_json::json!({ "error": "Invalid JSON body." })).await,
    };
    let mut cfg = match load_agent_config(&state.config_path) {
        Ok(c) => c,
        Err(_) => {
            return write_json(
                stream,
                400,
                &serde_json::json!({ "error": "Device is not paired yet." }),
            )
            .await;
        }
    };
    let folder = expand_tilde(parsed.folder.trim());
    if let Err(err) = std::fs::create_dir_all(&folder) {
        return write_json(
            stream,
            400,
            &serde_json::json!({ "error": format!("Cannot create folder: {err}") }),
        )
        .await;
    }
    let (label, rel_path) = sanitize_root_metadata(&folder, parsed.label.as_deref());
    let live_client = state.worker.lock().await.as_ref().and_then(|w| w.client.clone());
    let client = match live_client {
        Some(c) => c,
        None => match MeshControlClient::new(&cfg.server_url) {
            Ok(c) => c,
            Err(err) => return write_json(stream, 400, &serde_json::json!({ "error": err.to_string() })).await,
        },
    };
    let root = match client
        .create_root(
            &cfg.auth_token,
            &CreateAgentRootRequest {
                label: label.clone(),
                root_kind: "directory".to_owned(),
                relative_label_path: rel_path,
                mount_identity: None,
                allow_read: true,
                allow_write: true,
            },
        )
        .await
    {
        Ok(r) => r,
        Err(err) => return write_json(stream, 400, &serde_json::json!({ "error": err.to_string() })).await,
    };
    let root_id: i64 = match root.id.parse() {
        Ok(id) => id,
        Err(_) => {
            return write_json(
                stream,
                500,
                &serde_json::json!({ "error": "Invalid root id from server." }),
            )
            .await;
        }
    };
    cfg.roots.retain(|r| r.root_id != root_id);
    cfg.roots.push(ConfiguredRoot {
        root_id,
        label: root.label,
        path: folder,
    });
    if let Err(err) = save_agent_config(&state.config_path, &cfg) {
        return write_json(stream, 500, &serde_json::json!({ "error": err.to_string() })).await;
    }
    if is_user_service_active() {
        let _ = crate::restart_user_systemd_service();
    } else {
        start_worker(state, cfg).await;
    }
    let status = build_status(state).await;
    write_json(stream, 200, &status).await
}

async fn handle_service(stream: &mut TcpStream, state: &Arc<AppState>, body: &[u8]) -> std::io::Result<()> {
    let parsed: ServiceBody = match serde_json::from_slice(body) {
        Ok(b) => b,
        Err(_) => return write_json(stream, 400, &serde_json::json!({ "error": "Invalid JSON body." })).await,
    };
    if !is_user_systemd_available() {
        return write_json(
            stream,
            400,
            &serde_json::json!({ "error": "User systemd service is not available on this OS." }),
        )
        .await;
    }
    if parsed.enabled {
        stop_worker(state).await;
        if let Err(err) = install_user_systemd_service(&state.config_path) {
            if let Ok(cfg) = load_agent_config(&state.config_path) {
                start_worker(state, cfg).await;
            }
            return write_json(stream, 500, &serde_json::json!({ "error": err.to_string() })).await;
        }
    } else {
        if let Err(err) = uninstall_user_systemd_service() {
            return write_json(stream, 500, &serde_json::json!({ "error": err.to_string() })).await;
        }
        if let Ok(cfg) = load_agent_config(&state.config_path) {
            start_worker(state, cfg).await;
        }
    }
    let status = build_status(state).await;
    write_json(stream, 200, &status).await
}

async fn handle_disconnect(stream: &mut TcpStream, state: &Arc<AppState>) -> std::io::Result<()> {
    stop_worker(state).await;
    if is_user_service_installed() {
        let _ = uninstall_user_systemd_service();
    }
    if state.config_path.exists() {
        let _ = std::fs::remove_file(&state.config_path);
    }
    *state.initial_link.lock().await = None;
    {
        let mut st = state.status.write().await;
        st.last_error = None;
    }
    let status = build_status(state).await;
    write_json(stream, 200, &status).await
}

fn run_cli_folder_picker(program: &str, args: &[&str]) -> PickOutcome {
    match std::process::Command::new(program).args(args).output() {
        Ok(out) if out.status.success() => {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if p.is_empty() {
                PickOutcome::Cancelled
            } else {
                PickOutcome::Selected(p)
            }
        }
        Ok(_) => PickOutcome::Cancelled,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => PickOutcome::Unsupported,
        Err(_) => PickOutcome::Unsupported,
    }
}

#[cfg(target_os = "linux")]
fn pick_folder_linux() -> PickOutcome {
    let py = if std::path::Path::new("/usr/bin/python3").exists() {
        "/usr/bin/python3"
    } else {
        "python3"
    };
    if let Ok(out) = std::process::Command::new(py)
        .args(["-c", XDG_PORTAL_PICKER_PY])
        .output()
    {
        match out.status.code() {
            Some(0) => {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !p.is_empty() {
                    return PickOutcome::Selected(p);
                }
            }
            Some(10) => return PickOutcome::Cancelled,
            _ => {}
        }
    }

    let home = crate::user_home_dir().display().to_string();
    let tools: [(&str, Vec<&str>); 4] = [
        (
            "zenity",
            vec!["--file-selection", "--directory", "--title=Select RoxiFile Folder"],
        ),
        ("kdialog", vec!["--getexistingdirectory", home.as_str()]),
        ("yad", vec!["--file", "--directory", "--title=Select RoxiFile Folder"]),
        (
            "qarma",
            vec!["--file-selection", "--directory", "--title=Select RoxiFile Folder"],
        ),
    ];
    for (program, args) in tools {
        match run_cli_folder_picker(program, &args) {
            PickOutcome::Unsupported => continue,
            outcome => return outcome,
        }
    }
    PickOutcome::Unsupported
}

async fn handle_pick_folder(stream: &mut TcpStream) -> std::io::Result<()> {
    let outcome = tokio::task::spawn_blocking(|| {
        #[cfg(target_os = "linux")]
        {
            pick_folder_linux()
        }
        #[cfg(target_os = "macos")]
        {
            run_cli_folder_picker(
                "osascript",
                &[
                    "-e",
                    "POSIX path of (choose folder with prompt \"Select RoxiFile Folder\")",
                ],
            )
        }
        #[cfg(target_os = "windows")]
        {
            run_cli_folder_picker(
                "powershell",
                &[
                    "-NoProfile",
                    "-STA",
                    "-Command",
                    "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select RoxiFile Folder'; if ($d.ShowDialog() -eq 'OK') { [Console]::Write($d.SelectedPath) } else { exit 1 }",
                ],
            )
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            PickOutcome::Unsupported
        }
    })
    .await
    .unwrap_or(PickOutcome::Unsupported);

    match outcome {
        PickOutcome::Selected(path) => write_json(stream, 200, &serde_json::json!({ "path": path })).await,
        PickOutcome::Cancelled => write_json(stream, 200, &serde_json::json!({ "cancelled": true })).await,
        PickOutcome::Unsupported => write_json(stream, 200, &serde_json::json!({ "unsupported": true })).await,
    }
}

fn build_list_dirs(requested: Option<&str>) -> ListDirsResponse {
    let home = crate::user_home_dir();
    let candidate = requested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(expand_tilde)
        .unwrap_or_else(|| home.clone());
    let current = if candidate.is_dir() {
        candidate.canonicalize().unwrap_or(candidate)
    } else if home.is_dir() {
        home.canonicalize().unwrap_or_else(|_| home.clone())
    } else {
        std::path::PathBuf::from("/")
    };

    let parent = current.parent().map(|p| p.display().to_string());
    let mut dirs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&current) {
        for entry in entries.flatten() {
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                dirs.push(DirEntryDto {
                    name,
                    path: entry.path().display().to_string(),
                });
            }
        }
    }
    dirs.sort_by_key(|d| d.name.to_ascii_lowercase());
    dirs.truncate(500);

    let mut shortcuts = Vec::new();
    let mut push_shortcut = |label: &str, p: PathBuf| {
        if p.is_dir() {
            shortcuts.push(ShortcutDto {
                label: label.to_owned(),
                path: p.display().to_string(),
            });
        }
    };
    push_shortcut("Home", home.clone());
    push_shortcut("Desktop", home.join("Desktop"));
    push_shortcut("Documents", home.join("Documents"));
    push_shortcut("Downloads", home.join("Downloads"));
    push_shortcut("/mnt", PathBuf::from("/mnt"));
    if let Ok(user) = std::env::var("USER")
        && !user.is_empty()
    {
        push_shortcut("Media", PathBuf::from("/run/media").join(user));
    }

    ListDirsResponse {
        path: current.display().to_string(),
        parent,
        dirs,
        shortcuts,
    }
}

async fn handle_list_dirs(stream: &mut TcpStream, body: &[u8]) -> std::io::Result<()> {
    let parsed: ListDirsBody = if body.is_empty() {
        ListDirsBody { path: None }
    } else {
        match serde_json::from_slice(body) {
            Ok(b) => b,
            Err(_) => return write_json(stream, 400, &serde_json::json!({ "error": "Invalid JSON body." })).await,
        }
    };
    let response = tokio::task::spawn_blocking(move || build_list_dirs(parsed.path.as_deref()))
        .await
        .unwrap_or_else(|_| build_list_dirs(None));
    write_json(stream, 200, &response).await
}

fn spawn_open_browser(url: &str) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

async fn read_http_request(
    stream: &mut TcpStream,
) -> std::io::Result<Option<(String, String, Vec<(String, String)>, Vec<u8>)>> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            write_json(stream, 431, &serde_json::json!({ "error": "Headers too large." })).await?;
            return Ok(None);
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let head = std::str::from_utf8(&buf[..header_end - 4]).unwrap_or("");
    let mut lines = head.split("\r\n");
    let Some(req_line) = lines.next() else {
        return Ok(None);
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let raw_target = parts.next().unwrap_or("/");
    let path = raw_target.split('?').next().unwrap_or("/").to_owned();

    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_owned();
            let val = v.trim().to_owned();
            if key.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().unwrap_or(usize::MAX);
            }
            headers.push((key, val));
        }
    }

    if content_length > MAX_BODY_BYTES {
        write_json(stream, 413, &serde_json::json!({ "error": "Request body too large." })).await?;
        return Ok(None);
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
        if body.len() > MAX_BODY_BYTES {
            write_json(stream, 413, &serde_json::json!({ "error": "Request body too large." })).await?;
            return Ok(None);
        }
    }
    body.truncate(content_length);
    Ok(Some((method, path, headers, body)))
}

async fn write_json(stream: &mut TcpStream, status: u16, value: &impl Serialize) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    write_response(stream, status, "application/json; charset=utf-8", &bytes).await
}

async fn write_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

fn render_page(csrf_token: &str) -> String {
    PAGE_TEMPLATE.replace("__ROXI_TOKEN__", csrf_token)
}

const PAGE_TEMPLATE: &str = r#"<!doctype html>
<html lang="fa" dir="rtl">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="roxi-token" content="__ROXI_TOKEN__">
<title>RoxiFile Mesh</title>
<style>
:root{--bg:#f8fafc;--card:#fff;--fg:#0f172a;--muted:#64748b;--border:#e2e8f0;--primary:#2563eb;--primary-fg:#fff;--ok:#059669;--ok-bg:#ecfdf5;--err:#b91c1c;--err-bg:#fef2f2}
@media(prefers-color-scheme:dark){:root{--bg:#0b1120;--card:#111827;--fg:#f1f5f9;--muted:#94a3b8;--border:#1e293b;--ok:#34d399;--ok-bg:rgba(16,185,129,.12);--err:#fca5a5;--err-bg:rgba(239,68,68,.12)}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:14px/1.6 system-ui,-apple-system,sans-serif;padding:20px}
.wrap{max-width:560px;margin:0 auto;display:grid;gap:14px}
.card{background:var(--card);border:1px solid var(--border);border-radius:16px;padding:18px;box-shadow:0 1px 2px rgba(0,0,0,.04)}
.row{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap}
h1{font-size:18px;margin:0}h2{font-size:14px;margin:0 0 8px}
p{margin:0;color:var(--muted);font-size:13px}
label{display:block;font-size:12px;font-weight:600;margin:12px 0 4px}
input,textarea{width:100%;padding:9px 11px;border:1px solid var(--border);border-radius:10px;background:transparent;color:var(--fg);font:inherit}
textarea{min-height:76px;font-family:ui-monospace,monospace;font-size:12px;direction:ltr;text-align:left}
input[dir=ltr]{direction:ltr;text-align:left;font-family:ui-monospace,monospace;font-size:12px}
button{border:1px solid var(--border);background:var(--card);color:var(--fg);padding:8px 14px;border-radius:10px;cursor:pointer;font:inherit;font-size:13px;font-weight:600}
button.primary{background:var(--primary);border-color:var(--primary);color:var(--primary-fg)}
button.danger{color:var(--err)}
button:disabled{opacity:.55;cursor:not-allowed}
.badge{display:inline-flex;align-items:center;gap:6px;padding:3px 10px;border-radius:999px;font-size:12px;font-weight:600;background:var(--border)}
.badge.ok{background:var(--ok-bg);color:var(--ok)}
.msg{padding:10px 12px;border-radius:10px;font-size:12px;margin-top:10px;display:none}
.msg.err{display:block;background:var(--err-bg);color:var(--err)}
.msg.ok{display:block;background:var(--ok-bg);color:var(--ok)}
ul{list-style:none;margin:0;padding:0;display:grid;gap:8px}
li{border:1px solid var(--border);border-radius:10px;padding:10px 12px;font-size:12px}
.mono{font-family:ui-monospace,monospace;direction:ltr;text-align:left;word-break:break-all;color:var(--muted)}
.chk{display:flex;align-items:center;gap:8px;margin-top:12px;font-size:12px;color:var(--muted)}
.chk input{width:auto}
.modal-bg{position:fixed;inset:0;background:rgba(0,0,0,.55);display:none;align-items:center;justify-content:center;padding:16px;z-index:50}
.modal-bg.open{display:flex}
.modal{width:100%;max-width:500px;max-height:82vh;display:flex;flex-direction:column;gap:10px;background:var(--card);border:1px solid var(--border);border-radius:16px;padding:16px}
.chips{display:flex;flex-wrap:wrap;gap:6px}
.chip{padding:4px 9px;font-size:11px;border-radius:999px}
.dir-list{overflow-y:auto;max-height:280px;display:grid;gap:4px;padding:2px}
.dir-item{display:flex;width:100%;justify-content:flex-start;text-align:left;direction:ltr;font-family:ui-monospace,monospace;font-size:12px;padding:7px 10px;border-radius:8px}
.dir-item:hover{border-color:var(--primary)}
</style>
</head>
<body>
<div class="wrap">
  <div class="card row">
    <div>
      <h1 id="title">اتصال دستگاه به RoxiFile</h1>
      <p id="subtitle">لینک اتصال را وارد کنید و پوشه اشتراکی خود را بسازید.</p>
    </div>
    <button id="langBtn" type="button">EN</button>
  </div>
  <div id="connectCard" class="card">
    <label for="linkInput" id="linkLabel">لینک اتصال (roxifile://pair?...)</label>
    <textarea id="linkInput" placeholder="roxifile://pair?server=...&code=rxp_..."></textarea>
    <label for="folderInput" id="folderLabel">پوشه اشتراکی روی این دستگاه</label>
    <div class="row">
      <input id="folderInput" dir="ltr" style="flex:1;min-width:180px">
      <button id="pickBtn" type="button">انتخاب…</button>
    </div>
    <label for="nameInput" id="nameLabel">نام دستگاه (اختیاری)</label>
    <input id="nameInput">
    <label class="chk" id="svcWrap" style="display:none"><input id="svcChk" type="checkbox" checked><span id="svcLbl">اجرای خودکار در پس‌زمینه (systemd --user)</span></label>
    <div class="row" style="margin-top:14px">
      <button id="connectBtn" class="primary" type="button">اتصال و اجرا</button>
    </div>
    <div id="connectMsg" class="msg"></div>
  </div>
  <div id="statusCard" class="card" style="display:none">
    <div class="row">
      <div>
        <h2 id="devName"></h2>
        <p id="devMeta" class="mono"></p>
      </div>
      <span id="stateBadge" class="badge"></span>
    </div>
    <div id="errBox" class="msg"></div>
    <h2 id="rootsTitle" style="margin-top:14px">پوشه‌های اشتراکی</h2>
    <ul id="rootsList"></ul>
    <label for="addFolderInput" id="addFolderLabel">افزودن پوشه جدید</label>
    <div class="row">
      <input id="addFolderInput" dir="ltr" style="flex:1;min-width:180px">
      <button id="addPickBtn" type="button">انتخاب…</button>
      <button id="addRootBtn" class="primary" type="button">افزودن</button>
    </div>
    <div id="rootMsg" class="msg"></div>
    <div class="row" style="margin-top:16px;padding-top:12px;border-top:1px solid var(--border)">
      <button id="svcToggleBtn" type="button" style="display:none"></button>
      <button id="discBtn" class="danger" type="button">قطع اتصال دستگاه</button>
    </div>
  </div>
</div>
<div id="dirModal" class="modal-bg" role="dialog" aria-modal="true" aria-labelledby="dirModalTitle">
  <div class="modal">
    <div class="row">
      <h2 id="dirModalTitle" style="margin:0">انتخاب پوشه</h2>
      <button id="dirCloseBtn" type="button" style="padding:4px 10px">×</button>
    </div>
    <div id="dirCurrent" class="mono" style="padding:7px 10px;border:1px solid var(--border);border-radius:8px;font-size:12px"></div>
    <div id="dirShortcuts" class="chips"></div>
    <div id="dirList" class="dir-list"></div>
    <div id="dirEmpty" style="display:none;font-size:12px;color:var(--muted);padding:8px">زیرپوشه‌ای وجود ندارد.</div>
    <div class="row" style="padding-top:8px;border-top:1px solid var(--border)">
      <button id="dirCancelBtn" type="button">انصراف</button>
      <button id="dirChooseBtn" class="primary" type="button">انتخاب این پوشه</button>
    </div>
  </div>
</div>
<script>
const TOKEN=document.querySelector('meta[name="roxi-token"]').content;
let lang='fa',lastStatus=null,activeDirTarget=null,activeDirPath='';
const T={
 fa:{dir:'rtl',lang:'fa',toggle:'EN',title:'اتصال دستگاه به RoxiFile',subtitle:'لینک اتصال را وارد کنید و پوشه اشتراکی خود را بسازید.',linkLabel:'لینک اتصال (roxifile://pair?...)',folderLabel:'پوشه اشتراکی روی این دستگاه',pick:'انتخاب…',nameLabel:'نام دستگاه (اختیاری)',svcLbl:'اجرای خودکار در پس‌زمینه (systemd --user)',connect:'اتصال و اجرا',online:'آنلاین',offline:'در حال اتصال…',rootsTitle:'پوشه‌های اشتراکی',addFolder:'افزودن پوشه جدید',addBtn:'افزودن',enableSvc:'فعال‌سازی اجرای خودکار',disableSvc:'توقف سرویس خودکار',disc:'قطع اتصال دستگاه',working:'در حال انجام…',dirTitle:'انتخاب پوشه',dirCancel:'انصراف',dirChoose:'انتخاب این پوشه',dirEmpty:'زیرپوشه‌ای در این مسیر وجود ندارد.'},
 en:{dir:'ltr',lang:'en',toggle:'FA',title:'Connect device to RoxiFile',subtitle:'Paste your pairing link and choose a shared folder.',linkLabel:'Pairing link (roxifile://pair?...)',folderLabel:'Shared folder on this device',pick:'Browse…',nameLabel:'Device name (optional)',svcLbl:'Run automatically in background (systemd --user)',connect:'Connect & Start',online:'Online',offline:'Connecting…',rootsTitle:'Shared folders',addFolder:'Add another folder',addBtn:'Add',enableSvc:'Enable auto-start service',disableSvc:'Disable auto-start service',disc:'Disconnect device',working:'Working…',dirTitle:'Select folder',dirCancel:'Cancel',dirChoose:'Select this folder',dirEmpty:'No subfolders in this directory.'}
};
function applyLang(){
 const t=T[lang];document.documentElement.lang=t.lang;document.documentElement.dir=t.dir;
 langBtn.textContent=t.toggle;title.textContent=t.title;subtitle.textContent=t.subtitle;
 linkLabel.textContent=t.linkLabel;folderLabel.textContent=t.folderLabel;pickBtn.textContent=t.pick;
 addPickBtn.textContent=t.pick;nameLabel.textContent=t.nameLabel;svcLbl.textContent=t.svcLbl;
 connectBtn.textContent=t.connect;rootsTitle.textContent=t.rootsTitle;addFolderLabel.textContent=t.addFolder;
 addRootBtn.textContent=t.addBtn;discBtn.textContent=t.disc;dirModalTitle.textContent=t.dirTitle;
 dirCancelBtn.textContent=t.dirCancel;dirChooseBtn.textContent=t.dirChoose;dirEmpty.textContent=t.dirEmpty;
 if(lastStatus)render(lastStatus);
}
function showMsg(el,text,kind){el.textContent=text||'';el.className='msg'+(text?' '+kind:'');}
async function post(url,data){
 const r=await fetch(url,{method:'POST',headers:{'Content-Type':'application/json','X-Roxi-Local-Token':TOKEN},body:JSON.stringify(data||{})});
 const j=await r.json();if(!r.ok)throw new Error(j.error||'Request failed');return j;
}
function render(s){
 lastStatus=s;const t=T[lang];
 if(!folderInput.value)folderInput.value=s.default_folder||'';
 if(!s.paired&&s.initial_link&&!linkInput.value)linkInput.value=s.initial_link;
 svcWrap.style.display=s.systemd_supported?'flex':'none';
 connectCard.style.display=s.paired?'none':'block';
 statusCard.style.display=s.paired?'block':'none';
 if(!s.paired)return;
 devName.textContent=(s.device_name||'Device')+' (#'+(s.device_id||'')+')';
 devMeta.textContent=s.server_url||'';
 stateBadge.textContent=s.online?t.online:t.offline;
 stateBadge.className='badge'+(s.online?' ok':'');
 showMsg(errBox,s.last_error||'','err');
 rootsList.innerHTML='';
 for(const r of(s.roots||[])){
  const li=document.createElement('li');
  li.innerHTML='<strong></strong><div class="mono"></div>';
  li.querySelector('strong').textContent=r.label+' (#'+r.root_id+')';
  li.querySelector('.mono').textContent=r.path;
  rootsList.appendChild(li);
 }
 if(s.systemd_supported){
  svcToggleBtn.style.display='inline-block';
  svcToggleBtn.textContent=s.systemd_active||s.systemd_installed?t.disableSvc:t.enableSvc;
 }else{svcToggleBtn.style.display='none';}
}
async function refresh(){try{const r=await fetch('/api/status');if(r.ok)render(await r.json());}catch{}}
langBtn.onclick=()=>{lang=lang==='fa'?'en':'fa';applyLang();};
async function openDirBrowser(target,startPath){
 activeDirTarget=target;dirModal.classList.add('open');await loadDir(startPath);
}
async function loadDir(p){
 const r=await post('/api/list-dirs',{path:p||''});
 activeDirPath=r.path;dirCurrent.textContent=r.path;dirShortcuts.innerHTML='';dirList.innerHTML='';
 for(const s of(r.shortcuts||[])){
  const b=document.createElement('button');b.type='button';b.className='chip';b.textContent=s.label;
  b.onclick=()=>loadDir(s.path);dirShortcuts.appendChild(b);
 }
 if(r.parent&&r.parent!==r.path){
  const up=document.createElement('button');up.type='button';up.className='dir-item';up.textContent='..';
  up.onclick=()=>loadDir(r.parent);dirList.appendChild(up);
 }
 const dirs=r.dirs||[];dirEmpty.style.display=dirs.length?'none':'block';
 for(const d of dirs){
  const b=document.createElement('button');b.type='button';b.className='dir-item';b.textContent=d.name+'/';
  b.onclick=()=>loadDir(d.path);dirList.appendChild(b);
 }
}
async function pickFolder(btn,target){
 btn.disabled=true;const prev=btn.textContent;btn.textContent='…';
 try{
  const r=await post('/api/pick-folder');
  if(r.path){target.value=r.path;return;}
  if(r.cancelled)return;
  await openDirBrowser(target,target.value);
 }catch{await openDirBrowser(target,target.value);}
 finally{btn.disabled=false;btn.textContent=prev;}
}
dirCloseBtn.onclick=()=>dirModal.classList.remove('open');
dirCancelBtn.onclick=()=>dirModal.classList.remove('open');
dirChooseBtn.onclick=()=>{if(activeDirTarget&&activeDirPath)activeDirTarget.value=activeDirPath;dirModal.classList.remove('open');};
pickBtn.onclick=()=>pickFolder(pickBtn,folderInput);
addPickBtn.onclick=()=>pickFolder(addPickBtn,addFolderInput);
connectBtn.onclick=async()=>{
 showMsg(connectMsg,'','');connectBtn.disabled=true;connectBtn.textContent=T[lang].working;
 try{const s=await post('/api/connect',{link:linkInput.value,folder:folderInput.value,device_name:nameInput.value||null,install_service:svcChk.checked});linkInput.value='';render(s);}
 catch(e){showMsg(connectMsg,e.message,'err');}
 finally{connectBtn.disabled=false;connectBtn.textContent=T[lang].connect;}
};
addRootBtn.onclick=async()=>{
 showMsg(rootMsg,'','');if(!addFolderInput.value.trim())return;addRootBtn.disabled=true;
 try{const s=await post('/api/roots',{folder:addFolderInput.value});addFolderInput.value='';render(s);}
 catch(e){showMsg(rootMsg,e.message,'err');}
 finally{addRootBtn.disabled=false;}
};
svcToggleBtn.onclick=async()=>{
 if(!lastStatus)return;svcToggleBtn.disabled=true;
 try{render(await post('/api/service',{enabled:!(lastStatus.systemd_active||lastStatus.systemd_installed)}));}
 catch(e){showMsg(rootMsg,e.message,'err');}
 finally{svcToggleBtn.disabled=false;}
};
discBtn.onclick=async()=>{discBtn.disabled=true;try{render(await post('/api/disconnect'));}finally{discBtn.disabled=false;}};
applyLang();refresh();setInterval(refresh,3000);
</script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_loopback_host_and_csrf_token() {
        assert!(is_allowed_host(Some("127.0.0.1:47821"), 47821));
        assert!(is_allowed_host(Some("localhost:47821"), 47821));
        assert!(!is_allowed_host(Some("evil.example.com:47821"), 47821));
        assert!(!is_allowed_host(Some("127.0.0.1:9999"), 47821));
        assert!(constant_time_eq("abc123", "abc123"));
        assert!(!constant_time_eq("abc123", "abc124"));
        assert!(!constant_time_eq("abc", "abcd"));
    }

    #[tokio::test]
    async fn status_response_never_leaks_auth_token() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("agent.json");
        let cfg = AgentConfig {
            server_url: "https://example.test".to_owned(),
            device_id: "7".to_owned(),
            device_name: "My Laptop".to_owned(),
            auth_token: "rxm_super_secret_token_value".to_owned(),
            roots: vec![ConfiguredRoot {
                root_id: 12,
                label: "RoxiFile".to_owned(),
                path: tmp.path().join("RoxiFile"),
            }],
        };
        save_agent_config(&cfg_path, &cfg).unwrap();
        let state = Arc::new(AppState {
            config_path: cfg_path,
            port: 47821,
            csrf_token: "tok".to_owned(),
            initial_link: Mutex::new(None),
            status: Arc::new(RwLock::new(RuntimeStatus::default())),
            worker: Mutex::new(None),
        });
        let json = serde_json::to_string(&build_status(&state).await).unwrap();
        assert!(!json.contains("rxm_super_secret_token_value"));
        assert!(!json.contains("auth_token"));
        assert!(json.contains("\"device_id\":\"7\""));
    }

    #[tokio::test]
    async fn rejects_bad_host_and_missing_csrf_token() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let tmp = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState {
            config_path: tmp.path().join("agent.json"),
            port,
            csrf_token: "secret_csrf".to_owned(),
            initial_link: Mutex::new(None),
            status: Arc::new(RwLock::new(RuntimeStatus::default())),
            worker: Mutex::new(None),
        });
        let st = state.clone();
        let srv = tokio::spawn(async move {
            for _ in 0..2 {
                let (stream, _) = listener.accept().await.unwrap();
                let _ = handle_connection(stream, st.clone()).await;
            }
        });

        let mut s1 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s1.write_all(b"GET /api/status HTTP/1.1\r\nHost: evil.example\r\n\r\n")
            .await
            .unwrap();
        let mut r1 = String::new();
        s1.read_to_string(&mut r1).await.unwrap();
        assert!(r1.starts_with("HTTP/1.1 403"));

        let mut s2 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "POST /api/connect HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
        );
        s2.write_all(req.as_bytes()).await.unwrap();
        let mut r2 = String::new();
        s2.read_to_string(&mut r2).await.unwrap();
        assert!(r2.starts_with("HTTP/1.1 403"));

        srv.await.unwrap();
    }

    #[tokio::test]
    async fn surfaces_valid_initial_link_and_ignores_invalid() {
        let tmp = tempfile::tempdir().unwrap();
        let valid_link = "roxifile://pair?server=https%3A%2F%2Fexample.test&code=rxp_demo123";
        let state = Arc::new(AppState {
            config_path: tmp.path().join("agent.json"),
            port: 47821,
            csrf_token: "tok".to_owned(),
            initial_link: Mutex::new(sanitize_initial_link(Some(valid_link.to_owned()))),
            status: Arc::new(RwLock::new(RuntimeStatus::default())),
            worker: Mutex::new(None),
        });
        let status = build_status(&state).await;
        assert_eq!(status.initial_link.as_deref(), Some(valid_link));
        assert!(sanitize_initial_link(Some("javascript:alert(1)".to_owned())).is_none());
        assert!(sanitize_initial_link(Some("roxifile://pair?server=https://x.test&code=bad".to_owned())).is_none());
        let json = serde_json::to_string(&status).unwrap();
        assert!(!json.contains("auth_token"));
    }

    #[tokio::test]
    async fn lists_local_subdirectories_and_rejects_bad_host() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("Photos")).unwrap();
        std::fs::create_dir(tmp.path().join("archive")).unwrap();
        std::fs::create_dir(tmp.path().join(".hidden")).unwrap();
        std::fs::write(tmp.path().join("file.txt"), b"x").unwrap();

        let listed = build_list_dirs(Some(&tmp.path().display().to_string()));
        let names: Vec<_> = listed.dirs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["archive", "Photos"]);
        assert!(listed.parent.is_some());

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(AppState {
            config_path: tmp.path().join("agent.json"),
            port,
            csrf_token: "csrf_dir".to_owned(),
            initial_link: Mutex::new(None),
            status: Arc::new(RwLock::new(RuntimeStatus::default())),
            worker: Mutex::new(None),
        });
        let st = state.clone();
        let srv = tokio::spawn(async move {
            for _ in 0..2 {
                let (stream, _) = listener.accept().await.unwrap();
                let _ = handle_connection(stream, st.clone()).await;
            }
        });

        let mut bad = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let bad_req = format!(
            "POST /api/list-dirs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
        );
        bad.write_all(bad_req.as_bytes()).await.unwrap();
        let mut bad_res = String::new();
        bad.read_to_string(&mut bad_res).await.unwrap();
        assert!(bad_res.starts_with("HTTP/1.1 403"));

        let body = serde_json::json!({ "path": tmp.path().display().to_string() }).to_string();
        let mut ok = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let ok_req = format!(
            "POST /api/list-dirs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Roxi-Local-Token: csrf_dir\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        ok.write_all(ok_req.as_bytes()).await.unwrap();
        let mut ok_res = String::new();
        ok.read_to_string(&mut ok_res).await.unwrap();
        assert!(ok_res.starts_with("HTTP/1.1 200"));
        assert!(ok_res.contains("\"Photos\""));
        assert!(!ok_res.contains(".hidden"));

        srv.await.unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn xdg_portal_picker_script_has_valid_python_syntax() {
        let py = if std::path::Path::new("/usr/bin/python3").exists() {
            "/usr/bin/python3"
        } else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("portal.py");
        std::fs::write(&script, XDG_PORTAL_PICKER_PY).unwrap();
        let status = std::process::Command::new(py)
            .args(["-m", "py_compile"])
            .arg(&script)
            .status()
            .unwrap();
        assert!(status.success(), "portal Python script failed syntax check");
    }
}

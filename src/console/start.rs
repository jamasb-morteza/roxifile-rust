use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use laravel::console::{Choice, Console, command};
use laravel::process::{OutputKind, Process};
use tokio::sync::Notify;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Lite,
    Standard,
    Full,
    Production,
    Custom,
}

impl Preset {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lite" => Some(Self::Lite),
            "standard" => Some(Self::Standard),
            "full" => Some(Self::Full),
            "production" | "prod" => Some(Self::Production),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServiceKind {
    Web,
    Vite,
    Queue,
    Schedule,
    TelegramSupervise,
    TelegramSysMsg,
    MeshAgent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildQuality {
    Dev,
    DevOtel,
    Release,
    ReleaseAssets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformanceTier {
    Eco,
    Balanced,
    Turbo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkBindMode {
    Localhost,
    LanAll,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeshPowerMode {
    Desktop,
    LowPower,
}

#[derive(Clone, Debug)]
pub struct LaunchConfig {
    pub preset: Preset,
    pub services: Vec<ServiceKind>,
    pub build_quality: BuildQuality,
    pub performance: PerformanceTier,
    pub host: String,
    pub port: u16,
    pub run_migrations: bool,
    pub skip_build: bool,
    pub mesh_config_path: String,
    pub mesh_power: MeshPowerMode,
    pub mesh_enable_quic: bool,
    pub telegram_configured: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessSpec {
    pub name: &'static str,
    pub color_ansi: &'static str,
    pub program: String,
    pub args: Vec<String>,
    pub critical: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub cargo_features: Vec<&'static str>,
    pub release_profile: bool,
    pub build_mesh_agent: bool,
    pub mesh_enable_quic: bool,
    pub build_frontend_assets: bool,
    pub run_migrations: bool,
    pub app_binary: String,
    pub mesh_binary: String,
    pub processes: Vec<ProcessSpec>,
    pub warnings: Vec<String>,
}

fn preset_defaults(preset: Preset) -> (Vec<ServiceKind>, BuildQuality, PerformanceTier) {
    match preset {
        Preset::Lite => (
            vec![
                ServiceKind::Web,
                ServiceKind::Vite,
                ServiceKind::Queue,
                ServiceKind::Schedule,
            ],
            BuildQuality::Dev,
            PerformanceTier::Eco,
        ),
        Preset::Standard | Preset::Custom => (
            vec![
                ServiceKind::Web,
                ServiceKind::Vite,
                ServiceKind::Queue,
                ServiceKind::Schedule,
                ServiceKind::TelegramSupervise,
                ServiceKind::TelegramSysMsg,
            ],
            BuildQuality::Dev,
            PerformanceTier::Balanced,
        ),
        Preset::Full => (
            vec![
                ServiceKind::Web,
                ServiceKind::Queue,
                ServiceKind::Schedule,
                ServiceKind::TelegramSupervise,
                ServiceKind::TelegramSysMsg,
            ],
            BuildQuality::ReleaseAssets,
            PerformanceTier::Turbo,
        ),
        Preset::Production => (
            vec![
                ServiceKind::Web,
                ServiceKind::Queue,
                ServiceKind::Schedule,
                ServiceKind::TelegramSupervise,
                ServiceKind::TelegramSysMsg,
            ],
            BuildQuality::ReleaseAssets,
            PerformanceTier::Balanced,
        ),
    }
}

pub fn build_launch_plan(cfg: &LaunchConfig) -> LaunchPlan {
    let release_profile = matches!(cfg.build_quality, BuildQuality::Release | BuildQuality::ReleaseAssets);
    let target_dir = if release_profile {
        "target/release"
    } else {
        "target/debug"
    };
    let app_binary = format!("{target_dir}/roxifile-rust");
    let mesh_binary = format!("{target_dir}/roxifile-mesh-agent");

    let wants_tg_supervise = cfg.services.contains(&ServiceKind::TelegramSupervise);
    let wants_tg_sysmsg = cfg.services.contains(&ServiceKind::TelegramSysMsg);
    let wants_tg = wants_tg_supervise || wants_tg_sysmsg;
    let wants_mesh = cfg.services.contains(&ServiceKind::MeshAgent);

    let mut warnings = Vec::new();
    let tg_active = wants_tg && cfg.telegram_configured;
    if wants_tg && !cfg.telegram_configured {
        warnings.push("TELEGRAM_APP_ID is not configured (> 0); skipping Telegram MTProto workers.".to_owned());
    }

    let mut cargo_features = Vec::new();
    if tg_active {
        cargo_features.push("grammers-client");
    }
    if matches!(cfg.build_quality, BuildQuality::DevOtel) || cfg.preset == Preset::Full {
        cargo_features.push("opentelemetry");
    }

    let lan_exposed = !matches!(cfg.host.trim(), "127.0.0.1" | "localhost" | "::1" | "[::1]");
    let vite_active = cfg.services.contains(&ServiceKind::Vite) && !lan_exposed;
    if cfg.services.contains(&ServiceKind::Vite) && lan_exposed {
        warnings.push(
            "Vite HMR serves assets from localhost, which phones and other devices cannot reach; \
             using prebuilt frontend assets (npm run build) for LAN access."
                .to_owned(),
        );
    }
    let build_frontend_assets = matches!(cfg.build_quality, BuildQuality::ReleaseAssets) || !vite_active;

    let (queue_concurrency, queue_sleep, tg_workers, tg_width, tg_extras) = match cfg.performance {
        PerformanceTier::Eco => ("1", "5", "1", "2", false),
        PerformanceTier::Balanced => ("2", "2", "2", "4", true),
        PerformanceTier::Turbo => ("4", "1", "4", "8", true),
    };

    let mut processes = Vec::new();

    if cfg.services.contains(&ServiceKind::Web) {
        processes.push(ProcessSpec {
            name: "web",
            color_ansi: "\x1b[1;34m",
            program: app_binary.clone(),
            args: vec![
                "serve".to_owned(),
                "--host".to_owned(),
                cfg.host.clone(),
                "--port".to_owned(),
                cfg.port.to_string(),
            ],
            critical: true,
        });
    }

    if vite_active {
        processes.push(ProcessSpec {
            name: "vite",
            color_ansi: "\x1b[1;35m",
            program: "npm".to_owned(),
            args: vec!["run".to_owned(), "dev:vite".to_owned()],
            critical: false,
        });
    }

    if cfg.services.contains(&ServiceKind::Queue) {
        processes.push(ProcessSpec {
            name: "queue",
            color_ansi: "\x1b[1;32m",
            program: app_binary.clone(),
            args: vec![
                "queue:work".to_owned(),
                "--concurrency".to_owned(),
                queue_concurrency.to_owned(),
                "--sleep".to_owned(),
                queue_sleep.to_owned(),
            ],
            critical: false,
        });
    }

    if cfg.services.contains(&ServiceKind::Schedule) {
        processes.push(ProcessSpec {
            name: "schedule",
            color_ansi: "\x1b[1;33m",
            program: app_binary.clone(),
            args: vec!["schedule:work".to_owned()],
            critical: false,
        });
    }

    if wants_tg_supervise && tg_active {
        let mut args = vec![
            "telegram:supervise".to_owned(),
            "--confirm".to_owned(),
            "--workers".to_owned(),
            tg_workers.to_owned(),
            "--width".to_owned(),
            tg_width.to_owned(),
        ];
        if tg_extras {
            args.push("--download".to_owned());
            args.push("--adaptive".to_owned());
        }
        processes.push(ProcessSpec {
            name: "tg-sync",
            color_ansi: "\x1b[1;36m",
            program: app_binary.clone(),
            args,
            critical: false,
        });
    }

    if wants_tg_sysmsg && tg_active {
        processes.push(ProcessSpec {
            name: "tg-msg",
            color_ansi: "\x1b[1;96m",
            program: app_binary.clone(),
            args: vec!["telegram:system-messages-worker".to_owned()],
            critical: false,
        });
    }

    if wants_mesh {
        let power_arg = match cfg.mesh_power {
            MeshPowerMode::Desktop => "desktop",
            MeshPowerMode::LowPower => "low-power",
        };
        let mut args = vec![
            "serve".to_owned(),
            "--config".to_owned(),
            cfg.mesh_config_path.clone(),
            "--power".to_owned(),
            power_arg.to_owned(),
        ];
        if cfg.mesh_enable_quic {
            args.push("--enable-quic".to_owned());
        }
        processes.push(ProcessSpec {
            name: "mesh",
            color_ansi: "\x1b[1;92m",
            program: mesh_binary.clone(),
            args,
            critical: false,
        });
    }

    LaunchPlan {
        cargo_features,
        release_profile,
        build_mesh_agent: wants_mesh,
        mesh_enable_quic: cfg.mesh_enable_quic,
        build_frontend_assets,
        run_migrations: cfg.run_migrations,
        app_binary,
        mesh_binary,
        processes,
        warnings,
    }
}

/// Interactively configure and supervise the RoxiFile web server, queue, scheduler, Telegram, and Mesh workers.
#[command("roxifile:start", long_running)]
pub async fn start(
    /// Launch profile preset: lite, standard, full, production, or custom.
    #[arg(long)]
    preset: Option<String>,
    /// Override web server bind host (e.g. 127.0.0.1 or 0.0.0.0 for LAN/mobile).
    #[arg(long)]
    host: Option<String>,
    /// Override web server bind port.
    #[arg(long)]
    port: Option<u16>,
    /// Build and launch release binaries.
    #[arg(long)]
    release: bool,
    /// Resolve options, print the launch plan, and exit without starting processes.
    #[arg(long)]
    dry_run: bool,
    /// Reuse existing binaries in target/{debug,release} without running cargo build.
    #[arg(long)]
    skip_build: bool,
    /// Skip running database migrations before launching processes.
    #[arg(long)]
    no_migrate: bool,
    telegram: laravel::config::Section<crate::config::TelegramLogin>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let telegram_configured = telegram.api_id > 0;
    let mesh_config_exists = Path::new("./roxifile-agent.json").is_file();

    console.markup("<fg=black;bg=cyan> RoxiFile Launcher </> Interactive service & worker orchestrator");
    console.info(format!(
        "Environment check: TELEGRAM_APP_ID={} | Mesh config=./roxifile-agent.json ({})",
        if telegram_configured { "configured" } else { "unset" },
        if mesh_config_exists { "found" } else { "not found" },
    ));

    let chosen_preset = match preset.as_deref() {
        Some(raw) => match Preset::parse(raw) {
            Some(p) => p,
            None => {
                console.error(format!(
                    "Unknown preset `{raw}`. Use one of: lite, standard, full, production, custom."
                ));
                return Ok(2);
            }
        },
        None => {
            console
                .choice(
                    "Select RoxiFile launch profile",
                    [
                        Choice::new(Preset::Standard, "Standard Dev (Recommended)")
                            .hint("Web + Vite HMR + Queue(2) + Scheduler + Telegram workers (Balanced)"),
                        Choice::new(Preset::Lite, "Lite / Fast Startup")
                            .hint("Web + Vite HMR + Queue(1) + Scheduler (minimal footprint)"),
                        Choice::new(Preset::Full, "Full Performance (Release + OTel)")
                            .hint("Release binary + Prebuilt UI + Queue(4) + Telegram Turbo(4x8) + OpenTelemetry"),
                        Choice::new(Preset::Production, "Production-Local (Prebuilt Release)")
                            .hint("Release binary + Prebuilt UI (no Vite HMR) + Balanced workers"),
                        Choice::new(Preset::Custom, "Custom")
                            .hint("Choose every service, build quality, worker tier, bind address & Mesh agent"),
                    ],
                )
                .default(Preset::Standard)
                .await?
        }
    };

    let (default_services, default_quality, default_perf) = preset_defaults(chosen_preset);

    let (
        services,
        mut build_quality,
        performance,
        mut bind_host,
        mut bind_port,
        mesh_cfg,
        mesh_power,
        mesh_quic,
        migrate,
    ) = if chosen_preset == Preset::Custom {
        let mut service_choices = vec![
            Choice::new(ServiceKind::Web, "HTTP Web Server (serve)"),
            Choice::new(ServiceKind::Vite, "Vite Frontend HMR (npm run dev:vite)"),
            Choice::new(ServiceKind::Queue, "Background Job Queue (queue:work)"),
            Choice::new(ServiceKind::Schedule, "Minute Task Scheduler (schedule:work)"),
            Choice::new(ServiceKind::TelegramSupervise, "Telegram Upload/Download Supervisor"),
            Choice::new(ServiceKind::TelegramSysMsg, "Telegram System Messages Worker"),
            Choice::new(ServiceKind::MeshAgent, "Local RoxiFile Storage Mesh Agent"),
        ];
        if !telegram_configured {
            service_choices[4] = Choice::new(
                ServiceKind::TelegramSupervise,
                "Telegram Upload/Download Supervisor (requires TELEGRAM_APP_ID)",
            );
            service_choices[5] = Choice::new(
                ServiceKind::TelegramSysMsg,
                "Telegram System Messages Worker (requires TELEGRAM_APP_ID)",
            );
        }

        let selected_services = console
            .multiselect("Which services should run?", service_choices)
            .default(default_services)
            .required(true)
            .await?;

        let quality = console
            .choice(
                "Build & frontend asset quality",
                [
                    Choice::new(BuildQuality::Dev, "Debug + Live Vite Dev").hint("Fast incremental compile"),
                    Choice::new(BuildQuality::DevOtel, "Debug + OpenTelemetry").hint("Includes opentelemetry feature"),
                    Choice::new(BuildQuality::Release, "Optimized Release binary").hint("cargo build --release"),
                    Choice::new(BuildQuality::ReleaseAssets, "Optimized Release + Prebuilt UI assets")
                        .hint("cargo build --release + npm run build"),
                ],
            )
            .default(BuildQuality::Dev)
            .await?;

        let needs_workers = selected_services.iter().any(|s| {
            matches!(
                s,
                ServiceKind::Queue | ServiceKind::TelegramSupervise | ServiceKind::TelegramSysMsg
            )
        });
        let perf = if needs_workers {
            console
                .choice(
                    "Worker concurrency & transfer throughput tier",
                    [
                        Choice::new(PerformanceTier::Eco, "Eco (Low memory/CPU)")
                            .hint("queue concurrency 1 (5s poll), Telegram 1x2"),
                        Choice::new(PerformanceTier::Balanced, "Balanced (Recommended)")
                            .hint("queue concurrency 2 (2s poll), Telegram 2x4 + download + adaptive"),
                        Choice::new(PerformanceTier::Turbo, "Turbo (High throughput)")
                            .hint("queue concurrency 4 (1s poll), Telegram 4x8 + download + adaptive"),
                    ],
                )
                .default(PerformanceTier::Balanced)
                .await?
        } else {
            PerformanceTier::Balanced
        };

        let (chosen_host, chosen_port) =
            if selected_services.contains(&ServiceKind::Web) && (host.is_none() || port.is_none()) {
                let mode = console
                    .choice(
                        "Web server network access",
                        [
                            Choice::new(NetworkBindMode::Localhost, "Localhost only (127.0.0.1)")
                                .hint("Only accessible on this machine"),
                            Choice::new(NetworkBindMode::LanAll, "LAN & Mobile accessible (0.0.0.0)")
                                .hint("Accessible from connected Android/LAN devices on the same network"),
                            Choice::new(NetworkBindMode::Custom, "Custom host and port")
                                .hint("Enter a specific bind address and port"),
                        ],
                    )
                    .default(NetworkBindMode::Localhost)
                    .await?;

                match mode {
                    NetworkBindMode::Localhost => ("127.0.0.1".to_owned(), 8000),
                    NetworkBindMode::LanAll => ("0.0.0.0".to_owned(), 8000),
                    NetworkBindMode::Custom => {
                        let h = console
                            .ask("Bind host IP/interface")
                            .default("127.0.0.1")
                            .required(true)
                            .await?;
                        let p_str = console
                            .ask("Bind port (1-65535)")
                            .default("8000")
                            .validate(|raw: &String| match raw.trim().parse::<u16>() {
                                Ok(v) if v > 0 => Ok(()),
                                _ => Err("Enter a port number between 1 and 65535."),
                            })
                            .await?;
                        let p = p_str.trim().parse::<u16>().unwrap_or(8000);
                        (h.trim().to_owned(), p)
                    }
                }
            } else {
                ("127.0.0.1".to_owned(), 8000)
            };

        let (mesh_cfg, mesh_power, mesh_quic) = if selected_services.contains(&ServiceKind::MeshAgent) {
            let path = console
                .ask("Mesh agent JSON config path")
                .default("./roxifile-agent.json")
                .required(true)
                .await?;
            let power = console
                .choice(
                    "Mesh agent power profile",
                    [
                        Choice::new(MeshPowerMode::Desktop, "Desktop / Always-on"),
                        Choice::new(MeshPowerMode::LowPower, "Low-Power / Battery-friendly"),
                    ],
                )
                .default(MeshPowerMode::Desktop)
                .await?;
            let quic = console
                .confirm("Enable experimental Iroh QUIC transport on Mesh agent?")
                .default(false)
                .await?;
            (path, power, quic)
        } else {
            ("./roxifile-agent.json".to_owned(), MeshPowerMode::Desktop, false)
        };

        let run_mig = if no_migrate {
            false
        } else {
            console
                .confirm("Run pending database migrations before starting?")
                .default(true)
                .await?
        };

        (
            selected_services,
            quality,
            perf,
            chosen_host,
            chosen_port,
            mesh_cfg,
            mesh_power,
            mesh_quic,
            run_mig,
        )
    } else {
        let (chosen_host, chosen_port) = if default_services.contains(&ServiceKind::Web) && host.is_none() {
            let mode = console
                .choice(
                    "Web server network access",
                    [
                        Choice::new(NetworkBindMode::Localhost, "Localhost only (127.0.0.1)").hint("This machine only"),
                        Choice::new(NetworkBindMode::LanAll, "LAN & Mobile accessible (0.0.0.0)")
                            .hint("Connect your mobile phone on LAN"),
                    ],
                )
                .default(NetworkBindMode::Localhost)
                .await?;
            match mode {
                NetworkBindMode::LanAll => ("0.0.0.0".to_owned(), 8000),
                _ => ("127.0.0.1".to_owned(), 8000),
            }
        } else {
            ("127.0.0.1".to_owned(), 8000)
        };

        (
            default_services,
            default_quality,
            default_perf,
            chosen_host,
            chosen_port,
            "./roxifile-agent.json".to_owned(),
            MeshPowerMode::Desktop,
            false,
            !no_migrate,
        )
    };

    if release && build_quality != BuildQuality::ReleaseAssets {
        build_quality = BuildQuality::Release;
    }
    if let Some(h) = host {
        let trimmed = h.trim();
        if !trimmed.is_empty() {
            bind_host = trimmed.to_owned();
        }
    }
    if let Some(p) = port
        && p > 0
    {
        bind_port = p;
    }

    let cfg = LaunchConfig {
        preset: chosen_preset,
        services,
        build_quality,
        performance,
        host: bind_host.clone(),
        port: bind_port,
        run_migrations: migrate,
        skip_build,
        mesh_config_path: mesh_cfg,
        mesh_power,
        mesh_enable_quic: mesh_quic,
        telegram_configured,
    };
    let plan = build_launch_plan(&cfg);

    for warning in &plan.warnings {
        console.warn(warning);
    }

    if plan.processes.is_empty() {
        console.error("No runnable services remain after environment checks.");
        return Ok(1);
    }

    let features_label = if plan.cargo_features.is_empty() {
        "default".to_owned()
    } else {
        plan.cargo_features.join(",")
    };
    let profile_label = if plan.release_profile { "release" } else { "debug" };

    console.new_line();
    console.info(format!(
        "Build profile: {profile_label} | Features: {features_label} | Frontend build: {} | Migrations: {}",
        if plan.build_frontend_assets { "yes" } else { "no" },
        if plan.run_migrations { "yes" } else { "skip" },
    ));
    if cfg.services.contains(&ServiceKind::Web) {
        console.info(format!("Web URL: http://{bind_host}:{bind_port}"));
    }

    let rows: Vec<[String; 3]> = plan
        .processes
        .iter()
        .map(|spec| {
            let role = if spec.critical {
                "critical (foreground)".to_owned()
            } else {
                "supervised worker".to_owned()
            };
            [
                spec.name.to_owned(),
                format!("{} {}", spec.program, spec.args.join(" ")),
                role,
            ]
        })
        .collect();
    console.table(["Service", "Command", "Role"], rows);

    if dry_run {
        console.success("Dry run complete. No processes were started.");
        return Ok(0);
    }

    if !console
        .confirm("Start all selected RoxiFile services now?")
        .default(true)
        .await?
    {
        console.info("Launch cancelled.");
        return Ok(0);
    }

    execute_launch_plan(&cfg, &plan, console).await
}

async fn run_preflight(program: &str, args: &[&str], label: &str, console: &mut Console) -> laravel::Result<bool> {
    console.step(label);
    let command = std::iter::once(program).chain(args.iter().copied());
    let result = Process::new(command)
        .forever()
        .quietly()
        .on_output(|output| match output.kind() {
            OutputKind::Stdout => {
                let mut stdout = io::stdout().lock();
                let _ = stdout.write_all(output.bytes());
                let _ = stdout.flush();
            }
            OutputKind::Stderr => {
                let mut stderr = io::stderr().lock();
                let _ = stderr.write_all(output.bytes());
                let _ = stderr.flush();
            }
        })
        .run()
        .await
        .map_err(|err| laravel::abort_with(500, format!("Failed to launch `{program}`: {err}")))?;
    if !result.successful() {
        let code = result
            .exit_code()
            .map_or_else(|| "signal".to_owned(), |code| format!("exit code {code}"));
        console.error(format!("Step failed ({label}) with {code}."));
        return Ok(false);
    }
    Ok(true)
}

fn remove_stale_vite_hot_file(path: &Path) -> io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

async fn execute_launch_plan(cfg: &LaunchConfig, plan: &LaunchPlan, console: &mut Console) -> laravel::Result<u8> {
    if !cfg.skip_build {
        let mut cargo_args: Vec<&str> = vec!["build"];
        if plan.release_profile {
            cargo_args.push("--release");
        }
        let joined_features = plan.cargo_features.join(",");
        if !joined_features.is_empty() {
            cargo_args.push("--features");
            cargo_args.push(&joined_features);
        }
        if !run_preflight("cargo", &cargo_args, "Building RoxiFile Rust binary...", console).await? {
            return Ok(1);
        }

        if plan.build_mesh_agent {
            let mut mesh_args: Vec<&str> = vec!["build"];
            if plan.release_profile {
                mesh_args.push("--release");
            }
            mesh_args.extend(["-p", "roxifile-mesh-agent"]);
            if plan.mesh_enable_quic {
                mesh_args.extend(["--features", "iroh-transport"]);
            }
            if !run_preflight("cargo", &mesh_args, "Building RoxiFile Mesh agent...", console).await? {
                return Ok(1);
            }
        }
    }

    if plan.build_frontend_assets
        && !cfg.skip_build
        && !run_preflight("npm", &["run", "build"], "Building frontend assets (Vite)...", console).await?
    {
        return Ok(1);
    }

    let starts_web_without_vite =
        cfg.services.contains(&ServiceKind::Web) && !plan.processes.iter().any(|p| p.name == "vite");
    if starts_web_without_vite {
        match remove_stale_vite_hot_file(Path::new("public/hot")) {
            Ok(true) => console.info("Removed stale public/hot so the web server serves built assets."),
            Ok(false) => {}
            Err(err) => console.warn(format!("Could not remove stale public/hot: {err}")),
        }
    }

    if plan.run_migrations
        && !run_preflight(
            &plan.app_binary,
            &["migrate"],
            "Applying pending database migrations...",
            console,
        )
        .await?
    {
        return Ok(1);
    }

    console.success("Pre-flight checks complete. Press Ctrl+C to stop all processes cleanly.");

    let shutdown = console.trap_shutdown()?;
    let stop_all = Arc::new(AtomicBool::new(false));
    let critical_failed = Arc::new(AtomicBool::new(false));
    let notify_stop = Arc::new(Notify::new());

    let mut handles = Vec::with_capacity(plan.processes.len());
    for spec in plan.processes.clone() {
        let sh = shutdown.clone();
        let stop_flag = Arc::clone(&stop_all);
        let crit_flag = Arc::clone(&critical_failed);
        let notify = Arc::clone(&notify_stop);

        handles.push(laravel::task::spawn(async move {
            supervise_child(spec, sh, stop_flag, crit_flag, notify).await;
        }));
    }

    for handle in handles {
        let _ = handle.await;
    }

    if critical_failed.load(Ordering::Relaxed) {
        console.error("A critical RoxiFile service exited unexpectedly; remaining services were stopped.");
        return Ok(1);
    }

    console.success("All RoxiFile services stopped cleanly.");
    Ok(0)
}

fn emit_prefixed(name: &str, color: &str, stream_tag: &str, line: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{color}[{name}{stream_tag}]\x1b[0m {line}");
}

fn emit_chunk_lines(name: &str, color: &str, stream_tag: &str, buffer: &mut String, chunk: &str) {
    buffer.push_str(chunk);
    while let Some(newline) = buffer.find('\n') {
        let line = buffer[..newline].trim_end_matches('\r');
        emit_prefixed(name, color, stream_tag, line);
        buffer.drain(..=newline);
    }
}

fn flush_partial_line(name: &str, color: &str, stream_tag: &str, buffer: &mut String) {
    let line = buffer.trim_end_matches('\r');
    if !line.is_empty() {
        emit_prefixed(name, color, stream_tag, line);
    }
    buffer.clear();
}

async fn supervise_child(
    spec: ProcessSpec,
    shutdown: laravel::console::Shutdown,
    stop_all: Arc<AtomicBool>,
    critical_failed: Arc<AtomicBool>,
    notify_stop: Arc<Notify>,
) {
    let mut restarts = 0u32;

    loop {
        if shutdown.is_requested() || stop_all.load(Ordering::Relaxed) {
            break;
        }

        let command = std::iter::once(spec.program.as_str()).chain(spec.args.iter().map(String::as_str));
        let mut child = match Process::new(command).forever().quietly().start() {
            Ok(c) => c,
            Err(err) => {
                emit_prefixed(spec.name, spec.color_ansi, "!err", &format!("failed to start: {err}"));
                if spec.critical {
                    critical_failed.store(true, Ordering::Relaxed);
                    stop_all.store(true, Ordering::Relaxed);
                    notify_stop.notify_waiters();
                }
                break;
            }
        };

        let mut chunks = child.chunks();
        let mut stdout_buf = String::new();
        let mut stderr_buf = String::new();

        let stopped_by_signal = loop {
            tokio::select! {
                chunk = chunks.next() => match chunk {
                    Some(output) => {
                        let (buf, tag) = match output.kind() {
                            OutputKind::Stdout => (&mut stdout_buf, ""),
                            OutputKind::Stderr => (&mut stderr_buf, ":err"),
                        };
                        emit_chunk_lines(spec.name, spec.color_ansi, tag, buf, &output.text());
                    }
                    None => break false,
                },
                _ = shutdown.wait() => break true,
                _ = notify_stop.notified() => break true,
            }
        };

        flush_partial_line(spec.name, spec.color_ansi, "", &mut stdout_buf);
        flush_partial_line(spec.name, spec.color_ansi, ":err", &mut stderr_buf);

        if stopped_by_signal {
            let _ = child.stop(Duration::from_secs(5)).await;
            break;
        }

        let status = child.wait().await;

        if shutdown.is_requested() || stop_all.load(Ordering::Relaxed) {
            break;
        }

        match status {
            Ok(res) if res.successful() => {
                emit_prefixed(spec.name, spec.color_ansi, "", "exited cleanly (status 0).");
                break;
            }
            Ok(res) => {
                let detail = res
                    .exit_code()
                    .map_or_else(|| "signal".to_owned(), |code| format!("code {code}"));
                emit_prefixed(spec.name, spec.color_ansi, "!exit", &format!("exited with {detail}"));
            }
            Err(err) => {
                emit_prefixed(spec.name, spec.color_ansi, "!err", &format!("wait error: {err}"));
            }
        }

        if spec.critical {
            critical_failed.store(true, Ordering::Relaxed);
            stop_all.store(true, Ordering::Relaxed);
            notify_stop.notify_waiters();
            break;
        }

        restarts += 1;
        if restarts > 5 {
            emit_prefixed(
                spec.name,
                spec.color_ansi,
                "!halt",
                "reached maximum 5 automatic restarts; keeping worker stopped.",
            );
            break;
        }

        let backoff = Duration::from_secs(u64::from(restarts) * 2);
        emit_prefixed(
            spec.name,
            spec.color_ansi,
            "",
            &format!("restarting in {}s (attempt {restarts}/5)...", backoff.as_secs()),
        );
        tokio::select! {
            _ = laravel::task::sleep(backoff) => {}
            _ = shutdown.wait() => break,
            _ = notify_stop.notified() => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lite_preset_skips_telegram_and_uses_eco_concurrency() {
        let (services, quality, perf) = preset_defaults(Preset::Lite);
        let plan = build_launch_plan(&LaunchConfig {
            preset: Preset::Lite,
            services,
            build_quality: quality,
            performance: perf,
            host: "127.0.0.1".to_owned(),
            port: 8000,
            run_migrations: true,
            skip_build: false,
            mesh_config_path: "./roxifile-agent.json".to_owned(),
            mesh_power: MeshPowerMode::Desktop,
            mesh_enable_quic: false,
            telegram_configured: true,
        });

        assert!(!plan.release_profile);
        assert!(plan.cargo_features.is_empty());
        assert_eq!(plan.app_binary, "target/debug/roxifile-rust");
        let names: Vec<&str> = plan.processes.iter().map(|p| p.name).collect();
        assert_eq!(names, vec!["web", "vite", "queue", "schedule"]);
        let queue = plan.processes.iter().find(|p| p.name == "queue").unwrap();
        assert!(queue.args.windows(2).any(|w| w == ["--concurrency", "1"]));
    }

    #[test]
    fn standard_preset_warns_and_skips_telegram_when_app_id_missing() {
        let (services, quality, perf) = preset_defaults(Preset::Standard);
        let plan = build_launch_plan(&LaunchConfig {
            preset: Preset::Standard,
            services,
            build_quality: quality,
            performance: perf,
            host: "0.0.0.0".to_owned(),
            port: 8000,
            run_migrations: true,
            skip_build: false,
            mesh_config_path: "./roxifile-agent.json".to_owned(),
            mesh_power: MeshPowerMode::Desktop,
            mesh_enable_quic: false,
            telegram_configured: false,
        });

        assert_eq!(plan.warnings.len(), 2);
        assert!(plan.cargo_features.is_empty());
        assert!(plan.build_frontend_assets);
        let names: Vec<&str> = plan.processes.iter().map(|p| p.name).collect();
        assert_eq!(names, vec!["web", "queue", "schedule"]);
    }

    #[test]
    fn full_preset_enables_release_otel_grammers_and_turbo_workers() {
        let (services, quality, perf) = preset_defaults(Preset::Full);
        let plan = build_launch_plan(&LaunchConfig {
            preset: Preset::Full,
            services,
            build_quality: quality,
            performance: perf,
            host: "127.0.0.1".to_owned(),
            port: 9000,
            run_migrations: true,
            skip_build: false,
            mesh_config_path: "./roxifile-agent.json".to_owned(),
            mesh_power: MeshPowerMode::Desktop,
            mesh_enable_quic: false,
            telegram_configured: true,
        });

        assert!(plan.release_profile);
        assert!(plan.build_frontend_assets);
        assert_eq!(plan.app_binary, "target/release/roxifile-rust");
        assert_eq!(plan.cargo_features, vec!["grammers-client", "opentelemetry"]);
        let tg = plan.processes.iter().find(|p| p.name == "tg-sync").unwrap();
        assert!(tg.args.windows(2).any(|w| w == ["--workers", "4"]));
        assert!(tg.args.windows(2).any(|w| w == ["--width", "8"]));
        assert!(tg.args.iter().any(|a| a == "--adaptive"));
    }

    #[test]
    fn mesh_agent_custom_config_builds_agent_binary_with_quic_flag() {
        let plan = build_launch_plan(&LaunchConfig {
            preset: Preset::Custom,
            services: vec![ServiceKind::Web, ServiceKind::MeshAgent],
            build_quality: BuildQuality::Dev,
            performance: PerformanceTier::Balanced,
            host: "0.0.0.0".to_owned(),
            port: 8000,
            run_migrations: false,
            skip_build: false,
            mesh_config_path: "./phone-agent.json".to_owned(),
            mesh_power: MeshPowerMode::LowPower,
            mesh_enable_quic: true,
            telegram_configured: false,
        });

        assert!(plan.build_mesh_agent);
        assert!(plan.mesh_enable_quic);
        let mesh = plan.processes.iter().find(|p| p.name == "mesh").unwrap();
        assert_eq!(mesh.program, "target/debug/roxifile-mesh-agent");
        assert!(mesh.args.windows(2).any(|w| w == ["--power", "low-power"]));
        assert!(mesh.args.iter().any(|a| a == "--enable-quic"));
    }

    #[test]
    fn remove_stale_vite_hot_file_handles_existing_and_missing_files() {
        let dir = std::env::temp_dir().join(format!("roxifile-hot-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hot = dir.join("hot");

        assert!(!remove_stale_vite_hot_file(&hot).unwrap());

        std::fs::write(&hot, "http://localhost:5173").unwrap();
        assert!(remove_stale_vite_hot_file(&hot).unwrap());
        assert!(!hot.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

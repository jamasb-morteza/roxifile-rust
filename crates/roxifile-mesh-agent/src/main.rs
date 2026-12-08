mod webrtc_responder;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand, ValueEnum};
use roxifile_mesh_core::client::{
    HeartbeatRequest, MeshControlClient, PairRequest, PendingTransfer, RootCapacityReport, TransferProgressUpdate,
};
use roxifile_mesh_core::confined_fs::{ConfinedRoot, RootRegistry};
use roxifile_mesh_core::lan_discovery::detect_lan_ip_hint;
use roxifile_mesh_core::power::{DevicePowerState, PowerPolicy, PowerProfile};
use roxifile_mesh_core::protocol::{ActiveTickets, LanSendRequest, send_file_over_lan, start_lan_receiver};
use serde::{Deserialize, Serialize};
use webrtc_responder::WebRtcResponder;

#[derive(Parser)]
#[command(
    name = "roxifile-mesh-agent",
    version,
    about = "Zero-server-bandwidth storage mesh agent for RoxiFile (Linux / Desktop / NAS)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Exchange a one-time pairing code (`rxp_...`) for an encrypted device bearer token (`rxm_...`).
    Pair {
        #[arg(long, env = "ROXIFILE_SERVER_URL")]
        server: String,
        #[arg(long)]
        code: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = "./roxifile-agent.json")]
        config: PathBuf,
    },
    /// Run the mesh receiver & adaptive heartbeat/transfer worker without central payload proxying.
    Serve {
        #[arg(long, default_value = "./roxifile-agent.json")]
        config: PathBuf,
        #[arg(long = "root", value_name = "ROOT_ID=DIR")]
        roots: Vec<String>,
        #[arg(long, default_value = "0.0.0.0:0")]
        listen: SocketAddr,
        #[arg(long, value_enum, default_value_t = CliPowerProfile::Desktop)]
        power: CliPowerProfile,
        /// Execute a single heartbeat + transfer poll cycle and exit (useful for smoke tests).
        #[arg(long)]
        once: bool,
    },
}

#[derive(Copy, Clone, ValueEnum)]
enum CliPowerProfile {
    Desktop,
    LowPower,
}

impl From<CliPowerProfile> for PowerProfile {
    fn from(value: CliPowerProfile) -> Self {
        match value {
            CliPowerProfile::Desktop => PowerProfile::Desktop,
            CliPowerProfile::LowPower => PowerProfile::AndroidLowPower,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AgentConfig {
    server_url: String,
    device_id: String,
    device_name: String,
    auth_token: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Pair {
            server,
            code,
            name,
            config,
        } => {
            let client = MeshControlClient::new(&server)?;
            let paired = client
                .pair(&PairRequest {
                    pairing_code: code,
                    device_name: name,
                    agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                    iroh_node_id: None,
                    public_key_spki: None,
                })
                .await?;
            let cfg = AgentConfig {
                server_url: server.trim_end_matches('/').to_owned(),
                device_id: paired.device.id.clone(),
                device_name: paired.device.name.clone(),
                auth_token: paired.auth_token,
            };
            save_agent_config(&config, &cfg)?;
            println!(
                "Paired device #{} ({}) -> saved credentials to {}",
                cfg.device_id,
                cfg.device_name,
                config.display()
            );
        }
        Commands::Serve {
            config,
            roots,
            listen,
            power,
            once,
        } => {
            let cfg = load_agent_config(&config)?;
            let client = MeshControlClient::new(&cfg.server_url)?;
            let root_registry = RootRegistry::new();
            let mut root_paths = Vec::new();
            for spec in &roots {
                let (root_id, path) = parse_root_spec(spec)?;
                let confined = ConfinedRoot::open(root_id, &path)?;
                root_registry.register(confined).await;
                root_paths.push((root_id, path));
            }

            let active_tickets = ActiveTickets::new();
            let mut receiver = start_lan_receiver(listen, root_registry.clone(), active_tickets.clone()).await?;
            let advertised_ip = if receiver.local_addr.ip().is_unspecified() {
                detect_lan_ip_hint()
            } else {
                receiver.local_addr.ip()
            };
            let advertised_addr = SocketAddr::new(advertised_ip, receiver.local_addr.port()).to_string();
            let policy = PowerPolicy::for_profile(power.into());
            let webrtc = WebRtcResponder::new(root_registry.clone());
            let ctx = AgentContext {
                client: &client,
                cfg: &cfg,
                root_registry: &root_registry,
                active_tickets: &active_tickets,
                webrtc: &webrtc,
                root_paths: &root_paths,
                advertised_addr: &advertised_addr,
                policy,
            };

            println!(
                "RoxiFile Mesh Agent listening on {} (advertised LAN: {})",
                receiver.local_addr, advertised_addr
            );

            loop {
                run_control_cycle(&ctx).await;

                if once {
                    break;
                }

                let sleep_for = policy.next_poll_interval(DevicePowerState::default());
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => break,
                    _ = tokio::time::sleep(sleep_for) => {}
                }
            }

            receiver.shutdown();
        }
    }
    Ok(())
}

struct AgentContext<'a> {
    client: &'a MeshControlClient,
    cfg: &'a AgentConfig,
    root_registry: &'a RootRegistry,
    active_tickets: &'a ActiveTickets,
    webrtc: &'a WebRtcResponder,
    root_paths: &'a [(i64, PathBuf)],
    advertised_addr: &'a str,
    policy: PowerPolicy,
}

async fn run_control_cycle(ctx: &AgentContext<'_>) {
    let root_reports = build_root_reports(ctx.root_paths);
    if let Err(err) = ctx
        .client
        .heartbeat(
            &ctx.cfg.auth_token,
            &HeartbeatRequest {
                connection_type: "lan".to_owned(),
                agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                iroh_node_id: None,
                relay_url: None,
                lan_addrs: vec![ctx.advertised_addr.to_owned()],
                roots: root_reports,
            },
        )
        .await
    {
        eprintln!("heartbeat failed: {err}");
        return;
    }

    let pending = match ctx.client.pending_transfers(&ctx.cfg.auth_token).await {
        Ok(list) => list,
        Err(err) => {
            eprintln!("pending transfer poll failed: {err}");
            return;
        }
    };

    // Keep one-time tickets current for incoming destination transfers on this agent.
    let dest_tickets = pending
        .iter()
        .filter(|t| t.role == "dest")
        .filter_map(|t| t.id.parse::<i64>().ok().map(|id| (id, t.transfer_ticket.clone())));
    ctx.active_tickets.replace_all(dest_tickets).await;

    if let Ok(manifest) = ctx.client.manifest(&ctx.cfg.auth_token).await {
        ctx.webrtc.refresh_grants(&manifest.roots).await;
    }

    if let Ok(signals) = ctx.client.poll_signals(&ctx.cfg.auth_token).await {
        for sig in &signals {
            ctx.webrtc.handle_signal(ctx.client, &ctx.cfg.auth_token, sig).await;
        }
    }

    for job in pending.into_iter().filter(|t| t.role == "source") {
        if let Err(err) = ctx.policy.check_transfer_allowed(DevicePowerState::default()) {
            eprintln!("skipping transfer #{} due to power policy: {err}", job.id);
            continue;
        }
        execute_source_transfer(ctx.client, ctx.cfg, ctx.root_registry, &job).await;
    }
}

async fn execute_source_transfer(
    client: &MeshControlClient,
    cfg: &AgentConfig,
    root_registry: &RootRegistry,
    job: &PendingTransfer,
) {
    let Ok(transfer_id) = job.id.parse::<i64>() else {
        return;
    };
    let Ok(source_root_id) = job.source_root_id.parse::<i64>() else {
        return;
    };
    let Ok(dest_root_id) = job.dest_root_id.parse::<i64>() else {
        return;
    };

    let Ok(source_root) = root_registry.get(source_root_id).await else {
        let _ = client
            .report_transfer_progress(
                &cfg.auth_token,
                transfer_id,
                &TransferProgressUpdate {
                    status: "failed".to_owned(),
                    transport_mode: Some("lan_direct".to_owned()),
                    transferred_bytes: 0,
                    size_bytes: None,
                    verified_sha256: None,
                    error_message: Some("Source root not mounted in local agent.".to_owned()),
                },
            )
            .await;
        return;
    };

    let Some(peer_addr) = job.peer_lan_addrs.iter().find_map(|raw| raw.parse::<SocketAddr>().ok()) else {
        return;
    };

    let _ = client
        .report_transfer_progress(
            &cfg.auth_token,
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

    match send_file_over_lan(LanSendRequest {
        peer_addr,
        transfer_id,
        ticket_secret: &job.transfer_ticket,
        source_root: &source_root,
        source_rel_path: &job.source_path,
        dest_root_id,
        dest_rel_path: &job.dest_path,
        expected_sha256: job.expected_sha256.as_deref(),
    })
    .await
    {
        Ok(outcome) => {
            let bytes = i64::try_from(outcome.bytes_transferred).unwrap_or(i64::MAX);
            let _ = client
                .report_transfer_progress(
                    &cfg.auth_token,
                    transfer_id,
                    &TransferProgressUpdate {
                        status: "completed".to_owned(),
                        transport_mode: Some("lan_direct".to_owned()),
                        transferred_bytes: bytes,
                        size_bytes: Some(bytes),
                        verified_sha256: Some(outcome.verified_sha256),
                        error_message: None,
                    },
                )
                .await;
        }
        Err(err) => {
            let _ = client
                .report_transfer_progress(
                    &cfg.auth_token,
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
        }
    }
}

fn parse_root_spec(spec: &str) -> Result<(i64, PathBuf), String> {
    let Some((id_str, dir_str)) = spec.split_once('=') else {
        return Err(format!("invalid --root spec '{spec}', expected ROOT_ID=DIR"));
    };
    let root_id: i64 = id_str
        .trim()
        .parse()
        .map_err(|_| format!("invalid root id in '{spec}'"))?;
    if root_id <= 0 {
        return Err("root id must be positive".to_owned());
    }
    Ok((root_id, PathBuf::from(dir_str.trim())))
}

fn build_root_reports(root_paths: &[(i64, PathBuf)]) -> Vec<RootCapacityReport> {
    root_paths
        .iter()
        .map(|(root_id, path)| RootCapacityReport {
            root_id: *root_id,
            mount_identity: None,
            total_bytes: None,
            free_bytes: None,
            available: path.is_dir(),
        })
        .collect()
}

fn save_agent_config(path: &Path, cfg: &AgentConfig) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(cfg)?;
    std::fs::write(path, json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn load_agent_config(path: &Path) -> std::io::Result<AgentConfig> {
    let raw = std::fs::read(path)?;
    Ok(serde_json::from_slice(&raw)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_root_spec_and_persists_config() {
        let (id, p) = parse_root_spec("12=/tmp/shared").unwrap();
        assert_eq!(id, 12);
        assert_eq!(p, PathBuf::from("/tmp/shared"));
        assert!(parse_root_spec("bad").is_err());

        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("agent.json");
        let cfg = AgentConfig {
            server_url: "http://127.0.0.1:8000".to_owned(),
            device_id: "5".to_owned(),
            device_name: "Linux Box".to_owned(),
            auth_token: "rxm_test".to_owned(),
        };
        save_agent_config(&cfg_path, &cfg).unwrap();
        let loaded = load_agent_config(&cfg_path).unwrap();
        assert_eq!(loaded.auth_token, "rxm_test");
    }
}

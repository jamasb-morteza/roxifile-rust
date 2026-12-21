#[cfg(all(feature = "iroh-transport", target_os = "linux"))]
mod quic_transport;
#[cfg(target_os = "linux")]
mod root_lifecycle;
#[cfg(target_os = "linux")]
mod telegram_transfer;
mod webrtc_responder;
#[cfg(all(feature = "iroh-transport", target_os = "linux"))]
use quic_transport::{QuicTransport, RelaySettings, scoped_ticket};

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand, ValueEnum};
use roxifile_mesh_core::client::{
    HeartbeatRequest, MeshControlClient, PairRequest, PendingTransfer, RootCapacityReport, TransferProgressUpdate,
};
#[cfg(not(target_os = "linux"))]
use roxifile_mesh_core::confined_fs::ConfinedRoot;
use roxifile_mesh_core::confined_fs::RootRegistry;
use roxifile_mesh_core::lan_discovery::detect_lan_ip_hint;
use roxifile_mesh_core::lan_identity::LanIdentity;
use roxifile_mesh_core::power::{DevicePowerState, PowerPolicy, PowerProfile};
use roxifile_mesh_core::protocol::send_file_over_authenticated_lan;
#[cfg(not(target_os = "linux"))]
use roxifile_mesh_core::protocol::start_lan_receiver;
use roxifile_mesh_core::protocol::{ActiveTickets, LanSendRequest, send_file_over_lan};
#[cfg(target_os = "linux")]
use roxifile_mesh_core::protocol::{PublicationControl, ScopedTransferTicket, start_authenticated_lan_receiver};
use serde::{Deserialize, Serialize};
use webrtc_responder::WebRtcResponder;

#[derive(Parser)]
#[command(
    name = "roxifile-mesh-agent",
    version,
    about = "RoxiFile storage agent for peer transfers and Telegram copies"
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
    /// Run the peer receiver, heartbeat and transfer worker. Telegram copies use server bandwidth.
    Serve {
        #[arg(long, default_value = "./roxifile-agent.json")]
        config: PathBuf,
        #[arg(long = "root", value_name = "ROOT_ID=DIR")]
        roots: Vec<String>,
        #[arg(long, default_value = "0.0.0.0:0")]
        listen: SocketAddr,
        #[arg(long, value_enum, default_value_t = CliPowerProfile::Desktop)]
        power: CliPowerProfile,
        /// Enable the experimental direct Iroh QUIC data plane on the same TCP/UDP port.
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long)]
        enable_quic: bool,
        /// Scoped QUIC application payload rate per direction (MiB/s; 0 = unlimited).
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long, default_value_t = 8)]
        mesh_rate_mib: u32,
        /// Free filesystem capacity to preserve on the receiving volume (MiB).
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long, default_value_t = 64)]
        mesh_min_free_mib: u32,
        /// Explicit self-hosted relay origin; no public relay is configured by default.
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long, requires = "enable_quic")]
        quic_relay_url: Option<String>,
        /// Trust only the specified relay CA PEM bundle.
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long, requires = "quic_relay_url")]
        quic_relay_ca: Option<PathBuf>,
        /// UDP port for QUIC address discovery on the configured relay.
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long, requires = "quic_relay_url")]
        quic_qad_port: Option<u16>,
        /// Disable direct UDP for restricted networks and deterministic relay QA.
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        #[arg(long, requires = "quic_relay_url")]
        quic_relay_only: bool,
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
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            enable_quic,
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            mesh_rate_mib,
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            mesh_min_free_mib,
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            quic_relay_url,
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            quic_relay_ca,
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            quic_qad_port,
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            quic_relay_only,
            once,
        } => {
            let cfg = load_agent_config(&config)?;
            #[cfg(target_os = "linux")]
            let client = MeshControlClient::new_with_process_session(&cfg.server_url)?;
            #[cfg(not(target_os = "linux"))]
            let client = MeshControlClient::new(&cfg.server_url)?;
            let root_registry = RootRegistry::new();
            let mut root_paths = Vec::new();
            for spec in &roots {
                let (root_id, path) = parse_root_spec(spec)?;
                #[cfg(target_os = "linux")]
                let confined = root_lifecycle::pinned_root(&config, &cfg.server_url, &cfg.device_id, root_id, &path)?;
                #[cfg(not(target_os = "linux"))]
                let confined = ConfinedRoot::open(root_id, &path)?;
                root_registry.register(confined).await;
                root_paths.push((root_id, path));
            }

            let active_tickets = ActiveTickets::new();
            #[cfg(target_os = "linux")]
            let identity =
                LanIdentity::load_or_create(&LanIdentity::identity_path(&config, &cfg.server_url, &cfg.device_id)?)?;
            #[cfg(target_os = "linux")]
            let identity_proof = identity.enrollment_proof(&cfg.device_id)?;
            #[cfg(target_os = "linux")]
            let mut receiver = start_authenticated_lan_receiver(
                listen,
                root_registry.clone(),
                active_tickets.clone(),
                PublicationControl {
                    client: client.clone(),
                    bearer: cfg.auth_token.clone(),
                },
                identity.clone(),
            )
            .await?;
            #[cfg(not(target_os = "linux"))]
            let mut receiver = start_lan_receiver(listen, root_registry.clone(), active_tickets.clone()).await?;
            let advertised_ip = if receiver.local_addr.ip().is_unspecified() {
                detect_lan_ip_hint()
            } else {
                receiver.local_addr.ip()
            };
            let advertised_addr = SocketAddr::new(advertised_ip, receiver.local_addr.port()).to_string();
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            let quic = if enable_quic {
                let key_path = quic_transport::identity_path(&config, &cfg.server_url, &cfg.device_id)?;
                Some(
                    QuicTransport::bind(
                        advertised_addr.parse()?,
                        &key_path,
                        root_registry.clone(),
                        RelaySettings {
                            url: quic_relay_url,
                            ca: quic_relay_ca,
                            qad_port: quic_qad_port,
                            only: quic_relay_only,
                            publication: Some(roxifile_mesh_core::protocol::PublicationControl {
                                client: client.clone(),
                                bearer: cfg.auth_token.clone(),
                            }),
                            limits: roxifile_mesh_core::protocol::TransferLimits {
                                bytes_per_second: u64::from(mesh_rate_mib) * 1024 * 1024,
                                min_free_bytes: u64::from(mesh_min_free_mib) * 1024 * 1024,
                            },
                        },
                    )
                    .await?,
                )
            } else {
                None
            };
            let policy = PowerPolicy::for_profile(power.into());
            let webrtc = WebRtcResponder::new(root_registry.clone());
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            let webrtc = webrtc.with_qos(quic.as_ref().map(QuicTransport::live_qos));
            #[cfg(target_os = "linux")]
            let janitors = std::sync::Arc::new(std::sync::Mutex::new(root_lifecycle::MaintenanceState::default()));
            let attempted = std::cell::RefCell::new(std::collections::HashSet::new());
            let ctx = AgentContext {
                client: &client,
                cfg: &cfg,
                root_registry: &root_registry,
                active_tickets: &active_tickets,
                webrtc: &webrtc,
                root_paths: &root_paths,
                #[cfg(target_os = "linux")]
                lan_identity: Some(&identity),
                #[cfg(target_os = "linux")]
                lan_proof: Some(&identity_proof),
                #[cfg(not(target_os = "linux"))]
                lan_identity: None,
                #[cfg(not(target_os = "linux"))]
                lan_proof: None,
                #[cfg(target_os = "linux")]
                janitors: &janitors,
                advertised_addr: &advertised_addr,
                #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
                quic: quic.as_ref(),
                policy,
                attempted: &attempted,
            };

            println!(
                "RoxiFile Mesh Agent listening on {} (advertised LAN: {})",
                receiver.local_addr, advertised_addr
            );

            loop {
                let active = run_control_cycle(&ctx, once).await;

                if once {
                    break;
                }

                let sleep_for = policy.next_poll_interval(DevicePowerState {
                    active_transfers: usize::from(active),
                    ..Default::default()
                });
                #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
                let sleep_for = if quic.as_ref().is_some_and(|q| q.live_qos().fleet_enabled()) {
                    sleep_for.min(std::time::Duration::from_secs(2))
                } else {
                    sleep_for
                };
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => break,
                    _ = tokio::time::sleep(sleep_for) => {}
                }
            }

            receiver.shutdown();
            #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
            if let Some(quic) = quic {
                quic.shutdown().await;
            }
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
    lan_identity: Option<&'a LanIdentity>,
    lan_proof: Option<&'a str>,
    #[cfg(target_os = "linux")]
    janitors: &'a std::sync::Arc<std::sync::Mutex<root_lifecycle::MaintenanceState>>,
    advertised_addr: &'a str,
    #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
    quic: Option<&'a QuicTransport>,
    policy: PowerPolicy,
    attempted: &'a std::cell::RefCell<std::collections::HashSet<String>>,
}

impl AgentContext<'_> {
    fn quic_id(&self) -> Option<String> {
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        if let Some(quic) = self.quic {
            return quic.advertised_id();
        }
        None
    }

    fn quic_relay_url(&self) -> Option<String> {
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        if let Some(quic) = self.quic {
            return quic.connected_relay();
        }
        None
    }

    async fn clear_tickets(&self) {
        self.active_tickets.replace_all([]).await;
        self.active_tickets.replace_scoped([]).await;
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        if let Some(quic) = self.quic {
            quic.refresh([]).await;
        }
    }
}

async fn run_control_cycle(ctx: &AgentContext<'_>, _once: bool) -> bool {
    #[cfg(target_os = "linux")]
    {
        let roots = ctx.root_registry.clone();
        let janitors = ctx.janitors.clone();
        let ids = ctx.root_paths.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let mut available = Vec::new();
        for id in ids {
            if let Ok(root) = roots.get(id).await {
                available.push(root);
            }
        }
        let receipt = tokio::task::spawn_blocking(move || {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            janitors.lock().ok().and_then(|mut state| state.step(available, now))
        })
        .await;
        if let Ok(Some((root, receipt, path))) = receipt {
            match ctx
                .client
                .report_publication_receipt(&ctx.cfg.auth_token, &receipt)
                .await
            {
                Ok(()) => {
                    let id = receipt.transfer_id;
                    match tokio::task::spawn_blocking(move || {
                        roxifile_mesh_core::storage_lifecycle::acknowledge_receipt(&root, &receipt, &path)
                    })
                    .await
                    {
                        Ok(Ok(())) => println!("Mesh publication receipt {id} reconciled"),
                        _ => eprintln!("Mesh publication receipt {id} acknowledgement persistence deferred"),
                    }
                }
                Err(err) => eprintln!("Mesh publication receipt {} deferred: {err}", receipt.transfer_id),
            }
        }
    }
    let Some(pending) = refresh_control_plane(ctx).await else {
        return false;
    };
    let active = !pending.is_empty();
    let sources: Vec<_> = pending.into_iter().filter(|t| t.role == "source").collect();
    if ctx.policy.check_transfer_allowed(DevicePowerState::default()).is_ok() {
        #[cfg(target_os = "linux")]
        if _once {
            telegram_transfer::poll_and_process(ctx.client, &ctx.cfg.auth_token, ctx.root_registry).await;
        } else if !telegram_transfer::busy() {
            let client = ctx.client.clone();
            let token = ctx.cfg.auth_token.clone();
            let roots = ctx.root_registry.clone();
            tokio::spawn(async move {
                telegram_transfer::poll_and_process(&client, &token, &roots).await;
            });
        }
        let ids = sources.iter().map(|job| job.id.as_str()).collect::<Vec<_>>();
        let next = next_attempt(&ids, &mut ctx.attempted.borrow_mut());
        if let Some(index) = next {
            execute_source_transfer(ctx, &sources[index]).await;
        }
    }
    active
}

// Preserve server priority order, but attempt each visible job once per round.
fn next_attempt(ids: &[&str], attempted: &mut std::collections::HashSet<String>) -> Option<usize> {
    attempted.retain(|id| ids.contains(&id.as_str()));
    if ids.iter().all(|id| attempted.contains(*id)) {
        attempted.clear();
    }
    let index = ids.iter().position(|id| !attempted.contains(*id))?;
    attempted.insert(ids[index].to_owned());
    Some(index)
}

#[cfg(test)]
#[test]
fn priority_round_attempts_each_visible_job_without_head_blocking() {
    let mut attempted = std::collections::HashSet::new();
    let ids = ["high", "normal", "low"];
    for expected in [0, 1, 2, 0] {
        assert_eq!(next_attempt(&ids, &mut attempted), Some(expected));
    }
    assert_eq!(next_attempt(&["new", "low"], &mut attempted), Some(0));
    assert_eq!(next_attempt(&[], &mut attempted), None);
}

async fn refresh_control_plane(ctx: &AgentContext<'_>) -> Option<Vec<PendingTransfer>> {
    let root_reports = build_root_reports(ctx.root_registry, ctx.root_paths).await;
    let quic_id = ctx.quic_id();
    #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
    let requested_at = roxifile_mesh_core::qos::LeaseClock::now();
    let heartbeat = ctx
        .client
        .heartbeat_with_identity(
            &ctx.cfg.auth_token,
            &HeartbeatRequest {
                lan_protocol_version: Some(if ctx.lan_identity.is_some() { 2 } else { 0 }),
                lan_public_key: ctx.lan_identity.map(|i| i.public_key().to_owned()),
                lan_key_proof: ctx.lan_proof.map(str::to_owned),
                #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
                qos_session: quic_id.as_ref().and_then(|_| ctx.quic.map(QuicTransport::qos_session)),
                #[cfg(not(all(feature = "iroh-transport", target_os = "linux")))]
                qos_session: None,
                #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
                qos_sample: quic_id
                    .as_ref()
                    .and_then(|_| ctx.quic.and_then(QuicTransport::qos_sample)),
                #[cfg(not(all(feature = "iroh-transport", target_os = "linux")))]
                qos_sample: None,
                quic_protocol_version: quic_id.as_ref().map(|_| 3),
                connection_type: "lan".to_owned(),
                agent_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                iroh_node_id: quic_id.clone(),
                relay_url: ctx.quic_relay_url(),
                lan_addrs: vec![ctx.advertised_addr.to_owned()],
                roots: root_reports,
            },
            ctx.lan_identity.map(|identity| (identity, ctx.cfg.device_id.as_str())),
        )
        .await;
    let device = match heartbeat {
        Ok(device) => device,
        Err(err) => {
            eprintln!("heartbeat failed: {err}");
            ctx.clear_tickets().await;
            return None;
        }
    };
    #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
    let quic_ready = if let Some(quic) = ctx.quic {
        let ready = quic_id.is_some()
            && device.qos_policy.is_some_and(|policy| {
                quic.apply_qos(policy).is_ok()
                    && quic
                        .live_qos()
                        .apply_runtime_at(device.qos_runtime, requested_at)
                        .is_ok()
            });
        if !ready {
            quic.refresh([]).await;
            if quic_id.is_some() {
                eprintln!("Mesh QoS policy unavailable; scoped tickets withheld.");
            }
        }
        ready
    } else {
        false
    };
    #[cfg(not(all(feature = "iroh-transport", target_os = "linux")))]
    let _ = device;

    let pending = match ctx.client.pending_transfers(&ctx.cfg.auth_token).await {
        Ok(list) => list,
        Err(err) => {
            eprintln!("pending transfer poll failed: {err}");
            ctx.clear_tickets().await;
            return None;
        }
    };

    #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
    let pending = pending
        .into_iter()
        .filter(|job| job.transport_mode != "iroh_p2p" || quic_ready)
        .collect::<Vec<_>>();

    let manifest = ctx.client.manifest(&ctx.cfg.auth_token).await.ok();
    let dest_jobs = pending.iter().filter(|job| {
        job.role == "dest"
            && job.transport_mode == "lan_direct"
            && job.dest_device_id == ctx.cfg.device_id
            && manifest.as_ref().is_some_and(|m| {
                m.roots.iter().any(|root| {
                    root.id == job.dest_root_id
                        && root.device_id == ctx.cfg.device_id
                        && root.allow_write
                        && root.available
                })
            })
    });
    #[cfg(target_os = "linux")]
    ctx.active_tickets
        .replace_scoped(
            dest_jobs
                .filter(|job| job.lan_scoped && job.lan_authenticated)
                .filter_map(|job| {
                    let identity = ctx.lan_identity?;
                    if job.local_lan_public_key.as_deref() != Some(identity.public_key()) {
                        return None;
                    }
                    let key = job.peer_lan_public_key.as_deref()?;
                    if !roxifile_mesh_core::lan_identity::valid_public_key(key) {
                        return None;
                    }
                    Some(ScopedTransferTicket {
                        transfer_id: job.id.parse().ok()?,
                        secret: job.transfer_ticket.clone(),
                        peer_id: format!("lan-key:{key}"),
                        dest_root_id: job.dest_root_id.parse().ok()?,
                        dest_path: job.dest_path.clone(),
                        size_bytes: Some(job.size_bytes.as_deref()?.parse().ok()?),
                        expected_sha256: job.expected_sha256.clone(),
                        expires_at_unix: job.expires_at_unix.as_deref()?.parse().ok()?,
                    })
                }),
        )
        .await;
    #[cfg(not(target_os = "linux"))]
    ctx.active_tickets
        .replace_all(
            dest_jobs
                .filter(|job| !job.lan_scoped)
                .filter_map(|t| t.id.parse::<i64>().ok().map(|id| (id, t.transfer_ticket.clone()))),
        )
        .await;
    if let Some(manifest) = &manifest {
        ctx.webrtc.refresh_grants(&manifest.roots).await;
    }
    #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
    if let Some(quic) = ctx.quic {
        quic.refresh(
            pending
                .iter()
                .filter(|job| {
                    job.dest_device_id == ctx.cfg.device_id
                        && manifest.as_ref().is_some_and(|m| {
                            m.roots.iter().any(|root| {
                                root.id == job.dest_root_id
                                    && root.device_id == ctx.cfg.device_id
                                    && root.allow_write
                                    && root.available
                            })
                        })
                })
                .filter_map(scoped_ticket),
        )
        .await;
    }

    if let Ok(signals) = ctx.client.poll_signals(&ctx.cfg.auth_token).await {
        for sig in &signals {
            ctx.webrtc.handle_signal(ctx.client, &ctx.cfg.auth_token, sig).await;
        }
    }

    Some(
        pending
            .into_iter()
            .filter(|job| {
                job.role != "source"
                    || (job.transport_mode != "iroh_p2p" && !job.lan_scoped)
                    || manifest.as_ref().is_some_and(|m| {
                        m.roots.iter().any(|root| {
                            root.id == job.source_root_id
                                && root.device_id == ctx.cfg.device_id
                                && root.allow_read
                                && root.available
                        })
                    })
            })
            .collect(),
    )
}

async fn watch_source_ticket(
    ctx: &AgentContext<'_>,
    job: &PendingTransfer,
) -> roxifile_mesh_core::MeshResult<roxifile_mesh_core::protocol::TransferOutcome> {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let snapshot = tokio::time::timeout(std::time::Duration::from_secs(8), refresh_control_plane(ctx)).await;
        let list = match snapshot {
            Ok(Some(list)) => list,
            _ => {
                ctx.clear_tickets().await;
                return Err(roxifile_mesh_core::MeshError::PeerNotReady);
            }
        };
        let valid = list.iter().any(|current| {
            current.role == "source"
                && current.id == job.id
                && current.transfer_ticket == job.transfer_ticket
                && current.transport_mode == job.transport_mode
                && current.lan_scoped == job.lan_scoped
                && current.lan_authenticated == job.lan_authenticated
                && current.local_lan_public_key == job.local_lan_public_key
                && current.peer_lan_public_key == job.peer_lan_public_key
                && current.source_root_id == job.source_root_id
                && current.source_path == job.source_path
                && current.dest_root_id == job.dest_root_id
                && current.dest_path == job.dest_path
                && current.peer_iroh_node_id == job.peer_iroh_node_id
        });
        if !valid {
            return Err(roxifile_mesh_core::MeshError::PeerNotReady);
        }
    }
}

async fn execute_source_transfer(ctx: &AgentContext<'_>, job: &PendingTransfer) {
    let client = ctx.client;
    let cfg = ctx.cfg;
    let root_registry = ctx.root_registry;
    if job.source_device_id != cfg.device_id {
        return;
    }
    // Never silently downgrade a requested QUIC transfer to the older LAN protocol.
    if !matches!(job.transport_mode.as_str(), "lan_direct" | "iroh_p2p") {
        return;
    }
    let mode = job.transport_mode.as_str();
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
        if mode == "iroh_p2p" || job.lan_scoped {
            // Keep the transfer pending until the enrolled volume returns.
            return;
        }
        let _ = client
            .report_transfer_progress(
                &cfg.auth_token,
                transfer_id,
                &TransferProgressUpdate {
                    status: "failed".to_owned(),
                    transport_mode: Some(mode.to_owned()),
                    transferred_bytes: 0,
                    size_bytes: None,
                    verified_sha256: None,
                    error_message: Some("Source root not mounted in local agent.".to_owned()),
                },
            )
            .await;
        return;
    };

    if mode == "iroh_p2p" && (ctx.quic_id().is_none() || job.peer_iroh_node_id.is_none()) {
        // Leave the ticket pending; the peer may not have advertised its QUIC identity yet.
        return;
    }
    let Some(peer_addr) = job.peer_lan_addrs.iter().find_map(|raw| raw.parse::<SocketAddr>().ok()) else {
        return;
    };

    if mode == "lan_direct"
        && (job.lan_scoped || job.lan_authenticated)
        && (!job.lan_authenticated
            || !job.lan_scoped
            || !ctx
                .lan_identity
                .is_some_and(|identity| job.local_lan_public_key.as_deref() == Some(identity.public_key()))
            || !job
                .peer_lan_public_key
                .as_deref()
                .is_some_and(roxifile_mesh_core::lan_identity::valid_public_key))
    {
        return;
    }
    let declared_size = if mode == "iroh_p2p" || job.lan_scoped {
        let Ok(path) = source_root.resolve_existing(&job.source_path).await else {
            return;
        };
        let Ok(meta) = tokio::fs::metadata(path).await else {
            return;
        };
        if !meta.is_file() {
            return;
        }
        let Ok(size) = i64::try_from(meta.len()) else {
            return;
        };
        Some(size)
    } else {
        None
    };
    let progress = client
        .report_transfer_progress(
            &cfg.auth_token,
            transfer_id,
            &TransferProgressUpdate {
                status: "in_progress".to_owned(),
                transport_mode: Some(mode.to_owned()),
                transferred_bytes: 0,
                size_bytes: declared_size,
                verified_sha256: None,
                error_message: None,
            },
        )
        .await;
    if let Err(err) = progress {
        eprintln!("Mesh transfer {transfer_id} admission deferred: {err}");
        return;
    }

    let request = LanSendRequest {
        peer_addr,
        transfer_id,
        ticket_secret: &job.transfer_ticket,
        source_root: &source_root,
        source_rel_path: &job.source_path,
        dest_root_id,
        dest_rel_path: &job.dest_path,
        expected_sha256: job.expected_sha256.as_deref(),
    };
    let result = if mode == "lan_direct" {
        if job.lan_authenticated {
            let (Some(identity), Some(peer)) = (ctx.lan_identity, job.peer_lan_public_key.as_deref()) else {
                return;
            };
            tokio::select! {
                biased;
                result = watch_source_ticket(ctx, job) => result,
                result = send_file_over_authenticated_lan(request,identity,peer) => result.map_err(|err| if matches!(err,roxifile_mesh_core::MeshError::Io(_)) { roxifile_mesh_core::MeshError::PeerNotReady } else { err }),
            }
        } else {
            send_file_over_lan(request).await
        }
    } else {
        #[cfg(all(feature = "iroh-transport", target_os = "linux"))]
        {
            match (ctx.quic, job.peer_iroh_node_id.as_deref()) {
                (Some(quic), Some(peer)) => tokio::select! {
                    biased;
                    result = watch_source_ticket(ctx, job) => result,
                    result = quic.send(request, peer, job.peer_relay_url.as_deref()) => result,
                },
                _ => return,
            }
        }
        #[cfg(not(all(feature = "iroh-transport", target_os = "linux")))]
        return;
    };
    match result {
        Err(
            err @ (roxifile_mesh_core::MeshError::PeerNotReady
            | roxifile_mesh_core::MeshError::RootUnavailable(_)
            | roxifile_mesh_core::MeshError::InsufficientCapacity),
        ) if mode == "iroh_p2p" || job.lan_scoped => {
            // Connectivity or receipt was interrupted; retry only the same scoped ticket.
            let _ = client
                .report_transfer_progress(
                    &cfg.auth_token,
                    transfer_id,
                    &TransferProgressUpdate {
                        status: "pending".to_owned(),
                        transport_mode: Some(mode.to_owned()),
                        transferred_bytes: 0,
                        size_bytes: None,
                        verified_sha256: None,
                        error_message: Some(err.to_string()),
                    },
                )
                .await;
        }
        Ok(outcome) => {
            let bytes = i64::try_from(outcome.bytes_transferred).unwrap_or(i64::MAX);
            let _ = client
                .report_transfer_progress(
                    &cfg.auth_token,
                    transfer_id,
                    &TransferProgressUpdate {
                        status: "completed".to_owned(),
                        transport_mode: Some(mode.to_owned()),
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
                        transport_mode: Some(mode.to_owned()),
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

async fn build_root_reports(registry: &RootRegistry, root_paths: &[(i64, PathBuf)]) -> Vec<RootCapacityReport> {
    let mut reports = Vec::new();
    for (root_id, _) in root_paths {
        let root = registry.get(*root_id).await.ok();
        #[cfg(target_os = "linux")]
        let mount_identity = root.as_ref().map(|root| root.pin().identity_label());
        #[cfg(not(target_os = "linux"))]
        let mount_identity = None;
        #[cfg(target_os = "linux")]
        let capacity = root.as_ref().and_then(|root| root.capacity_bytes().ok());
        #[cfg(not(target_os = "linux"))]
        let capacity: Option<(u64, u64)> = None;
        reports.push(RootCapacityReport {
            root_id: *root_id,
            mount_identity,
            total_bytes: capacity.and_then(|(total, _)| i64::try_from(total).ok()),
            free_bytes: capacity.and_then(|(_, free)| i64::try_from(free).ok()),
            available: root.is_some(),
        });
    }
    reports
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

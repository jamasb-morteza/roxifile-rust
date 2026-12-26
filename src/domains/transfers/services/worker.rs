//! Bounded supervised worker coordination; CLI owns operator confirmation.
use crate::domains::telegram::{
    registry::{self, SessionError},
    runtime::{AuthOutcome, Runtime},
    services::{
        session_broker::Broker,
        session_manager::{Route, SessionPool, SharedSession, Work},
    },
};
enum Sender {
    Operator(Box<Runtime>),
    Supervised(SharedSession),
}
impl std::ops::Deref for Sender {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        match self {
            Self::Operator(runtime) => runtime,
            Self::Supervised(session) => session,
        }
    }
}

pub(crate) struct ForwardRun<'a> {
    pub(crate) user_id: i64,
    pub(crate) session_id: i64,
    pub(crate) api_id: i32,
    pub(crate) direct: bool,
    pub(crate) assigned_proxy: bool,
    pub(crate) active_route: Option<crate::domains::networking::proxy::ProxyRoute>,
    pub(crate) control: Option<&'a crate::domains::networking::proxy::ProxyFile>,
    pub(crate) width: std::num::NonZeroU32,
    pub(crate) adaptive: bool,
    pub(crate) once: bool,
    pub(crate) publish: bool,
    pub(crate) download: bool,
    pub(crate) download_width: u32,
    pub(crate) bulk_kib_per_second: u32,
    pub(crate) slice: Option<(std::time::Duration, std::time::Duration)>,
    pub(crate) stop: Option<&'a std::sync::atomic::AtomicBool>,
}

pub(crate) async fn run_forward_session(
    options: ForwardRun<'_>,
    spool: &crate::domains::transfers::durable::spool::Spool,
    shutdown: &laravel::console::Shutdown,
    mut log: impl FnMut(String),
) -> laravel::Result<()> {
    use crate::domains::transfers::{
        durable::{
            pipeline::{TickOutcome, adaptive::AdaptiveWindow},
            spool::CacheTick,
        },
        qos::{BulkPacer, DispatchOrder, WorkClass},
    };
    use crate::domains::{
        networking::{proxy::ProxyFile, proxy_registry},
        telegram::provider,
    };
    use std::time::Duration;
    let ForwardRun {
        user_id,
        session_id,
        api_id,
        direct,
        assigned_proxy,
        mut active_route,
        control,
        width,
        adaptive,
        once,
        publish,
        download,
        download_width,
        bulk_kib_per_second,
        slice,
        stop,
    } = options;
    let stopping =
        || shutdown.is_requested() || stop.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed));
    if stopping() {
        return Ok(());
    }
    crate::domains::telegram::flood::ensure_ready(user_id, session_id).await?;
    let mut runtime = if slice.is_some() {
        Sender::Supervised(
            SharedSession::acquire(
                user_id,
                session_id,
                Route {
                    api_id,
                    proxy: active_route.clone(),
                    direct,
                },
                Work::Transfer,
            )
            .await?,
        )
    } else {
        Sender::Operator(Box::new(
            Runtime::start_with_route(user_id, session_id, api_id, active_route.clone(), direct).await?,
        ))
    };
    let result = async {
        if let Sender::Operator(owned) = &mut runtime
            && !matches!(owned.restore().await?, AuthOutcome::Authorized(_))
        {
            return Err(SessionError::Identity.into());
        }
        let dc = runtime.forwarding_dc()?;
        log(format!(
            "Forwarding session {session_id}, home DC {dc}; only committed parts are dispatched."
        ));
        let mut controller = AdaptiveWindow::new(width);
        let mut order = DispatchOrder::default();
        let mut pacer = BulkPacer::new(bulk_kib_per_second, std::time::Instant::now());
        // Recovery uses the same verified runtime as forwarding.
        // Recheck periodically, not on every productive batch.
        let mut recovery_due = std::time::Instant::now();
        let started = std::time::Instant::now();
        let mut last_work = started;
        while !stopping() {
            // Only yield between drained batches. Operator-owned sessions keep their explicit lifetime.
            if slice.is_some_and(|(max, idle)| {
                started.elapsed() >= max
                    || last_work.elapsed() >= idle
                    || spool.session_yield_requested(user_id, session_id).unwrap_or(false)
            }) {
                break;
            }
            // A wait can be recorded after discovery or during a drained
            // batch. Yield the sender/slot instead of idling or reconnecting.
            crate::domains::telegram::flood::ensure_ready(user_id, session_id).await?;
            let desired = if assigned_proxy {
                Some(proxy_registry::assigned(user_id, session_id).await?.route)
            } else if direct && slice.is_some() {
                match proxy_registry::optional_assigned(user_id, session_id).await {
                    Ok(None) => None,
                    Ok(Some(_)) | Err(_) => break,
                }
            } else {
                control.map(ProxyFile::read).transpose()?
            };
            if let Some(desired) = desired
                && active_route.as_ref() != Some(&desired)
            {
                if stopping() {
                    break;
                }
                log("Proxy change requested; draining the previous sender.".into());
                // A supervised sender can have readers in flight. The next admission
                // replaces a mismatched route only after every reader has drained.
                let Sender::Operator(owned) = &mut runtime else { break };
                owned.reconnect_proxy(desired.clone()).await?;
                active_route = Some(desired);
                controller.route_changed();
                recovery_due = std::time::Instant::now();
                log("Proxy changed; account and home DC verified.".into());
                // Recheck the file and shutdown before any new work, even
                // if another replacement arrived during the handshake.
                continue;
            }
            if std::time::Instant::now() >= recovery_due {
                runtime.check_shared_ownership().await?;
                for (id, outcome) in provider::recover_expired_work(user_id, session_id, dc).await? {
                    log(format!("Transfer {} recovery: {:?}", id.get(), outcome));
                }
                if download {
                    spool.reconcile_download_cache_removals().await?;
                }
                recovery_due = std::time::Instant::now() + Duration::from_secs(5);
            }
            let selected = provider::next_scheduled(
                user_id,
                session_id,
                dc,
                &order,
                download,
                publish,
                pacer.ready(std::time::Instant::now()),
            )
            .await?;
            if stopping() {
                break;
            }
            if let Some((slot, class, binding)) = selected {
                last_work = std::time::Instant::now();
                order.dispatched(slot);
                let productive = match class {
                    WorkClass::Download => {
                        pacer.charge(std::time::Instant::now(), u64::from(download_width) * 512 * 1024);
                        let outcome = runtime.download_cache(spool, binding, download_width).await?;
                        log(format!(
                            "Object {} download cache: {:?}",
                            binding.transfer.get(),
                            outcome
                        ));
                        if matches!(outcome, CacheTick::RetryWaiting | CacheTick::Failed) {
                            // Persisted flood is account-wide. An ordinary
                            // cache failure only delays this object.
                            crate::domains::telegram::flood::ensure_ready(user_id, session_id).await?;
                            if once || slice.is_none() {
                                break;
                            }
                            continue;
                        }
                        matches!(outcome, CacheTick::Progress | CacheTick::Ready)
                    }
                    WorkClass::Upload => {
                        let mut decision = if adaptive {
                            let input = crate::domains::transfers::durable::pipeline::adaptive::read_inputs(
                                binding,
                                assigned_proxy,
                            )
                            .await?;
                            controller.prepare_with_decision(input)
                        } else {
                            crate::domains::transfers::durable::pipeline::monitoring::Decision::fixed(width)
                        };
                        // Reserve bandwidth for actual range reads, even during the
                        // first buffer fill before player telemetry can arrive.
                        if let Sender::Supervised(shared) = &runtime
                            && shared.playback_active()
                            && decision.requested.get() > 2
                        {
                            decision.requested = std::num::NonZeroU32::new(2).unwrap();
                            decision.music_pressure = "active";
                            decision.music_cap = Some(2);
                            decision.reasons.push("music_playback");
                        }
                        pacer.charge(
                            std::time::Instant::now(),
                            u64::from(decision.requested.get()) * 512 * 1024,
                        );
                        let report = runtime.forward_with_decision(spool, binding, decision).await?;
                        if adaptive {
                            let target = controller.width();
                            controller.observe(report.outcome, report.sample);
                            if controller.width() != target {
                                log(format!("Adaptive target width: {} -> {}", target, controller.width()));
                            }
                        }
                        log(format!(
                            "Transfer {}: {:?}; ingress={}, confirmed={}",
                            binding.transfer.get(),
                            report.outcome,
                            report.progress.ingress.get(),
                            report.progress.confirmed.get()
                        ));
                        if matches!(
                            report.outcome,
                            TickOutcome::ReviewRequired | TickOutcome::CancellationObserved
                        ) {
                            let session = registry::info(user_id, session_id).await?;
                            if session.invalid_session {
                                return Err(crate::domains::telegram::rpc::InvalidSession.into());
                            }
                            if session.authentication_required {
                                return Err(crate::domains::telegram::rpc::AuthenticationRequired.into());
                            }
                            crate::domains::telegram::rpc::ensure_dc_route(user_id, session_id).await?;
                        }
                        crate::domains::telegram::flood::ensure_ready(user_id, session_id).await?;
                        // Never issue more RPCs from an uncertain or rate-limited runtime.
                        if matches!(
                            report.outcome,
                            TickOutcome::ReviewRequired
                                | TickOutcome::RetryScheduled
                                | TickOutcome::CancellationObserved
                        ) {
                            break;
                        }
                        matches!(report.outcome, TickOutcome::Progress | TickOutcome::ReadyToPublish)
                    }
                    WorkClass::Publish => {
                        let locator = runtime.publish(spool, binding).await?;
                        log(format!(
                            "Transfer {}: completed after full destination checksum verification; message {}",
                            binding.transfer.get(),
                            locator.message_id
                        ));
                        true
                    }
                };
                crate::domains::telegram::flood::ensure_ready(user_id, session_id).await?;
                if once {
                    break;
                }
                if productive {
                    last_work = std::time::Instant::now();
                    continue;
                }
            } else if once {
                break;
            }
            let remaining = pacer.remaining(std::time::Instant::now());
            let idle = if remaining.is_zero() {
                Duration::from_millis(500)
            } else {
                remaining.min(Duration::from_millis(500))
            };
            tokio::select! {
                _=shutdown.wait()=>break,
                _=laravel::task::sleep(idle)=>{},
            }
        }
        Ok::<(), laravel::Error>(())
    }
    .await;
    match runtime {
        Sender::Operator(owned) => owned.shutdown().await?,
        Sender::Supervised(session) => session.release().await?,
    }
    result
}

pub(crate) fn supervisor_cooldown(result: &laravel::Result<()>) -> u64 {
    match result {
        Ok(()) => 1,
        Err(error)
            if error
                .downcast_ref::<crate::domains::telegram::publication::RemoteReadError>()
                .is_some() =>
        {
            0
        }
        Err(_) => 30,
    }
}

async fn settle_circuit_outcome(
    user_id: i64,
    session_id: i64,
    probe_token: Option<&str>,
    result: &laravel::Result<()>,
) {
    use crate::domains::telegram::circuit;
    match result {
        Ok(()) => {
            let _ = circuit::record_success(user_id, session_id, probe_token).await;
        }
        Err(error) => {
            if let Some(reason) = circuit::classify_failure(error) {
                let _ = circuit::record_failure(user_id, session_id, reason, probe_token).await;
            } else if let Some(token) = probe_token {
                let _ = circuit::release_probe(user_id, session_id, token).await;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn supervise_transfers(
    spool: &crate::domains::transfers::durable::spool::Spool,
    shutdown: &laravel::console::Shutdown,
    api_id: i32,
    workers: usize,
    width: std::num::NonZeroU32,
    download: bool,
    adaptive: bool,
    mut log: impl FnMut(&'static str),
) -> laravel::Result<()> {
    use crate::domains::{
        networking::proxy_registry,
        telegram::{
            circuit::{self, CircuitAdmission, CircuitFailureReason},
            orchestration,
        },
    };
    use futures_util::{StreamExt, stream::FuturesUnordered};
    use std::{
        collections::{HashMap, HashSet},
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };
    use tracing::Instrument as _;
    let supervisor_id = crate::observability::correlation::worker_identifier("transfer-supervisor", None);
    if laravel::context::Context::current().is_some() {
        laravel::context::add("worker_id", supervisor_id.clone());
    }
    let pool = std::sync::Arc::new(SessionPool::default());
    let broker = Broker::start(spool, pool.clone())?;
    let stop = AtomicBool::new(false);
    let mut active = FuturesUnordered::new();
    let mut running = HashSet::new();
    let mut cooldown = HashMap::new();
    let mut cursor = 0;
    let mut discovery_due = Instant::now();
    let allow_direct = laravel::config()
        .section::<crate::config::TelegramSystemMessaging>()
        .allow_direct;
    log(if allow_direct {
        "Transfer supervisor ready; assigned routes and direct connections enabled."
    } else {
        "Transfer supervisor ready; assigned SOCKS5 routes only."
    });

    let result = pool.scope(async {
        while !shutdown.is_requested() {
            if active.len() < workers && Instant::now() >= discovery_due {
                cooldown.retain(|_, until: &mut Instant| *until > Instant::now());
                if spool.supervisor_root_ready().await? {
                    let shared = pool.owned_ids();
                    let page = orchestration::candidates_with_owned(cursor, &shared).await?;
                    if page.is_empty() {
                        cursor = 0;
                    }
                    for candidate in page {
                        if active.len() >= workers || shutdown.is_requested() {
                            break;
                        }
                        cursor = candidate.session_id;
                        if running.contains(&cursor)
                            || cooldown.contains_key(&cursor)
                            || !orchestration::is_ready_with_owner(candidate, download, shared.contains(&cursor)).await?
                            || spool
                                .session_yield_requested(candidate.user_id, candidate.session_id)
                                .unwrap_or(false)
                        {
                            continue;
                        }
                        let (active_route, direct, assigned_proxy) =
                            match proxy_registry::optional_assigned(candidate.user_id, candidate.session_id).await {
                                Ok(Some(snapshot)) => (Some(snapshot.route), false, true),
                                Ok(None) if allow_direct => (None, true, false),
                                Ok(None) | Err(_) => {
                                    let _ = circuit::record_failure(
                                        candidate.user_id,
                                        candidate.session_id,
                                        CircuitFailureReason::ProxyUnavailable,
                                        None,
                                    )
                                    .await;
                                    cooldown.insert(cursor, Instant::now() + Duration::from_secs(30));
                                    tracing::warn!(session_id = cursor, "Assigned route unavailable");
                                    continue;
                                }
                            };
                        let probe_token = match circuit::try_admit(candidate.user_id, candidate.session_id).await? {
                            CircuitAdmission::Allowed { probe_token } => probe_token,
                            CircuitAdmission::Deferred { remaining_ms, .. } => {
                                let defer_ms = u64::try_from(remaining_ms).unwrap_or(30_000).clamp(1_000, 30_000);
                                cooldown.insert(cursor, Instant::now() + Duration::from_millis(defer_ms));
                                continue;
                            }
                        };
                        running.insert(cursor);
                        let stop = &stop;
                        let worker_id = crate::observability::correlation::worker_identifier(
                            "session-worker",
                            Some(candidate.session_id),
                        );
                        let worker_span =
                            crate::observability::correlation::worker_span(&worker_id, Some(candidate.session_id));
                        active.push(
                            async move {
                                let user_id = candidate.user_id;
                                let session_id = candidate.session_id;
                                let result = run_forward_session(
                                    ForwardRun {
                                        user_id,
                                        session_id,
                                        api_id,
                                        direct,
                                        assigned_proxy,
                                        active_route,
                                        control: None,
                                        width,
                                        adaptive,
                                        once: false,
                                        publish: true,
                                        download,
                                        download_width: 1,
                                        bulk_kib_per_second: 0,
                                        slice: Some((Duration::from_secs(120), Duration::from_secs(15))),
                                        stop: Some(stop),
                                    },
                                    spool,
                                    shutdown,
                                    |message| tracing::info!(session_id, "{message}"),
                                )
                                .await;
                                if let Err(ref err) = result {
                                    crate::observability::correlation::record_error(err);
                                }
                                (user_id, session_id, probe_token, result)
                            }
                            .instrument(worker_span),
                        );
                    }
                }
                discovery_due = Instant::now() + Duration::from_secs(1);
            }
            tokio::select! {
                _ = shutdown.wait() => break,
                Some((user_id, session_id, probe_token, result)) = active.next(), if !active.is_empty() => {
                    running.remove(&session_id);
                    settle_circuit_outcome(user_id, session_id, probe_token.as_deref(), &result).await;
                    // A persisted FloodWait is normal deferral, not an
                    // unknown transport failure. Do not add a 30s penalty
                    // or occupy a worker while the session is cooling down.
                    let delay = supervisor_cooldown(&result);
                    if delay == 30 {
                        // Do not log provider errors which might contain route credentials.
                        tracing::warn!(session_id, "Transfer runtime stopped with an error; retry admission delayed");
                    }
                    cooldown.insert(session_id, Instant::now() + Duration::from_secs(delay));
                }
                _ = laravel::task::sleep(Duration::from_millis(250)) => {}
            }
        }
        Ok::<(), laravel::Error>(())
    }
    .instrument(crate::observability::correlation::worker_span(&supervisor_id, None)))
    .await;

    // Never drop in-flight runtime futures on graceful stop or discovery failure.
    stop.store(true, Ordering::Relaxed);
    while let Some((user_id, session_id, probe_token, result)) = pool.scope(active.next()).await {
        settle_circuit_outcome(user_id, session_id, probe_token.as_deref(), &result).await;
        if result.is_err() {
            tracing::warn!(
                session_id,
                "Transfer runtime did not shut down cleanly; ownership may require review"
            );
        }
    }
    let drained = broker.shutdown().await;
    let closed = pool.drain(true).await;
    result.and(drained).and(closed)
}

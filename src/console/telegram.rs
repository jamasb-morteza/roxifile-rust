//! Local operator commands; secret inputs never appear in CLI arguments.
use crate::support::telegram::{
    registry::{self, ConnectionKind, SessionError},
    runtime::{AuthOutcome, Runtime},
};
use laravel::console::{Console, command};
use std::io::IsTerminal;

/// Create a pending personal or bot Telegram session for an application user.
#[command("telegram:session-create")]
pub async fn create_session(user_id: i64, #[arg(long)] bot: bool, console: &mut Console) -> laravel::Result<()> {
    let kind = if bot {
        ConnectionKind::Bot
    } else {
        ConnectionKind::Personal
    };
    let id = registry::create(user_id, kind).await?;
    console.success(format!("Pending session: {id}"));
    Ok(())
}

/// Inspect the local session registry without accessing Telegram or decrypting a session.
#[command("telegram:session-status")]
pub async fn session_status(user_id: i64, session_id: i64, console: &mut Console) -> laravel::Result<()> {
    let info = registry::info(user_id, session_id).await?;
    console.line(format!(
        "Session {}: {:?}, {:?}, owned={}",
        info.id, info.kind, info.state, info.owned
    ));
    Ok(())
}

/// Authenticate or restore one session interactively, using hidden credential prompts.
#[command("telegram:session-auth")]
pub async fn authenticate_session(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    /// Explicitly allow a direct Telegram connection instead of a SOCKS5 proxy.
    #[arg(long)]
    direct: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    require_terminal()?;
    let info = registry::info(user_id, session_id).await?;
    if !console
        .confirm("Connect this session to Telegram?")
        .default(false)
        .await?
    {
        return Ok(());
    }
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = authenticate(&mut runtime, info.kind, console).await;
    runtime.shutdown().await?;
    let account = result?;
    console.success(format!(
        "Telegram authorization verified for account {account}. Session saved and stopped."
    ));
    Ok(())
}

/// Log out this exact Telegram session after explicit local confirmation.
#[command("telegram:session-logout")]
pub async fn logout_session(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    #[arg(long)] direct: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    require_terminal()?;
    if !console
        .confirm("Log out this Telegram session and invalidate its local checkpoint?")
        .default(false)
        .await?
    {
        return Ok(());
    }
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    match runtime.restore().await {
        Ok(AuthOutcome::Authorized(_)) => runtime.logout().await?,
        _ => {
            runtime.shutdown().await?;
            return Err(SessionError::Identity.into());
        }
    }
    console.success("Session logged out and invalidated.");
    Ok(())
}

fn require_terminal() -> laravel::Result<()> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(SessionError::Unavailable.into());
    }
    Ok(())
}

async fn proxy_prompt(console: &mut Console, direct: bool) -> laravel::Result<Option<String>> {
    if direct {
        return Ok(None);
    }
    Ok(Some(
        console
            .password("SOCKS5 proxy URL (socks5://host:port)")
            .required(true)
            .await?,
    ))
}

async fn authenticate(runtime: &mut Runtime, kind: ConnectionKind, console: &mut Console) -> laravel::Result<i64> {
    match runtime.restore().await? {
        AuthOutcome::Authorized(id) => return Ok(id),
        AuthOutcome::NotAuthorized => {}
        _ => return Err(SessionError::Identity.into()),
    }
    let api_hash = console.password("Telegram API hash").required(true).await?;
    let outcome = match kind {
        ConnectionKind::Personal => {
            let phone = console
                .password("Phone number in international format")
                .required(true)
                .await?;
            runtime.request_code(&phone, &api_hash).await?
        }
        ConnectionKind::Bot => {
            let token = console.password("Bot token").required(true).await?;
            runtime.sign_in_bot(&token, &api_hash).await?
        }
    };
    finish_challenge(runtime, outcome, console).await
}

async fn finish_challenge(
    runtime: &mut Runtime,
    mut outcome: AuthOutcome,
    console: &mut Console,
) -> laravel::Result<i64> {
    loop {
        outcome = match outcome {
            AuthOutcome::Authorized(id) => return Ok(id),
            AuthOutcome::CodeRequired | AuthOutcome::InvalidCode => {
                let code = console.password("Telegram login code").required(true).await?;
                runtime.submit_code(&code).await?
            }
            AuthOutcome::PasswordRequired | AuthOutcome::InvalidPassword => {
                let password = console
                    .password("Telegram two-step verification password")
                    .required(true)
                    .await?;
                runtime.submit_password(password.as_bytes()).await?
            }
            _ => return Err(SessionError::Identity.into()),
        };
    }
}

/// Process committed upload parts for one restored personal Telegram account.
#[command("telegram:forward", long_running)]
pub async fn forward(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    #[arg(long)] direct: bool,
    /// Allow a process supervisor to run an already-authorized session without prompts.
    #[arg(long)]
    assume_yes: bool,
    /// Optional absolute path to a private 0600 SOCKS5 URL file, reloaded between batches.
    #[arg(long)]
    proxy_file: Option<String>,
    /// Use the owner-scoped registry assignment; fail closed if missing or disabled.
    #[arg(long)]
    assigned_proxy: bool,
    #[arg(long, default_value_t = 4)] width: u32,
    /// Opt in to conservative adaptive width (bounded by --width).
    #[arg(long)]
    adaptive: bool,
    /// Stop after one bounded dispatch attempt instead of polling.
    #[arg(long)]
    once: bool,
    /// Also publish and download-verify complete uploads in Saved Messages.
    #[arg(long)]
    publish: bool,
    /// Also retrieve requested verified objects into the bounded local cache.
    #[arg(long)]
    download: bool,
    /// Maximum simultaneous download RPCs per batch (1-4).
    #[arg(long, default_value_t = 1)]
    download_width: u32,
    /// Maximum part RPCs per account batch, across either direction (1-8).
    #[arg(long, default_value_t = 8)]
    account_rpc_limit: u32,
    /// Conservative aggregate upload/cache-fill dispatch envelope in KiB/s (0 = unlimited).
    #[arg(long, default_value_t = 0)]
    bulk_kib_per_second: u32,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::telegram::{provider, proxy::ProxyFile, proxy_registry, registry::SessionState};
    use crate::support::transfers::{
        durable::{
            pipeline::{TickOutcome, adaptive::AdaptiveWindow},
            spool::CacheTick,
        },
        qos::{BulkPacer, DispatchOrder, WorkClass},
    };
    use std::{num::NonZeroU32, time::Duration};
    if confirmation_required(assume_yes) {
        require_terminal()?;
    }
    validate_forward_route(assume_yes, direct, proxy_file.is_some(), assigned_proxy)?;
    if (direct && (proxy_file.is_some() || assigned_proxy))
        || (assigned_proxy && proxy_file.is_some())
        || !(1..=4).contains(&download_width)
        || !(1..=8).contains(&account_rpc_limit)
        || (bulk_kib_per_second != 0 && !(64..=1048576).contains(&bulk_kib_per_second))
    {
        return Err(SessionError::Unavailable.into());
    }
    let width = NonZeroU32::new(width)
        .filter(|n| n.get() <= 8)
        .ok_or(SessionError::Unavailable)?;
    let width = NonZeroU32::new(width.get().min(account_rpc_limit)).unwrap();
    let download_width = download_width.min(account_rpc_limit);
    let info = registry::info(user_id, session_id).await?;
    if info.state != SessionState::Authorized || info.kind != ConnectionKind::Personal {
        return Err(SessionError::Identity.into());
    }
    if confirmation_required(assume_yes)
        && !console
            .confirm(if download {
            "Process committed uploads and requested read-only Telegram downloads for this session? Publication requires --publish."
        } else if publish {
            "Forward and publish complete uploads to this account’s Saved Messages, then download-verify?"
        } else {
            "Forward committed upload parts for this Telegram session?"
        })
            .default(false)
            .await?
    {
        return Ok(());
    }
    let control = proxy_file
        .as_deref()
        .map(|path| ProxyFile::open(std::path::Path::new(path)))
        .transpose()?;
    let mut active_route = if assigned_proxy {
        Some(proxy_registry::assigned(user_id, session_id).await?.route)
    } else {
        control.as_ref().map(ProxyFile::read).transpose()?
    };
    let proxy = if let Some(route) = &active_route {
        Some(route.as_str().to_owned())
    } else {
        proxy_prompt(console, direct).await?
    };
    let spool = spool_config.open()?;
    let shutdown = console.trap_shutdown()?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        let dc = runtime.forwarding_dc()?;
        console.info(format!(
            "Forwarding session {session_id}, home DC {dc}; only committed parts are dispatched."
        ));
        let mut controller = AdaptiveWindow::new(width);
        let mut order = DispatchOrder::default();
        let mut pacer = BulkPacer::new(bulk_kib_per_second, std::time::Instant::now());
        // Recovery uses the same exclusive, restored runtime as forwarding.
        // Recheck periodically, not on every productive batch.
        let mut recovery_due = std::time::Instant::now();
        while !shutdown.is_requested() {
            let desired = if assigned_proxy {
                Some(proxy_registry::assigned(user_id, session_id).await?.route)
            } else {
                control.as_ref().map(ProxyFile::read).transpose()?
            };
            if let Some(desired) = desired
                && active_route.as_ref() != Some(&desired)
            {
                if shutdown.is_requested() {
                    break;
                }
                console.info("Proxy change requested; draining the previous sender.");
                runtime.reconnect_proxy(desired.clone()).await?;
                active_route = Some(desired);
                controller = AdaptiveWindow::new(width);
                recovery_due = std::time::Instant::now();
                console.success("Proxy changed; account and home DC verified.");
                // Recheck the file and shutdown before any new work, even
                // if another replacement arrived during the handshake.
                continue;
            }
            if std::time::Instant::now() >= recovery_due {
                for (id, outcome) in provider::recover_expired_work(user_id, session_id, dc).await? {
                    console.line(format!("Transfer {} recovery: {:?}", id.get(), outcome));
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
            if shutdown.is_requested() {
                break;
            }
            if let Some((slot, class, binding)) = selected {
                order.dispatched(slot);
                let productive = match class {
                    WorkClass::Download => {
                        pacer.charge(std::time::Instant::now(), u64::from(download_width) * 512 * 1024);
                        let outcome = runtime.download_cache(&spool, binding, download_width).await?;
                        console.line(format!(
                            "Object {} download cache: {:?}",
                            binding.transfer.get(),
                            outcome
                        ));
                        if matches!(outcome, CacheTick::RetryWaiting | CacheTick::Failed) {
                            break;
                        }
                        matches!(outcome, CacheTick::Progress | CacheTick::Ready)
                    }
                    WorkClass::Upload => {
                        let current = if adaptive { controller.width() } else { width };
                        pacer.charge(std::time::Instant::now(), u64::from(current.get()) * 512 * 1024);
                        let report = runtime.forward(&spool, binding, current).await?;
                        if adaptive {
                            controller.observe(report.outcome, report.sample);
                            if controller.width() != current {
                                console.line(format!("Adaptive width: {} -> {}", current, controller.width()));
                            }
                        }
                        console.line(format!(
                            "Transfer {}: {:?}; ingress={}, confirmed={}",
                            binding.transfer.get(),
                            report.outcome,
                            report.progress.ingress.get(),
                            report.progress.confirmed.get()
                        ));
                        // Never issue more RPCs from an uncertain or rate-limited runtime.
                        if matches!(
                            report.outcome,
                            TickOutcome::ReviewRequired | TickOutcome::RetryScheduled
                        ) {
                            break;
                        }
                        matches!(report.outcome, TickOutcome::Progress | TickOutcome::ReadyToPublish)
                    }
                    WorkClass::Publish => {
                        let locator = runtime.publish(&spool, binding).await?;
                        console.success(format!(
                            "Transfer {}: completed after full destination checksum verification; message {}",
                            binding.transfer.get(),
                            locator.message_id
                        ));
                        true
                    }
                };
                if once {
                    break;
                }
                if productive {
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
                _=tokio::time::sleep(idle)=>{},
            }
        }
        Ok::<(), laravel::Error>(())
    }
    .await;
    runtime.shutdown().await?;
    result
}

fn validate_forward_route(
    assume_yes: bool,
    direct: bool,
    has_proxy_file: bool,
    assigned_proxy: bool,
) -> Result<(), SessionError> {
    if (direct && (has_proxy_file || assigned_proxy))
        || (has_proxy_file && assigned_proxy)
        || (assume_yes && !direct && !has_proxy_file && !assigned_proxy)
    {
        return Err(SessionError::Unavailable);
    }
    Ok(())
}

fn confirmation_required(assume_yes: bool) -> bool {
    !assume_yes
}

#[cfg(test)]
mod forward_mode_tests {
    use super::{SessionError, confirmation_required, validate_forward_route};

    #[test]
    fn default_mode_keeps_terminal_confirmation() {
        assert!(confirmation_required(false));
        assert!(!confirmation_required(true));
    }

    #[test]
    fn noninteractive_forward_requires_one_explicit_route() {
        assert!(validate_forward_route(false, false, false, false).is_ok());
        assert!(validate_forward_route(true, true, false, false).is_ok());
        assert!(validate_forward_route(true, false, true, false).is_ok());
        assert!(validate_forward_route(true, false, false, true).is_ok());
        assert!(matches!(
            validate_forward_route(true, false, false, false),
            Err(SessionError::Unavailable)
        ));
        assert!(matches!(
            validate_forward_route(true, true, true, false),
            Err(SessionError::Unavailable)
        ));
        assert!(matches!(
            validate_forward_route(true, false, true, true),
            Err(SessionError::Unavailable)
        ));
    }
}

/// Reconcile one known Saved Messages document, without sending any new message.
#[command("telegram:verify-publication")]
pub async fn verify_publication(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    transfer_id: i64,
    message_id: Option<i32>,
    #[arg(long)] direct: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::{
        telegram::provider,
        transfers::durable::{self, UploadId},
    };
    require_terminal()?;
    let binding = provider::read(user_id, UploadId::from_db(transfer_id)?)
        .await?
        .filter(|b| b.session_id == session_id)
        .ok_or(SessionError::Identity)?;
    let snapshot = durable::read_finalization(user_id, binding.transfer).await?;
    let message_id = message_id
        .or(snapshot.telegram_message_id)
        .ok_or(SessionError::Identity)?;
    if message_id <= 0 || snapshot.telegram_message_id.is_some_and(|known| known != message_id) {
        return Err(SessionError::Identity.into());
    }
    if !console.confirm("Read and verify this existing Telegram message against the recorded upload intent? No new message will be sent.").default(false).await? {return Ok(());}
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        runtime.verify_publication(binding, message_id).await
    }
    .await;
    runtime.shutdown().await?;
    let locator = result?;
    console.success(format!(
        "Verified existing message {} against the durable SHA-256 intent.",
        locator.message_id
    ));
    Ok(())
}

/// Read-only remote evidence audit for an existing referenced verified object.
#[command("telegram:audit-storage")]
pub async fn audit_storage(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    object_id: i64,
    #[arg(long)] full: bool,
    #[arg(long)] record: bool,
    #[arg(long)] direct: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::{telegram::provider, transfers::durable::UploadId};
    require_terminal()?;
    let binding = provider::read(user_id, UploadId::from_db(object_id)?)
        .await?
        .filter(|b| b.session_id == session_id)
        .ok_or(SessionError::Identity)?;
    if !console
        .confirm(if full {
            "Read and hash up to 64 MiB of the recorded Telegram document? No upload or deletion."
        } else {
            "Inspect the recorded Telegram document metadata? No upload or deletion."
        })
        .default(false)
        .await?
    {
        return Ok(());
    }
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        if record {
            crate::support::catalog::audit_history::record_remote(
                user_id,
                object_id,
                full,
                runtime.audit_storage(binding, full),
            )
            .await
        } else {
            runtime.audit_storage(binding, full).await
        }
    }
    .await;
    runtime.shutdown().await?;
    console.line(format!(
        "Remote audit object={object_id}: {:?}. Observation only; no repair performed.",
        result?
    ));
    Ok(())
}

/// Reconstruct a missing verified local source; never overwrite existing bytes.
#[command("telegram:recover-source")]
pub async fn recover_source(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    object_id: i64,
    #[arg(long)] cache: bool,
    #[arg(long)] corrupt: bool,
    #[arg(long)] direct: bool,
    config: laravel::config::Section<crate::config::SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::{
        telegram::provider,
        transfers::durable::{UploadId, spool::RecoveryTarget},
    };
    require_terminal()?;
    let binding = provider::read(user_id, UploadId::from_db(object_id)?)
        .await?
        .filter(|b| b.session_id == session_id)
        .ok_or(SessionError::Identity)?;
    if !console.confirm(if corrupt {"Reserve extra quota and preserve the damaged file in quarantine, then install verified content (up to 64 MiB)? No remote deletion or publication."} else {"Reconstruct the missing reserved local file from verified Telegram content (up to 64 MiB)? Existing files will never be overwritten."}).default(false).await?{return Ok(());}
    let spool = config.open()?;
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        runtime
            .recover_missing_source(
                &spool,
                binding,
                if cache {
                    RecoveryTarget::Cache
                } else {
                    RecoveryTarget::Spool
                },
                corrupt,
            )
            .await
    }
    .await;
    runtime.shutdown().await?;
    result?;
    console.success("Verified source restored. Re-run the storage audit to resolve the incident.");
    Ok(())
}

/// Explicitly settle one purged object. Reconciliation is read-only and never resends.
#[command("telegram:settle-deletion")]
pub async fn settle_deletion(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    object_id: i64,
    #[arg(long)] reconcile: bool,
    #[arg(long)] direct: bool,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::{
        telegram::{deletion::Mode, provider},
        transfers::durable::UploadId,
    };
    use laravel::db;
    require_terminal()?;
    let binding = provider::read(user_id, UploadId::from_db(object_id)?)
        .await?
        .filter(|b| b.session_id == session_id)
        .ok_or(SessionError::Identity)?;
    let expected = if reconcile { "needs_review" } else { "pending" };
    if db::query!("SELECT EXISTS(SELECT 1 FROM storage_object_deletion_requests WHERE object_id={object_id} AND user_id={user_id} AND state={expected} AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()))").scalar::<bool>().await?!=Some(true){
        return Err(SessionError::Unavailable.into());
    }
    let prompt = if reconcile {
        "Check absence of the previously dispatched message? No deletion will be sent."
    } else {
        "Permanently delete the exact verified Saved Messages document for this purged object? This cannot be undone."
    };
    if !console.confirm(prompt).default(false).await? {
        return Ok(());
    }
    let spool = spool_config.open()?;
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        runtime
            .settle_deletion(
                &spool,
                binding,
                if reconcile { Mode::Reconcile } else { Mode::Dispatch },
            )
            .await
    }
    .await;
    runtime.shutdown().await?;
    result?;
    console.success("Provider message absence verified. Local reclamation is scheduled separately.");
    Ok(())
}

/// Prepare an isolated local application user and pending personal QA session.
#[command("telegram:qa-prepare")]
pub async fn qa_prepare(#[arg(long)] confirm: bool, console: &mut Console) -> laravel::Result<()> {
    use crate::models::User;
    use laravel::{db, model::create};
    require_qa_database().await?;
    if !confirm {
        return Err(laravel::abort_with(
            400,
            "Explicit --confirm required for local QA setup.",
        ));
    }
    let (user_id, session_id) = db::transaction(async |_| {
        let nonce = db::query!("SELECT gen_random_uuid()::text")
            .scalar::<String>()
            .await?
            .ok_or(SessionError::Unavailable)?;
        let password = db::query!("SELECT gen_random_uuid()::text || gen_random_uuid()::text")
            .scalar::<String>()
            .await?
            .ok_or(SessionError::Unavailable)?;
        let email = format!("telegram-qa-{nonce}@example.invalid");
        let user = create!(User {
            name: "Telegram live QA",
            email: &email,
            password: &password
        })
        .await?;
        let user_id = i64::try_from(user.id).map_err(|_| SessionError::Unavailable)?;
        let session_id = registry::create(user_id, ConnectionKind::Personal).await?;
        Ok::<_, laravel::Error>((user_id, session_id))
    })
    .await?;
    console.success(format!(
        "Local QA user {user_id}, pending Telegram session {session_id}. No Telegram connection made."
    ));
    Ok(())
}

async fn require_qa_database() -> laravel::Result<()> {
    use laravel::db;
    if !laravel::config().app.env.is_local() {
        return Err(laravel::abort_with(403, "Live QA commands require APP_ENV=local."));
    }
    let valid = db::query!("SELECT current_database()='roxi_storage' AND current_user='roxifile_rust'")
        .scalar::<bool>()
        .await?;
    if valid != Some(true) {
        return Err(laravel::abort_with(
            403,
            "Live QA requires the dedicated local database and role.",
        ));
    }
    Ok(())
}

/// Authenticate a dedicated QA account and exercise a bounded real MTProto upload.
/// This drives the durable TUS ingress service directly, not the HTTP endpoint.
#[command("telegram:qa-live")]
pub async fn qa_live(
    user_id: i64,
    session_id: i64,
    api_id: i32,
    #[arg(long)] direct: bool,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    tus_config: laravel::config::Section<crate::config::TusProtocol>,
    console: &mut Console,
) -> laravel::Result<()> {
    require_terminal()?;
    validate_live_qa(user_id, session_id, &tus_config).await?;
    let spool = spool_config.open()?;
    if !console.confirm("Use a dedicated Telegram QA account? This will publish one synthetic 1 MiB + 17 byte document to its Saved Messages and download-verify it. Nothing will be deleted.").default(false).await? {return Ok(());}
    let proxy = proxy_prompt(console, direct).await?;
    let mut runtime = Runtime::start(user_id, session_id, api_id, proxy, direct).await?;
    let result = async {
        authenticate(&mut runtime, ConnectionKind::Personal, console).await?;
        run_live_fixture(&mut runtime, &spool, user_id, session_id, console).await
    }
    .await;
    runtime.shutdown().await?;
    result
}

async fn validate_live_qa(
    user_id: i64,
    session_id: i64,
    tus_config: &crate::config::TusProtocol,
) -> laravel::Result<()> {
    use laravel::db;
    require_qa_database().await?;
    let qa_user=db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE id={user_id} AND name='Telegram live QA' AND email LIKE 'telegram-qa-%@example.invalid')").scalar::<bool>().await?;
    let info = registry::info(user_id, session_id).await?;
    let used = db::query!("SELECT EXISTS(SELECT 1 FROM upload_transfers WHERE user_id={user_id})")
        .scalar::<bool>()
        .await?;
    if qa_user != Some(true)
        || used != Some(false)
        || info.kind != ConnectionKind::Personal
        || info.owned
        || info.state == registry::SessionState::Invalidated
    {
        return Err(laravel::abort_with(
            403,
            "Use an unused local QA user and its dedicated personal session; inspect prior attempts instead of replaying them.",
        ));
    }
    tus_config.validate()?;
    if tus_config.part_size_bytes != 524288
        || tus_config.max_file_bytes < 1048593
        || tus_config.provider_part_limit < 3
        || tus_config.parallel_parts < 2
    {
        return Err(laravel::abort_with(
            400,
            "QA fixture requires 512 KiB parts, at least three provider parts and a two-part window.",
        ));
    }
    Ok(())
}

/// Run the bounded QA fixture with an already authorized configured Roxi session.
#[command("telegram:roxi-qa-live")]
pub async fn roxi_qa_live(
    user_id: i64,
    session_id: i64,
    #[arg(long)] confirm: bool,
    login: laravel::config::Section<crate::config::TelegramLogin>,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    tus_config: laravel::config::Section<crate::config::TusProtocol>,
    console: &mut Console,
) -> laravel::Result<()> {
    validate_live_qa(user_id, session_id, &tus_config).await?;
    if !confirm || registry::info(user_id, session_id).await?.state != registry::SessionState::Authorized {
        return Err(laravel::abort_with(
            403,
            "Explicit --confirm and an already authorized QA session are required.",
        ));
    }
    let spool = spool_config.open()?;
    let mut runtime = Runtime::start(user_id, session_id, login.api_id, Some(login.proxy_url.clone()), false).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        run_live_fixture(&mut runtime, &spool, user_id, session_id, console).await
    }
    .await;
    runtime.shutdown().await?;
    result
}

async fn run_live_fixture(
    runtime: &mut Runtime,
    spool: &crate::support::transfers::durable::spool::Spool,
    user_id: i64,
    session_id: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::{
        telegram::provider,
        transfers::{
            ByteCount, FileSize,
            durable::{self, pipeline::TickOutcome, spool::TusReservationOptions},
        },
    };
    use laravel::db;
    use sha2::{Digest, Sha256};
    use std::{num::NonZeroU32, time::Instant};
    const PART: usize = 524288;
    const SIZE: usize = 2 * PART + 17;
    let data: Vec<u8> = (0..SIZE)
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 8)) % 251) as u8)
        .collect();
    let expected = Sha256::digest(&data);
    let expected_hex: String = expected.iter().map(|b| format!("{b:02x}")).collect();
    let nz = |n| NonZeroU32::new(n).expect("positive fixture limit");
    let binding = db::transaction(async |_| {
        let (public_id, _) = spool
            .reserve_tus(
                user_id,
                FileSize::new(SIZE as u64)?,
                nz(PART as u32),
                nz(3),
                nz(2),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(user_id, &public_id).await?.id;
        provider::bind(user_id, id, session_id).await
    })
    .await?;
    let id = binding.transfer;
    console.info(format!(
        "QA transfer {} created; DC {}; expected SHA-256 {}",
        id.get(),
        binding.dc_id,
        expected_hex
    ));
    let started = Instant::now();
    for (offset, chunk) in [(0, &data[..PART]), (PART, &data[PART..])] {
        let ingress = durable::acquire_ingress(user_id, id, 60).await?;
        let result = spool
            .append_ingress(&ingress, ByteCount::new(offset as u64)?, chunk.to_vec())
            .await;
        durable::release_ingress(&ingress).await?;
        result?;
        let report = runtime.forward(spool, binding, nz(2)).await?;
        let end = offset + chunk.len();
        let wanted = if end == SIZE {
            TickOutcome::ReadyToPublish
        } else {
            TickOutcome::Progress
        };
        console.line(format!(
            "Transfer {}: {:?}; ingress={}, confirmed={}",
            id.get(),
            report.outcome,
            report.progress.ingress.get(),
            report.progress.confirmed.get()
        ));
        if report.outcome != wanted
            || report.progress.ingress.get() != end as u64
            || report.progress.confirmed.get() != end as u64
        {
            return Err(laravel::abort_with(
                409,
                "QA forwarding did not reach expected durable checkpoint; retained for review.",
            ));
        }
        if end < SIZE {
            console.success("Early forwarding proven: first remote ACK committed before ingress completion.");
        }
    }
    let locator = runtime.publish(spool, binding).await?;
    let key = id.get();
    let row=db::query!("SELECT state,verified_bytes,verified_digest,spool_state FROM upload_transfers WHERE id={key} AND user_id={user_id}").select_one().await?.ok_or(SessionError::Unavailable)?;
    if row.try_get::<String>("state")? != "completed"
        || row.try_get::<Option<i64>>("verified_bytes")? != Some(SIZE as i64)
        || row.try_get::<Option<Vec<u8>>>("verified_digest")?.as_deref() != Some(expected.as_slice())
        || row.try_get::<String>("spool_state")? != "retained"
    {
        return Err(laravel::abort_with(
            409,
            "QA final evidence mismatch; inspect durable transfer.",
        ));
    }
    console.success(format!("LIVE provider QA passed: transfer {}, message {}, {} bytes, SHA-256 {}, elapsed {:.2}s. Source and Telegram message retained.",id.get(),locator.message_id,SIZE,expected_hex,started.elapsed().as_secs_f64()));
    Ok(())
}

/// Authenticate the configured Roxi account in a separate local Grammers session.
#[command("telegram:roxi-auth")]
pub async fn roxi_auth(
    user_id: i64,
    session_id: i64,
    #[arg(long)] confirm: bool,
    login: laravel::config::Section<crate::config::TelegramLogin>,
    console: &mut Console,
) -> laravel::Result<()> {
    require_qa_database().await?;
    require_terminal()?;
    if !confirm {
        return Err(laravel::abort_with(400, "Explicit --confirm required."));
    }
    let info = registry::info(user_id, session_id).await?;
    if info.kind != ConnectionKind::Personal
        || info.owned
        || info.state == registry::SessionState::Invalidated
        || login.api_id <= 0
        || login.api_hash.len() != 32
        || !login.api_hash.bytes().all(|b| b.is_ascii_hexdigit())
        || !login
            .phone
            .strip_prefix('+')
            .is_some_and(|s| (7..=15).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
        || !login.proxy_url.starts_with("socks5://")
    {
        return Err(laravel::abort_with(
            400,
            "Session or configured Telegram login settings are invalid.",
        ));
    }
    let mut runtime = Runtime::start(user_id, session_id, login.api_id, Some(login.proxy_url.clone()), false).await?;
    let result = async {
        match runtime.restore().await? {
            AuthOutcome::Authorized(account) => Ok(account),
            AuthOutcome::NotAuthorized => {
                console.info("Requesting a Telegram login code for the configured Roxi account...");
                let outcome = runtime.request_code(&login.phone, &login.api_hash).await?;
                if outcome == AuthOutcome::CodeRequired {
                    tracing::info!(target:"roxifile_login", user_id, session_id, "Telegram login challenge received");
                    console.success("Telegram accepted the code request. Enter the code in this terminal.");
                }
                finish_challenge(&mut runtime, outcome, console).await
            }
            _ => Err(SessionError::Identity.into()),
        }
    }
    .await;
    runtime.shutdown().await?;
    let account = result?;
    tracing::info!(target:"roxifile_login", user_id, session_id, "Telegram authorization saved");
    console.success(format!(
        "Telegram authorization verified for account {account}. Independent session saved."
    ));
    Ok(())
}

/// Bounded local same-session ABBA comparison. All messages and source spools are retained.
#[command("telegram:roxi-bench")]
pub async fn roxi_bench(
    user_id: i64,
    session_id: i64,
    #[arg(long)] confirm: bool,
    /// Run one concurrent ingress/RPC fixture instead of the four staged trials.
    #[arg(long)]
    overlap: bool,
    login: laravel::config::Section<crate::config::TelegramLogin>,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    tus_config: laravel::config::Section<crate::config::TusProtocol>,
    console: &mut Console,
) -> laravel::Result<()> {
    use laravel::db;
    require_qa_database().await?;
    let qa=db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE id={user_id} AND name='Telegram live QA' AND email LIKE 'telegram-qa-%@example.invalid') AND NOT EXISTS(SELECT 1 FROM upload_transfers WHERE user_id={user_id} AND state<>'completed')").scalar::<bool>().await?;
    let info = registry::info(user_id, session_id).await?;
    tus_config.validate()?;
    if !confirm
        || qa != Some(true)
        || info.state != registry::SessionState::Authorized
        || info.kind != ConnectionKind::Personal
        || info.owned
        || tus_config.part_size_bytes != 524288
        || tus_config.max_file_bytes < 2097152
        || tus_config.parallel_parts < 4
        || tus_config.provider_part_limit < 4
    {
        return Err(laravel::abort_with(
            403,
            "Bounded benchmark requires explicit confirmation, completed prior QA work and an authorized local QA session.",
        ));
    }
    let spool = spool_config.open()?;
    let mut runtime = Runtime::start(user_id, session_id, login.api_id, Some(login.proxy_url.clone()), false).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        // Same deterministic high-entropy payload for all four trials.
        use sha2::{Digest, Sha256};
        let mut data = Vec::with_capacity(2 * 1024 * 1024);
        for counter in 0_u64..65536 {
            data.extend_from_slice(&Sha256::digest(counter.to_be_bytes()));
        }
        let expected = Sha256::digest(&data);
        let widths: &[u32] = if overlap { &[4] } else { &[1, 4, 4, 1] };
        for (index, width) in widths.iter().copied().enumerate() {
            console.info(format!(
                "Benchmark trial {} width {}: 2 MiB, home DC {}",
                index + 1,
                width,
                runtime.forwarding_dc()?
            ));
            bench_trial(
                &mut runtime,
                &spool,
                user_id,
                session_id,
                &data,
                expected.as_slice(),
                width,
                index + 1,
                overlap,
                console,
            )
            .await?;
        }
        Ok::<(), laravel::Error>(())
    }
    .await;
    runtime.shutdown().await?;
    result
}

#[allow(clippy::too_many_arguments)]
async fn bench_trial(
    runtime: &mut Runtime,
    spool: &crate::support::transfers::durable::spool::Spool,
    user_id: i64,
    session_id: i64,
    data: &[u8],
    expected: &[u8],
    width: u32,
    trial: usize,
    overlap: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::support::{
        telegram::provider,
        transfers::{
            FileSize,
            durable::{self, pipeline::TickOutcome, spool::TusReservationOptions},
        },
    };
    use laravel::db;
    use std::{num::NonZeroU32, time::Instant};
    let nz = |n| NonZeroU32::new(n).expect("positive benchmark limit");
    let started = Instant::now();
    let binding = db::transaction(async |_| {
        let (public_id, _) = spool
            .reserve_tus(
                user_id,
                FileSize::new(data.len() as u64)?,
                nz(524288),
                nz(4),
                nz(width),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(user_id, &public_id).await?.id;
        provider::bind(user_id, id, session_id).await
    })
    .await?;
    let id = binding.transfer;
    let ingress_started = Instant::now();
    let forward_started;
    let ingress_seconds;
    if overlap {
        bench_append(spool, user_id, id, 0, &data[..524288]).await?;
        forward_started = Instant::now();
        // Keep the worker's first part RPC in flight while an independent
        // ingress lease writes and commits the rest. No shared transaction.
        let (report, ingress_result) = tokio::join!(runtime.forward(spool, binding, nz(width)), async {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            bench_append(spool, user_id, id, 524288, &data[524288..1572864]).await?;
            bench_append(spool, user_id, id, 1572864, &data[1572864..]).await?;
            Ok::<f64, laravel::Error>(ingress_started.elapsed().as_secs_f64())
        },);
        ingress_seconds = ingress_result?;
        let report = report?;
        if report.outcome != TickOutcome::Progress || report.progress.confirmed.get() != 524288 {
            return Err(laravel::abort_with(
                409,
                "Unexpected overlap checkpoint; inspect durable transfer.",
            ));
        }
        console.line(format!(
            "Overlap initial tick confirmed {}; ingress now {}",
            report.progress.confirmed.get(),
            report.progress.ingress.get()
        ));
    } else {
        for (index, chunk) in data.chunks(1024 * 1024).enumerate() {
            bench_append(spool, user_id, id, index * 1024 * 1024, chunk).await?;
        }
        ingress_seconds = ingress_started.elapsed().as_secs_f64();
        forward_started = Instant::now();
    }
    let mut ready = false;
    for _ in 0..4 {
        let report = runtime.forward(spool, binding, nz(width)).await?;
        match report.outcome {
            TickOutcome::ReadyToPublish => {
                ready = true;
                break;
            }
            TickOutcome::Progress => {}
            _ => {
                return Err(laravel::abort_with(
                    409,
                    "Benchmark stopped; transfer needs inspection.",
                ));
            }
        }
    }
    if !ready {
        return Err(laravel::abort_with(409, "Benchmark exceeded bounded forwarding ticks."));
    }
    let upload_seconds = forward_started.elapsed().as_secs_f64();
    let publish_started = Instant::now();
    let locator = runtime.publish(spool, binding).await?;
    let publish_verify_seconds = publish_started.elapsed().as_secs_f64();
    let key = id.get();
    let row=db::query!("SELECT state,verified_bytes,verified_digest,spool_state FROM upload_transfers WHERE id={key} AND user_id={user_id}").select_one().await?.ok_or(SessionError::Unavailable)?;
    if row.try_get::<String>("state")? != "completed"
        || row.try_get::<Option<i64>>("verified_bytes")? != Some(data.len() as i64)
        || row.try_get::<Option<Vec<u8>>>("verified_digest")?.as_deref() != Some(expected)
        || row.try_get::<String>("spool_state")? != "retained"
    {
        return Err(SessionError::Identity.into());
    }
    console.line(format!("BENCH_RESULT {}",serde_json::json!({"mode":if overlap {"overlap"} else {"staged"},"trial":trial,"width":width,"transfer_id":key,"message_id":locator.message_id,"bytes":data.len(),"dc":binding.dc_id,"ingress_seconds":ingress_seconds,"upload_seconds":upload_seconds,"upload_mib_s":data.len() as f64/1048576.0/upload_seconds,"publish_verify_seconds":publish_verify_seconds,"total_seconds":started.elapsed().as_secs_f64(),"sha256_verified":true})));
    Ok(())
}

async fn bench_append(
    spool: &crate::support::transfers::durable::spool::Spool,
    user_id: i64,
    id: crate::support::transfers::durable::UploadId,
    offset: usize,
    chunk: &[u8],
) -> laravel::Result<()> {
    use crate::support::transfers::{ByteCount, durable};
    let started = std::time::Instant::now();
    let lease = durable::acquire_ingress(user_id, id, 60).await?;
    let result = spool
        .append_ingress(&lease, ByteCount::new(offset as u64)?, chunk.to_vec())
        .await;
    durable::release_ingress(&lease).await?;
    let progress = result?;
    tracing::info!(target:"roxifile_bench",transfer_id=id.get(),offset,bytes=chunk.len(),ingress=progress.ingress.get(),confirmed=progress.confirmed.get(),seconds=started.elapsed().as_secs_f64(),"ingress chunk committed");
    Ok(())
}

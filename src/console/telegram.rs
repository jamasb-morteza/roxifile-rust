//! Local operator commands; secret inputs never appear in CLI arguments.
use crate::domains::telegram::actions::qa;
use crate::domains::telegram::{
    registry::{self, ConnectionKind, SessionError},
    runtime::{AuthOutcome, Runtime},
};
#[cfg(test)]
use crate::domains::transfers::services::worker::supervisor_cooldown;
use crate::domains::transfers::services::worker::{ForwardRun, run_forward_session, supervise_transfers};
use laravel::console::{Console, command};
use std::io::IsTerminal;

/// Create a pending personal or bot Telegram session for an application user.
#[command("telegram:session-create")]
pub async fn create_session(
    user_id: i64,
    #[arg(long)] bot: bool,
    /// Experimental immutable protected upload mode: contents or contents_and_metadata.
    #[arg(long)]
    protected_mode: Option<String>,
    console: &mut Console,
) -> laravel::Result<()> {
    let kind = if bot {
        ConnectionKind::Bot
    } else {
        ConnectionKind::Personal
    };
    let id = match protected_mode.as_deref() {
        None => registry::create(user_id, kind).await?,
        Some("contents") if !bot => {
            registry::create_protected(user_id, registry::ProtectedUploadMode::Contents).await?
        }
        Some("contents_and_metadata") if !bot => {
            registry::create_protected(user_id, registry::ProtectedUploadMode::ContentsAndMetadata).await?
        }
        Some(_) => return Err(SessionError::Unavailable.into()),
    };
    console.success(format!("Pending session: {id}"));
    Ok(())
}

/// Inspect the local session registry without accessing Telegram or decrypting a session.
#[command("telegram:session-status")]
pub async fn session_status(user_id: i64, session_id: i64, console: &mut Console) -> laravel::Result<()> {
    let info = registry::info(user_id, session_id).await?;
    let circuit = crate::domains::telegram::circuit::inspect(user_id, session_id).await?;
    console.line(format!(
        "Session {}: {:?}, {:?}, owned={}, heartbeat={:?}, fence={}, authentication_required={}, invalid_session={}, dc_migration_required={}, migration_target_dc={:?}, circuit={:?}, failures={}, cooldown_ms={}, cooldown_reason={:?}, flood_ms={}",
        info.id,
        info.kind,
        info.state,
        info.owned,
        info.ownership_health,
        info.fence,
        info.authentication_required,
        info.invalid_session,
        info.dc_migration_required,
        info.migration_target_dc,
        circuit.state,
        circuit.failure_count,
        circuit.cooldown_remaining_ms,
        circuit.cooldown_reason,
        circuit.flood_remaining_ms
    ));
    Ok(())
}

/// Explicitly reset a session's circuit breaker without bypassing FloodWait or quarantine gates.
#[command("telegram:session-circuit-reset")]
async fn reset_session_circuit(
    user_id: i64,
    session_id: i64,
    #[arg(long)] confirm: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if !confirm {
        return Err(laravel::abort_with(400, "Pass --confirm to reset the session circuit."));
    }
    let status = crate::domains::telegram::circuit::manual_reset(user_id, session_id, user_id, Some("cli")).await?;
    console.success(format!(
        "Session {} circuit reset: state={:?}, flood_remaining_ms={}",
        session_id, status.state, status.flood_remaining_ms
    ));
    Ok(())
}

/// Clear a stale local sender reservation only after original kernel lock proof.
#[command("telegram:session-recover")]
async fn recover_session(
    user_id: i64,
    session_id: i64,
    fence: i64,
    #[arg(long)] confirm: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if !confirm {
        return Err(SessionError::Unavailable.into());
    }
    let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
    registry::recover_stale_local(&spool, user_id, session_id, fence).await?;
    console.success("Stale local session fenced; no remote request or transfer replay performed.");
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

/// Authorize a personal storage connection using its assigned proxy and configured application credentials.
#[command("telegram:connect")]
pub async fn connect(
    user_id: i64,
    session_id: i64,
    login: laravel::config::Section<crate::config::TelegramLogin>,
    console: &mut Console,
) -> laravel::Result<()> {
    require_terminal()?;
    let info = registry::info(user_id, session_id).await?;
    if info.kind != ConnectionKind::Personal
        || info.owned
        || info.state == registry::SessionState::Invalidated
        || login.api_id <= 0
        || login.api_hash.len() != 32
        || !login.api_hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(laravel::abort_with(
            400,
            "Session or configured Telegram application credentials are invalid.",
        ));
    }
    let route = crate::domains::networking::proxy_registry::assigned(user_id, session_id).await?;
    if !console
        .confirm("Authorize this personal Telegram connection using its assigned proxy?")
        .default(false)
        .await?
    {
        return Ok(());
    }
    let mut runtime = Runtime::start(user_id, session_id, login.api_id, Some(route.route.into_url()), false).await?;
    let result = async {
        match runtime.restore_interactive().await? {
            AuthOutcome::Authorized(account) => Ok(account),
            AuthOutcome::NotAuthorized => {
                let phone = console
                    .password("Phone number in international format")
                    .required(true)
                    .await?;
                let outcome = runtime.request_code(&phone, &login.api_hash).await?;
                finish_challenge(&mut runtime, outcome, console).await
            }
            _ => Err(SessionError::Identity.into()),
        }
    }
    .await;
    runtime.shutdown().await?;
    let _account = result?;
    console.success("Telegram connection authorized and saved.");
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
    match runtime.restore_interactive().await? {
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
    use crate::domains::{
        networking::{proxy::ProxyFile, proxy_registry},
        telegram::registry::SessionState,
    };
    use std::num::NonZeroU32;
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
    if info.state != SessionState::Authorized {
        return Err(SessionError::Identity.into());
    }
    if confirmation_required(assume_yes)
        && !console
            .confirm(if download {
            "Process committed uploads and requested read-only Telegram downloads for this session? Publication requires --publish."
        } else if publish {
            "Forward and publish complete uploads to the configured Telegram destination, then download-verify?"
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
    let active_route = if assigned_proxy {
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
    run_forward_session(
        ForwardRun {
            user_id,
            session_id,
            api_id,
            direct,
            assigned_proxy,
            active_route,
            proxy,
            control: control.as_ref(),
            width,
            adaptive,
            once,
            publish,
            download,
            download_width,
            bulk_kib_per_second,
            slice: None,
            stop: None,
        },
        &spool,
        &shutdown,
        |message| console.line(message),
    )
    .await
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
    fn flood_wait_releases_supervisor_slot_without_extra_error_cooldown() {
        use super::supervisor_cooldown;
        use crate::domains::telegram::publication::RemoteReadError;
        assert_eq!(supervisor_cooldown(&Ok(())), 1);
        assert_eq!(supervisor_cooldown(&Err(RemoteReadError::RateLimited(120).into())), 0);
        assert_eq!(supervisor_cooldown(&Err(SessionError::Remote.into())), 30);
        assert_eq!(
            supervisor_cooldown(&Err(crate::domains::telegram::rpc::ProviderEvidenceUnstored.into())),
            30
        );
    }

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
    use crate::domains::{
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
    use crate::domains::{telegram::provider, transfers::durable::UploadId};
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
            crate::domains::storage::audit_history::record_remote(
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
    use crate::domains::{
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
    use crate::domains::{
        telegram::{deletion::Mode, provider},
        transfers::durable::UploadId,
    };
    require_terminal()?;
    let binding = provider::read(user_id, UploadId::from_db(object_id)?)
        .await?
        .filter(|b| b.session_id == session_id)
        .ok_or(SessionError::Identity)?;
    crate::domains::storage::actions::deletion::check_settlement_available(user_id, object_id, reconcile).await?;
    let prompt = if reconcile {
        "Check absence of the previously dispatched message? No deletion will be sent."
    } else {
        "Permanently delete the verified Telegram message for this purged object from its original chat? This cannot be undone."
    };
    if !console.confirm(prompt).default(false).await? {
        return Ok(());
    }
    let spool = spool_config.open()?;
    let proxy = proxy_prompt(console, direct).await?;
    let session_owner = provider::service_owner(binding).await?;
    provider::ensure_runtime_binding(binding, session_owner).await?;
    let mut runtime = Runtime::start(session_owner, session_id, api_id, proxy, direct).await?;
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
    qa::require_qa_database().await?;
    if !confirm {
        return Err(laravel::abort_with(
            400,
            "Explicit --confirm required for local QA setup.",
        ));
    }
    let (user_id, session_id) = qa::create_fixture_user().await?;
    console.success(format!(
        "Local QA user {user_id}, pending Telegram session {session_id}. No Telegram connection made."
    ));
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
    qa::validate_live_qa(user_id, session_id, &tus_config).await?;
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
    qa::validate_live_qa(user_id, session_id, &tus_config).await?;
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
    spool: &crate::domains::transfers::durable::spool::Spool,
    user_id: i64,
    session_id: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::domains::transfers::{
        ByteCount,
        durable::{self, pipeline::TickOutcome},
    };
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
    let binding = qa::reserve_fixture(spool, user_id, session_id, SIZE, nz(PART as u32), nz(3), nz(2)).await?;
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
    if !qa::verified_fixture(user_id, id, SIZE, expected.as_slice()).await? {
        return Err(laravel::abort_with(
            409,
            "QA final evidence mismatch; inspect durable transfer.",
        ));
    }
    console.success(format!("LIVE provider QA passed: transfer {}, message {}, {} bytes, SHA-256 {}, elapsed {:.2}s. Source and Telegram message retained.",id.get(),locator.message_id,SIZE,expected_hex,started.elapsed().as_secs_f64()));
    Ok(())
}

/// Non-destructive live dialog/history discovery, file_reference refresh, and GetFile chunk read QA.
#[command("telegram:roxi-discovery-qa")]
pub async fn roxi_discovery_qa(
    user_id: i64,
    session_id: i64,
    #[arg(long)] confirm: bool,
    #[arg(long)] allow_direct: bool,
    #[arg(long)] roundtrip: bool,
    login: laravel::config::Section<crate::config::TelegramLogin>,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    qa::require_qa_database().await?;
    let info = registry::info(user_id, session_id).await?;
    if !confirm || info.state != registry::SessionState::Authorized {
        return Err(laravel::abort_with(
            403,
            "Explicit --confirm and an already authorized QA session are required.",
        ));
    }
    let spool = spool_config.open()?;
    let proxy = (!allow_direct).then(|| login.proxy_url.clone());
    let restore_started = std::time::Instant::now();
    let mut runtime = Runtime::start(user_id, session_id, login.api_id, proxy, allow_direct).await?;
    let result = async {
        if !matches!(runtime.restore().await?, AuthOutcome::Authorized(_)) {
            return Err(SessionError::Identity.into());
        }
        let restore_ms = restore_started.elapsed().as_millis();
        let home_dc = runtime.forwarding_dc().unwrap_or(0);

        if roundtrip {
            run_live_fixture(&mut runtime, &spool, user_id, session_id, console).await?;
        }

        let dialogs_started = std::time::Instant::now();
        let dialogs = runtime
            .list_dialogs(10, 0, None, None)
            .await
            .map_err(|e| e.into_laravel_error())?;
        let dialogs_ms = dialogs_started.elapsed().as_millis();

        let history_started = std::time::Instant::now();
        let history = runtime
            .list_messages("saved_messages", "me", 10, None, None)
            .await
            .map_err(|e| e.into_laravel_error())?;
        let history_ms = history_started.elapsed().as_millis();
        let doc_count = history.messages.iter().filter(|m| m.raw_locator.is_some()).count();

        let mut summary = format!(
            "LIVE discovery QA passed (home_dc={home_dc}, restore_ms={restore_ms}): dialogs={}, has_more={}, dialogs_ms={dialogs_ms}; saved_messages_scanned={}, doc_messages={doc_count}, history_ms={history_ms}",
            dialogs.data.len(),
            dialogs.has_more,
            history.messages.len(),
        );

        if let Some(mut loc) = history.messages.iter().find_map(|m| m.raw_locator.clone()) {
            let ref_started = std::time::Instant::now();
            let refreshed = runtime
                .refresh_document_reference("saved_messages", "me", loc.message_id, loc.document_id)
                .await
                .map_err(|e| e.into_laravel_error())?;
            let refresh_ms = ref_started.elapsed().as_millis();
            loc.file_reference = refreshed.file_reference;
            loc.access_hash = refreshed.access_hash;
            loc.dc_id = refreshed.dc_id;

            let read_started = std::time::Instant::now();
            let chunk = runtime
                .read_document_chunk(&loc, 0, 4096)
                .await
                .map_err(|e| e.into_laravel_error())?;
            let read_ms = read_started.elapsed().as_millis();
            let chunk_sha = {
                use sha2::{Digest, Sha256};
                let digest = Sha256::digest(&chunk);
                digest.iter().take(6).map(|b| format!("{b:02x}")).collect::<String>()
            };
            summary.push_str(&format!(
                "; refresh_ref_bytes={}, refresh_ms={refresh_ms}; chunk_msg_id={}, chunk_dc={}, chunk_bytes={}, chunk_sha256_prefix={chunk_sha}, read_ms={read_ms}",
                loc.file_reference.len(),
                loc.message_id,
                loc.dc_id,
                chunk.len(),
            ));
        }

        console.success(summary);
        Ok::<(), laravel::Error>(())
    }
    .await;
    runtime.shutdown().await?;
    result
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
    qa::require_qa_database().await?;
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

/// Bounded local QA comparison; optional fresh-fixture cache rehydration retains Telegram content.
#[command("telegram:roxi-bench")]
pub async fn roxi_bench(
    user_id: i64,
    session_id: i64,
    #[arg(long)] confirm: bool,
    /// Run one concurrent ingress/RPC fixture instead of the four staged trials.
    #[arg(long)]
    overlap: bool,
    /// Run one staged 2 MiB fixture, then rehydrate and verify its cache from Telegram.
    #[arg(long)]
    verify_cache: bool,
    login: laravel::config::Section<crate::config::TelegramLogin>,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    tus_config: laravel::config::Section<crate::config::TusProtocol>,
    console: &mut Console,
) -> laravel::Result<()> {
    qa::require_qa_database().await?;
    let qa = qa::benchmark_user_eligible(user_id).await?;
    let info = registry::info(user_id, session_id).await?;
    tus_config.validate()?;
    if !confirm
        || (verify_cache && overlap)
        || (verify_cache && !tus_config.concurrency_monitoring)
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
        let widths: &[u32] = if overlap || verify_cache { &[4] } else { &[1, 4, 4, 1] };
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
                verify_cache,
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
    spool: &crate::domains::transfers::durable::spool::Spool,
    user_id: i64,
    session_id: i64,
    data: &[u8],
    expected: &[u8],
    width: u32,
    trial: usize,
    overlap: bool,
    verify_cache: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::domains::transfers::durable::pipeline::TickOutcome;
    use std::{num::NonZeroU32, time::Instant};
    let nz = |n| NonZeroU32::new(n).expect("positive benchmark limit");
    let started = Instant::now();
    let binding = qa::reserve_fixture(spool, user_id, session_id, data.len(), nz(524288), nz(4), nz(width)).await?;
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
    if !qa::verified_fixture(user_id, id, data.len(), expected).await? {
        return Err(SessionError::Identity.into());
    }
    console.line(format!("BENCH_RESULT {}",serde_json::json!({"mode":if overlap {"overlap"} else {"staged"},"trial":trial,"width":width,"transfer_id":key,"message_id":locator.message_id,"bytes":data.len(),"dc":binding.dc_id,"ingress_seconds":ingress_seconds,"upload_seconds":upload_seconds,"upload_mib_s":data.len() as f64/1048576.0/upload_seconds,"publish_verify_seconds":publish_verify_seconds,"total_seconds":started.elapsed().as_secs_f64(),"sha256_verified":true})));
    if verify_cache {
        let result = qa::verify_benchmark_cache(runtime, spool, binding, expected, data.len()).await?;
        console.line(format!("LIVE_CONCURRENCY_RESULT {result}"));
    }
    Ok(())
}

async fn bench_append(
    spool: &crate::domains::transfers::durable::spool::Spool,
    user_id: i64,
    id: crate::domains::transfers::durable::UploadId,
    offset: usize,
    chunk: &[u8],
) -> laravel::Result<()> {
    use crate::domains::transfers::{ByteCount, durable};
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

/// Automatically dispatch durable uploads for explicitly assigned Telegram sessions.
/// Run as a dedicated foreground service, alongside Laravel schedule:work.
#[command("telegram:supervise", long_running)]
pub async fn supervise(
    /// Explicit operator opt-in: allows verified publication to Saved Messages.
    #[arg(long)]
    confirm: bool,
    /// Maximum simultaneously restored accounts (1-4).
    #[arg(long, default_value_t = 2)]
    workers: usize,
    /// Maximum simultaneous upload parts per account (1-8).
    #[arg(long, default_value_t = 4)]
    width: u32,
    /// Also process requested remote download cache fills.
    #[arg(long)]
    download: bool,
    /// Opt in to adaptive part width.
    #[arg(long)]
    adaptive: bool,
    telegram: laravel::config::Section<crate::config::TelegramLogin>,
    spool_config: laravel::config::Section<crate::config::SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    use std::num::NonZeroU32;

    if !confirm || !(1..=4).contains(&workers) || telegram.api_id <= 0 {
        return Err(SessionError::Unavailable.into());
    }
    let width = NonZeroU32::new(width)
        .filter(|n| n.get() <= 8)
        .ok_or(SessionError::Unavailable)?;
    let spool = spool_config.open()?;
    let _admission = spool.lock_supervisor()?;
    let shutdown = console.trap_shutdown()?;
    supervise_transfers(
        &spool,
        &shutdown,
        telegram.api_id,
        workers,
        width,
        download,
        adaptive,
        |message| console.info(message),
    )
    .await
}

/// Deliver queued system notifications and OTP codes directly from the selected
/// administration Telegram account session using Grammers MTProto.
#[command("telegram:system-messages-worker", long_running)]
pub async fn system_messages_worker(
    /// Run a single drain pass and exit instead of polling continuously.
    #[arg(long)]
    once: bool,
    /// Allow direct MTProto connection without a proxy.
    #[arg(long)]
    direct: bool,
    /// Maximum messages claimed per batch (1-50).
    #[arg(long, default_value_t = 20)]
    batch: i64,
    telegram: laravel::config::Section<crate::config::TelegramLogin>,
    messaging: laravel::config::Section<crate::config::TelegramSystemMessaging>,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::domains::identity::system_messaging;
    use std::collections::BTreeMap;
    use std::time::Duration;

    if telegram.api_id <= 0 {
        return Err(SessionError::Unavailable.into());
    }
    let shutdown = console.trap_shutdown()?;
    let allow_direct = direct || messaging.allow_direct;

    loop {
        let claimed = system_messaging::claim_next_admin_messages(batch).await?;
        let mut by_session: BTreeMap<i64, Vec<_>> = BTreeMap::new();
        for msg in claimed {
            by_session.entry(msg.admin_telegram_session_id).or_default().push(msg);
        }

        for (session_id, messages) in by_session {
            let Some(owner_id) = system_messaging::admin_session_owner(session_id).await? else {
                for msg in messages {
                    system_messaging::mark_message_failed(
                        msg.id,
                        "Administration Telegram session is missing or unauthorized.",
                        false,
                    )
                    .await?;
                }
                continue;
            };

            let proxy = match crate::domains::networking::proxy_registry::assigned(owner_id, session_id).await {
                Ok(assigned) => Some(assigned.route.into_url()),
                Err(_) if !allow_direct && !telegram.proxy_url.trim().is_empty() => Some(telegram.proxy_url.clone()),
                Err(_) if allow_direct => None,
                Err(_) => {
                    for msg in messages {
                        system_messaging::mark_message_failed(
                            msg.id,
                            "No proxy or direct permission available for administration Telegram worker.",
                            true,
                        )
                        .await?;
                    }
                    continue;
                }
            };

            let mut runtime = Runtime::start(owner_id, session_id, telegram.api_id, proxy, allow_direct).await?;
            let eligible = system_messaging::admin_session_owner(session_id).await;
            if !matches!(eligible, Ok(Some(id)) if id == owner_id) {
                let _ = runtime.shutdown().await;
                eligible?;
                for msg in messages {
                    system_messaging::mark_message_failed(msg.id, "Administration session is unavailable.", false)
                        .await?;
                }
                continue;
            }
            let restore = runtime.restore().await;
            let Ok(AuthOutcome::Authorized(_)) = restore else {
                let reason = match restore {
                    Ok(_) => "Administration Telegram session requires re-authorization.".to_owned(),
                    Err(err) => err.to_string(),
                };
                for msg in messages {
                    system_messaging::mark_message_failed(msg.id, &reason, true).await?;
                }
                let _ = runtime.shutdown().await;
                continue;
            };

            for msg in messages {
                match runtime
                    .send_direct_message(
                        msg.recipient_username.as_deref(),
                        msg.recipient_telegram_user_id,
                        &msg.body,
                    )
                    .await
                {
                    Ok(()) => {
                        system_messaging::mark_message_sent(msg.id).await?;
                        console.info(format!("Delivered Telegram system message #{}", msg.id));
                    }
                    Err(err) => {
                        system_messaging::mark_message_failed(msg.id, &err.to_string(), true).await?;
                    }
                }
            }
            runtime.shutdown().await?;
        }

        if once || shutdown.is_requested() {
            break;
        }
        tokio::select! {
            _ = shutdown.wait() => break,
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
    Ok(())
}

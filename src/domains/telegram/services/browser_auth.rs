use crate::domains::telegram::dto::connections::BrowserAuthStep;

#[cfg(feature = "grammers-client")]
mod live {
    use super::BrowserAuthStep;
    use crate::config::{TelegramLogin, TelegramSystemMessaging};
    use crate::domains::networking::{proxy::ProxyRoute, proxy_registry};
    use crate::domains::telegram::services::runtime::{AuthOutcome, QrLoginOutcome, Runtime};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use ring::rand::{SecureRandom, SystemRandom};
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
        time::{Duration, Instant},
    };
    use tokio::sync::{mpsc, oneshot};

    const CHALLENGE_TTL: Duration = Duration::from_secs(300);
    const INITIAL_AUTH_TIMEOUT: Duration = Duration::from_secs(50);
    const MAX_ACTIVE_FLOWS: usize = 16;

    pub(crate) enum AuthCommand {
        SubmitCode {
            code: String,
            reply: oneshot::Sender<laravel::Result<AuthOutcome>>,
        },
        SubmitPassword {
            password: Vec<u8>,
            reply: oneshot::Sender<laravel::Result<AuthOutcome>>,
        },
        PollQr {
            reply: oneshot::Sender<laravel::Result<QrLoginOutcome>>,
        },
        Cancel {
            reply: oneshot::Sender<()>,
        },
    }

    struct ChallengeHandle {
        owner: i64,
        session_id: i64,
        expires_at: Instant,
        tx: mpsc::Sender<AuthCommand>,
    }

    struct Coordinator {
        flows: Mutex<HashMap<String, ChallengeHandle>>,
    }

    static COORDINATOR: OnceLock<Coordinator> = OnceLock::new();

    fn coordinator() -> &'static Coordinator {
        COORDINATOR.get_or_init(|| Coordinator {
            flows: Mutex::new(HashMap::new()),
        })
    }

    fn random_challenge_id() -> laravel::Result<String> {
        let mut bytes = [0u8; 16];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| laravel::abort_with(500, "Failed to generate authorization challenge."))?;
        let mut hex = String::with_capacity(11 + bytes.len() * 2);
        hex.push_str("rxtg_auth_");
        for byte in bytes {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{byte:02x}");
        }
        Ok(hex)
    }

    pub(crate) async fn resolve_runtime_params(
        owner: i64,
        session_id: i64,
    ) -> laravel::Result<(i32, String, Option<ProxyRoute>, bool)> {
        let login = laravel::config().section::<TelegramLogin>().clone();
        let messaging = laravel::config().section::<TelegramSystemMessaging>().clone();
        if login.api_id <= 0 || login.api_hash.trim().is_empty() {
            return Err(laravel::abort_with(
                503,
                "Telegram application credentials (TELEGRAM_APP_ID / TELEGRAM_API_HASH) are not configured.",
            ));
        }
        let proxy_url = match proxy_registry::optional_assigned(owner, session_id).await {
            Ok(Some(assigned)) => Some(assigned.route),
            Ok(None) if messaging.allow_direct => None,
            Err(_) => {
                return Err(laravel::abort_with(
                    422,
                    "No enabled proxy is available for this Telegram connection.",
                ));
            }
            Ok(None) => {
                return Err(laravel::abort_with(
                    422,
                    "Assign a proxy route to this Telegram connection (or enable direct connections) first.",
                ));
            }
        };
        let direct = messaging.allow_direct && proxy_url.is_none();
        Ok((login.api_id, login.api_hash, proxy_url, direct))
    }

    fn step_without_qr(
        status: &'static str,
        challenge_id: Option<String>,
        account_id: Option<String>,
    ) -> BrowserAuthStep {
        BrowserAuthStep {
            status,
            challenge_id,
            account_id,
            qr_login_url: None,
            qr_expires_at: None,
        }
    }

    fn map_qr_outcome(outcome: QrLoginOutcome, challenge_id: &str) -> BrowserAuthStep {
        match outcome {
            QrLoginOutcome::Token { token, expires_at } => BrowserAuthStep {
                status: "qr_required",
                challenge_id: Some(challenge_id.to_owned()),
                account_id: None,
                qr_login_url: Some(format!("tg://login?token={}", URL_SAFE_NO_PAD.encode(token))),
                qr_expires_at: Some(expires_at),
            },
            QrLoginOutcome::PasswordRequired => {
                step_without_qr("password_required", Some(challenge_id.to_owned()), None)
            }
            QrLoginOutcome::Authorized(account) => step_without_qr("authorized", None, Some(account.to_string())),
        }
    }

    fn reserve_flow_slot(owner: i64) -> laravel::Result<()> {
        let mut guard = coordinator()
            .flows
            .lock()
            .map_err(|_| laravel::abort_with(500, "Telegram auth coordinator poisoned."))?;
        let now = Instant::now();
        guard.retain(|_, handle| handle.expires_at > now && !handle.tx.is_closed());
        if guard.values().any(|handle| handle.owner == owner) {
            return Err(laravel::abort_with(
                409,
                "Another Telegram authorization is already in progress. Complete or cancel it first.",
            ));
        }
        if guard.len() >= MAX_ACTIVE_FLOWS {
            return Err(laravel::abort_with(
                503,
                "Too many concurrent Telegram authorizations in progress. Try again shortly.",
            ));
        }
        Ok(())
    }

    fn map_outcome(outcome: AuthOutcome, challenge_id: Option<&str>) -> laravel::Result<BrowserAuthStep> {
        match outcome {
            AuthOutcome::CodeRequired => Ok(step_without_qr("code_required", challenge_id.map(str::to_owned), None)),
            AuthOutcome::PasswordRequired => Ok(step_without_qr(
                "password_required",
                challenge_id.map(str::to_owned),
                None,
            )),
            AuthOutcome::InvalidCode => Ok(step_without_qr("invalid_code", challenge_id.map(str::to_owned), None)),
            AuthOutcome::InvalidPassword => Ok(step_without_qr(
                "invalid_password",
                challenge_id.map(str::to_owned),
                None,
            )),
            AuthOutcome::Authorized(account) => Ok(step_without_qr("authorized", None, Some(account.to_string()))),
            AuthOutcome::SignUpRequired => Ok(step_without_qr("sign_up_required", None, None)),
            AuthOutcome::NotAuthorized => Err(laravel::abort_with(409, "Telegram session is not authorized.")),
        }
    }

    pub async fn start_phone_login(owner: i64, session_id: i64, phone: String) -> laravel::Result<BrowserAuthStep> {
        reserve_flow_slot(owner)?;

        let (api_id, api_hash, proxy_url, allow_direct) = resolve_runtime_params(owner, session_id).await?;
        let challenge_id = random_challenge_id()?;
        let (tx, mut rx) = mpsc::channel::<AuthCommand>(4);
        let (init_tx, init_rx) = oneshot::channel::<laravel::Result<AuthOutcome>>();
        let (abort_tx, abort_rx) = oneshot::channel::<()>();

        let cid_for_task = challenge_id.clone();
        let expires_at = Instant::now() + CHALLENGE_TTL;
        {
            let mut guard = coordinator()
                .flows
                .lock()
                .map_err(|_| laravel::abort_with(500, "Telegram auth coordinator poisoned."))?;
            if guard.values().any(|handle| handle.owner == owner) {
                return Err(laravel::abort_with(
                    409,
                    "Another Telegram authorization is already in progress. Complete or cancel it first.",
                ));
            }
            guard.insert(
                challenge_id.clone(),
                ChallengeHandle {
                    owner,
                    session_id,
                    expires_at,
                    tx: tx.clone(),
                },
            );
        }

        if let Err(error) = laravel::task::background(async move {
            let mut runtime =
                match Runtime::start_for_browser_auth(owner, session_id, api_id, proxy_url, allow_direct).await {
                    Ok(rt) => rt,
                    Err(error) => {
                        let _ = init_tx.send(Err(error));
                        if let Ok(mut guard) = coordinator().flows.lock() {
                            guard.remove(&cid_for_task);
                        }
                        return Ok(());
                    }
                };

            let initial_fut = async {
                if runtime.has_persisted_checkpoint() {
                    runtime.prepare_pending_login().await?;
                    match runtime.restore().await {
                        Ok(AuthOutcome::Authorized(account)) => Ok(AuthOutcome::Authorized(account)),
                        Ok(AuthOutcome::NotAuthorized) => runtime.request_code(&phone, &api_hash).await,
                        Ok(other) => Ok(other),
                        Err(error) => Err(error),
                    }
                } else {
                    runtime.request_code(&phone, &api_hash).await
                }
            };
            let initial = tokio::select! {
                _ = abort_rx => None,
                res = initial_fut => Some(res),
            };
            let (keep_open, delivered) = match initial {
                Some(res) => {
                    let keep = matches!(res, Ok(AuthOutcome::CodeRequired));
                    (keep, init_tx.send(res).is_ok())
                }
                None => (false, false),
            };

            let mut cancelled = None;
            if keep_open && delivered {
                let deadline = tokio::time::Instant::from_std(expires_at);
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(deadline) => break,
                        cmd = rx.recv() => {
                            match cmd {
                                Some(AuthCommand::SubmitCode { code, reply }) => {
                                    let outcome = runtime.submit_code(&code).await;
                                    let terminal = !matches!(
                                        outcome,
                                        Ok(AuthOutcome::PasswordRequired | AuthOutcome::InvalidCode)
                                    );
                                    let _ = reply.send(outcome);
                                    if terminal {
                                        break;
                                    }
                                }
                                Some(AuthCommand::SubmitPassword { password, reply }) => {
                                    let outcome = runtime.submit_password(&password).await;
                                    let terminal = !matches!(outcome, Ok(AuthOutcome::InvalidPassword));
                                    let _ = reply.send(outcome);
                                    if terminal {
                                        break;
                                    }
                                }
                                Some(AuthCommand::PollQr { reply }) => {
                                    let _ = reply.send(Err(laravel::abort_with(
                                        409,
                                        "Active authorization challenge is not a QR login.",
                                    )));
                                }
                                Some(AuthCommand::Cancel { reply }) => {
                                    cancelled = Some(reply);
                                    break;
                                }
                                None => break,
                            }
                        }
                    }
                }
            }

            if let Ok(mut guard) = coordinator().flows.lock() {
                guard.remove(&cid_for_task);
            }
            if let Err(error) = runtime.shutdown_browser_auth().await {
                tracing::warn!(session_id, "Telegram browser auth runtime shutdown error: {error}");
            }
            if let Some(reply) = cancelled {
                let _ = reply.send(());
            }
            Ok(())
        }) {
            if let Ok(mut guard) = coordinator().flows.lock() {
                guard.remove(&challenge_id);
            }
            return Err(error);
        }

        let outcome = match tokio::time::timeout(INITIAL_AUTH_TIMEOUT, init_rx).await {
            Ok(Ok(res)) => res?,
            Ok(Err(_)) => {
                return Err(laravel::abort_with(
                    502,
                    "Telegram authorization task terminated unexpectedly.",
                ));
            }
            Err(_) => {
                let _ = abort_tx.send(());
                if let Ok(mut guard) = coordinator().flows.lock() {
                    guard.remove(&challenge_id);
                }
                return Err(laravel::abort_with(
                    504,
                    "Timed out connecting to Telegram through the assigned proxy route. Check proxy diagnostics and try again.",
                ));
            }
        };
        map_outcome(outcome, Some(&challenge_id))
    }

    pub async fn start_qr_login(owner: i64, session_id: i64) -> laravel::Result<BrowserAuthStep> {
        reserve_flow_slot(owner)?;
        let (api_id, api_hash, proxy_url, allow_direct) = resolve_runtime_params(owner, session_id).await?;
        let challenge_id = random_challenge_id()?;
        let (tx, mut rx) = mpsc::channel::<AuthCommand>(4);
        let (init_tx, init_rx) = oneshot::channel::<laravel::Result<QrLoginOutcome>>();
        let (abort_tx, abort_rx) = oneshot::channel::<()>();

        let cid_for_task = challenge_id.clone();
        let expires_at = Instant::now() + CHALLENGE_TTL;
        {
            let mut guard = coordinator()
                .flows
                .lock()
                .map_err(|_| laravel::abort_with(500, "Telegram auth coordinator poisoned."))?;
            if guard.values().any(|handle| handle.owner == owner) {
                return Err(laravel::abort_with(
                    409,
                    "Another Telegram authorization is already in progress. Complete or cancel it first.",
                ));
            }
            guard.insert(
                challenge_id.clone(),
                ChallengeHandle {
                    owner,
                    session_id,
                    expires_at,
                    tx,
                },
            );
        }

        if let Err(error) = laravel::task::background(async move {
            let mut runtime =
                match Runtime::start_for_browser_auth(owner, session_id, api_id, proxy_url, allow_direct).await {
                    Ok(rt) => rt,
                    Err(error) => {
                        let _ = init_tx.send(Err(error));
                        if let Ok(mut guard) = coordinator().flows.lock() {
                            guard.remove(&cid_for_task);
                        }
                        return Ok(());
                    }
                };

            let initial_fut = async {
                if runtime.has_persisted_checkpoint() {
                    runtime.prepare_pending_login().await?;
                    match runtime.restore().await {
                        Ok(AuthOutcome::Authorized(account)) => Ok(QrLoginOutcome::Authorized(account)),
                        Ok(AuthOutcome::NotAuthorized) => runtime.export_qr_login(&api_hash).await,
                        Ok(_) => Err(laravel::abort_with(409, "Unexpected Telegram session restore outcome.")),
                        Err(error) => Err(error),
                    }
                } else {
                    runtime.export_qr_login(&api_hash).await
                }
            };
            let initial = tokio::select! {
                _ = abort_rx => None,
                res = initial_fut => Some(res),
            };
            let (keep_open, delivered) = match initial {
                Some(res) => {
                    let keep = matches!(res, Ok(QrLoginOutcome::Token { .. } | QrLoginOutcome::PasswordRequired));
                    (keep, init_tx.send(res).is_ok())
                }
                None => (false, false),
            };

            let mut cancelled = None;
            if keep_open && delivered {
                let deadline = tokio::time::Instant::from_std(expires_at);
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(deadline) => break,
                        cmd = rx.recv() => {
                            match cmd {
                                Some(AuthCommand::PollQr { reply }) => {
                                    let outcome = runtime.export_qr_login(&api_hash).await;
                                    let keep = matches!(outcome, Ok(QrLoginOutcome::Token { .. } | QrLoginOutcome::PasswordRequired));
                                    let _ = reply.send(outcome);
                                    if !keep {
                                        break;
                                    }
                                }
                                Some(AuthCommand::SubmitPassword { password, reply }) => {
                                    let outcome = runtime.submit_password(&password).await;
                                    let terminal = !matches!(outcome, Ok(AuthOutcome::InvalidPassword));
                                    let _ = reply.send(outcome);
                                    if terminal {
                                        break;
                                    }
                                }
                                Some(AuthCommand::SubmitCode { reply, .. }) => {
                                    let _ = reply.send(Err(laravel::abort_with(
                                        409,
                                        "Active authorization challenge is QR login, not phone code.",
                                    )));
                                }
                                Some(AuthCommand::Cancel { reply }) => {
                                    cancelled = Some(reply);
                                    break;
                                }
                                None => break,
                            }
                        }
                    }
                }
            }

            if let Ok(mut guard) = coordinator().flows.lock() {
                guard.remove(&cid_for_task);
            }
            if let Err(error) = runtime.shutdown_browser_auth().await {
                tracing::warn!(session_id, "Telegram QR auth runtime shutdown error: {error}");
            }
            if let Some(reply) = cancelled {
                let _ = reply.send(());
            }
            Ok(())
        }) {
            if let Ok(mut guard) = coordinator().flows.lock() {
                guard.remove(&challenge_id);
            }
            return Err(error);
        }

        let outcome = match tokio::time::timeout(INITIAL_AUTH_TIMEOUT, init_rx).await {
            Ok(Ok(res)) => res?,
            Ok(Err(_)) => {
                return Err(laravel::abort_with(
                    502,
                    "Telegram QR authorization task terminated unexpectedly.",
                ));
            }
            Err(_) => {
                let _ = abort_tx.send(());
                if let Ok(mut guard) = coordinator().flows.lock() {
                    guard.remove(&challenge_id);
                }
                return Err(laravel::abort_with(
                    504,
                    "Timed out connecting to Telegram through the assigned proxy route. Check proxy diagnostics and try again.",
                ));
            }
        };
        Ok(map_qr_outcome(outcome, &challenge_id))
    }

    pub async fn poll_qr_login(owner: i64, session_id: i64, challenge_id: &str) -> laravel::Result<BrowserAuthStep> {
        let tx = lookup_sender(owner, session_id, challenge_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(AuthCommand::PollQr { reply: reply_tx })
            .await
            .map_err(|_| laravel::abort_with(410, "Telegram QR challenge expired. Start again."))?;
        let outcome = reply_rx
            .await
            .map_err(|_| laravel::abort_with(410, "Telegram QR challenge ended."))??;
        Ok(map_qr_outcome(outcome, challenge_id))
    }

    pub async fn submit_code(
        owner: i64,
        session_id: i64,
        challenge_id: &str,
        code: String,
    ) -> laravel::Result<BrowserAuthStep> {
        let tx = lookup_sender(owner, session_id, challenge_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(AuthCommand::SubmitCode { code, reply: reply_tx })
            .await
            .map_err(|_| laravel::abort_with(410, "Telegram authorization challenge expired. Start again."))?;
        let outcome = reply_rx
            .await
            .map_err(|_| laravel::abort_with(410, "Telegram authorization challenge ended."))??;
        map_outcome(outcome, Some(challenge_id))
    }

    pub async fn submit_password(
        owner: i64,
        session_id: i64,
        challenge_id: &str,
        password: Vec<u8>,
    ) -> laravel::Result<BrowserAuthStep> {
        let tx = lookup_sender(owner, session_id, challenge_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(AuthCommand::SubmitPassword {
            password,
            reply: reply_tx,
        })
        .await
        .map_err(|_| laravel::abort_with(410, "Telegram authorization challenge expired. Start again."))?;
        let outcome = reply_rx
            .await
            .map_err(|_| laravel::abort_with(410, "Telegram authorization challenge ended."))??;
        map_outcome(outcome, Some(challenge_id))
    }

    pub async fn cancel_challenge(owner: i64, session_id: i64, challenge_id: &str) -> laravel::Result<()> {
        let tx = {
            let mut guard = coordinator()
                .flows
                .lock()
                .map_err(|_| laravel::abort_with(500, "Telegram auth coordinator poisoned."))?;
            let Some(handle) = guard.get(challenge_id) else {
                return Ok(());
            };
            if handle.owner != owner || handle.session_id != session_id {
                return Err(laravel::abort(404));
            }
            guard.remove(challenge_id).map(|h| h.tx)
        };
        if let Some(tx) = tx {
            let (reply_tx, reply_rx) = oneshot::channel();
            if tx.send(AuthCommand::Cancel { reply: reply_tx }).await.is_ok() {
                let _ = reply_rx.await;
            }
        }
        Ok(())
    }

    pub async fn cancel_session_challenges(owner: i64, session_id: i64) -> laravel::Result<()> {
        let senders: Vec<mpsc::Sender<AuthCommand>> = {
            let mut guard = coordinator()
                .flows
                .lock()
                .map_err(|_| laravel::abort_with(500, "Telegram auth coordinator poisoned."))?;
            let keys: Vec<String> = guard
                .iter()
                .filter(|(_, handle)| handle.owner == owner && handle.session_id == session_id)
                .map(|(key, _)| key.clone())
                .collect();
            keys.into_iter()
                .filter_map(|key| guard.remove(&key).map(|h| h.tx))
                .collect()
        };
        for tx in senders {
            let (reply_tx, reply_rx) = oneshot::channel();
            if tx.send(AuthCommand::Cancel { reply: reply_tx }).await.is_ok() {
                let _ = reply_rx.await;
            }
        }
        Ok(())
    }

    pub async fn sign_in_bot(owner: i64, session_id: i64, token: String) -> laravel::Result<BrowserAuthStep> {
        let (api_id, api_hash, proxy_url, allow_direct) = resolve_runtime_params(owner, session_id).await?;
        let (done_tx, done_rx) = oneshot::channel::<laravel::Result<AuthOutcome>>();
        let (abort_tx, abort_rx) = oneshot::channel::<()>();
        laravel::task::background(async move {
            let mut runtime =
                match Runtime::start_for_browser_auth(owner, session_id, api_id, proxy_url, allow_direct).await {
                    Ok(rt) => rt,
                    Err(error) => {
                        let _ = done_tx.send(Err(error));
                        return Ok(());
                    }
                };
            let result = tokio::select! {
                _ = abort_rx => None,
                res = async {
                    if runtime.has_persisted_checkpoint() {
                        match runtime.restore().await {
                            Ok(AuthOutcome::Authorized(account)) => Ok(AuthOutcome::Authorized(account)),
                            Ok(AuthOutcome::NotAuthorized) => runtime.sign_in_bot(&token, &api_hash).await,
                            Ok(other) => Ok(other),
                            Err(error) => Err(error),
                        }
                    } else {
                        runtime.sign_in_bot(&token, &api_hash).await
                    }
                } => Some(res),
            };
            let shutdown_res = runtime.shutdown_browser_auth().await;
            if let Some(res) = result {
                let outcome = match res {
                    Ok(v) => shutdown_res.map(|()| v),
                    Err(e) => Err(e),
                };
                let _ = done_tx.send(outcome);
            }
            Ok(())
        })?;
        let outcome = match tokio::time::timeout(INITIAL_AUTH_TIMEOUT, done_rx).await {
            Ok(Ok(res)) => res?,
            Ok(Err(_)) => return Err(laravel::abort_with(500, "Telegram bot auth task panicked.")),
            Err(_) => {
                let _ = abort_tx.send(());
                return Err(laravel::abort_with(
                    504,
                    "Timed out connecting to Telegram through the assigned proxy route. Check proxy diagnostics and try again.",
                ));
            }
        };
        map_outcome(outcome, None)
    }

    pub async fn logout_session(owner: i64, session_id: i64) -> laravel::Result<bool> {
        let (api_id, _api_hash, proxy_url, allow_direct) = match resolve_runtime_params(owner, session_id).await {
            Ok(params) => params,
            Err(_) => return Ok(false),
        };
        let (done_tx, done_rx) = oneshot::channel::<laravel::Result<bool>>();
        laravel::task::background(async move {
            let res = async {
                let mut runtime =
                    Runtime::start_for_browser_auth(owner, session_id, api_id, proxy_url, allow_direct).await?;
                match runtime.restore().await {
                    Ok(AuthOutcome::Authorized(_)) => {
                        runtime.logout().await?;
                        Ok(true)
                    }
                    Ok(_) => {
                        let _ = runtime.shutdown().await;
                        Ok(false)
                    }
                    Err(error) => {
                        let _ = runtime.shutdown().await;
                        Err(error)
                    }
                }
            }
            .await;
            let _ = done_tx.send(res);
            Ok(())
        })?;
        done_rx
            .await
            .map_err(|_| laravel::abort_with(500, "Telegram logout task panicked."))?
    }

    fn lookup_sender(owner: i64, session_id: i64, challenge_id: &str) -> laravel::Result<mpsc::Sender<AuthCommand>> {
        let mut guard = coordinator()
            .flows
            .lock()
            .map_err(|_| laravel::abort_with(500, "Telegram auth coordinator poisoned."))?;
        let now = Instant::now();
        guard.retain(|_, handle| handle.expires_at > now && !handle.tx.is_closed());
        let handle = guard
            .get(challenge_id)
            .ok_or_else(|| laravel::abort_with(410, "Telegram authorization challenge expired or unknown."))?;
        if handle.owner != owner || handle.session_id != session_id {
            return Err(laravel::abort(404));
        }
        Ok(handle.tx.clone())
    }

    pub fn has_active_challenge(owner: i64, session_id: i64, challenge_id: &str) -> bool {
        let trimmed = challenge_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Ok(mut guard) = coordinator().flows.lock() else {
            return false;
        };
        let now = Instant::now();
        guard.retain(|_, handle| handle.expires_at > now && !handle.tx.is_closed());
        guard
            .get(trimmed)
            .is_some_and(|handle| handle.owner == owner && handle.session_id == session_id)
    }

    #[cfg(test)]
    pub(crate) fn insert_test_challenge(
        owner: i64,
        session_id: i64,
        challenge_id: &str,
        tx: mpsc::Sender<AuthCommand>,
    ) {
        let mut guard = coordinator().flows.lock().unwrap();
        guard.insert(
            challenge_id.to_owned(),
            ChallengeHandle {
                owner,
                session_id,
                expires_at: Instant::now() + CHALLENGE_TTL,
                tx,
            },
        );
    }

    #[cfg(test)]
    pub(crate) fn remove_test_challenge(challenge_id: &str) {
        if let Ok(mut guard) = coordinator().flows.lock() {
            guard.remove(challenge_id);
        }
    }
}

#[cfg(not(feature = "grammers-client"))]
mod stub {
    use super::BrowserAuthStep;

    pub async fn start_phone_login(_owner: i64, _session_id: i64, _phone: String) -> laravel::Result<BrowserAuthStep> {
        Err(laravel::abort_with(
            503,
            "Live MTProto authentication requires compiling with the `grammers-client` feature.",
        ))
    }

    pub async fn submit_code(
        _owner: i64,
        _session_id: i64,
        _challenge_id: &str,
        _code: String,
    ) -> laravel::Result<BrowserAuthStep> {
        Err(laravel::abort_with(
            503,
            "Live MTProto authentication requires compiling with the `grammers-client` feature.",
        ))
    }

    pub async fn submit_password(
        _owner: i64,
        _session_id: i64,
        _challenge_id: &str,
        _password: Vec<u8>,
    ) -> laravel::Result<BrowserAuthStep> {
        Err(laravel::abort_with(
            503,
            "Live MTProto authentication requires compiling with the `grammers-client` feature.",
        ))
    }

    pub async fn sign_in_bot(_owner: i64, _session_id: i64, _token: String) -> laravel::Result<BrowserAuthStep> {
        Err(laravel::abort_with(
            503,
            "Live MTProto authentication requires compiling with the `grammers-client` feature.",
        ))
    }

    pub async fn start_qr_login(_owner: i64, _session_id: i64) -> laravel::Result<BrowserAuthStep> {
        Err(laravel::abort_with(
            503,
            "Live MTProto authentication requires compiling with the `grammers-client` feature.",
        ))
    }

    pub async fn poll_qr_login(_owner: i64, _session_id: i64, _challenge_id: &str) -> laravel::Result<BrowserAuthStep> {
        Err(laravel::abort_with(
            503,
            "Live MTProto authentication requires compiling with the `grammers-client` feature.",
        ))
    }

    pub async fn cancel_challenge(_owner: i64, _session_id: i64, _challenge_id: &str) -> laravel::Result<()> {
        Ok(())
    }

    pub async fn cancel_session_challenges(_owner: i64, _session_id: i64) -> laravel::Result<()> {
        Ok(())
    }

    pub async fn logout_session(_owner: i64, _session_id: i64) -> laravel::Result<bool> {
        Ok(false)
    }

    pub fn has_active_challenge(_owner: i64, _session_id: i64, _challenge_id: &str) -> bool {
        false
    }
}

pub fn is_live_engine_enabled() -> bool {
    cfg!(feature = "grammers-client")
}

pub fn has_active_challenge(owner: i64, session_id: i64, challenge_id: &str) -> bool {
    #[cfg(feature = "grammers-client")]
    {
        live::has_active_challenge(owner, session_id, challenge_id)
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::has_active_challenge(owner, session_id, challenge_id)
    }
}

pub fn valid_phone_format(value: &str) -> bool {
    value
        .strip_prefix('+')
        .is_some_and(|digits| (7..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
}

pub fn valid_bot_token_format(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.len() <= 512 && trimmed.contains(':') && !trimmed.chars().any(char::is_whitespace)
}

pub async fn start_phone_login(owner: i64, session_id: i64, phone: String) -> laravel::Result<BrowserAuthStep> {
    if !valid_phone_format(&phone) {
        return Err(laravel::abort_with(
            422,
            "Phone number must use international E.164 format (e.g. +989121234567).",
        ));
    }
    #[cfg(feature = "grammers-client")]
    {
        live::start_phone_login(owner, session_id, phone).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::start_phone_login(owner, session_id, phone).await
    }
}

pub async fn submit_code(
    owner: i64,
    session_id: i64,
    challenge_id: &str,
    code: String,
) -> laravel::Result<BrowserAuthStep> {
    let clean_code = code.trim().to_owned();
    if clean_code.is_empty() || clean_code.len() > 12 || !clean_code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(laravel::abort_with(422, "Verification code must be 1 to 12 digits."));
    }
    if challenge_id.trim().is_empty() {
        return Err(laravel::abort_with(422, "Challenge identifier is required."));
    }
    #[cfg(feature = "grammers-client")]
    {
        live::submit_code(owner, session_id, challenge_id.trim(), clean_code).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::submit_code(owner, session_id, challenge_id.trim(), clean_code).await
    }
}

pub async fn submit_password(
    owner: i64,
    session_id: i64,
    challenge_id: &str,
    password: Vec<u8>,
) -> laravel::Result<BrowserAuthStep> {
    if password.is_empty() || password.len() > 1024 {
        return Err(laravel::abort_with(422, "Two-step password is required."));
    }
    if challenge_id.trim().is_empty() {
        return Err(laravel::abort_with(422, "Challenge identifier is required."));
    }
    #[cfg(feature = "grammers-client")]
    {
        live::submit_password(owner, session_id, challenge_id.trim(), password).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::submit_password(owner, session_id, challenge_id.trim(), password).await
    }
}

pub async fn sign_in_bot(owner: i64, session_id: i64, token: String) -> laravel::Result<BrowserAuthStep> {
    let clean = token.trim().to_owned();
    if !valid_bot_token_format(&clean) {
        return Err(laravel::abort_with(422, "Bot token format is invalid."));
    }
    #[cfg(feature = "grammers-client")]
    {
        live::sign_in_bot(owner, session_id, clean).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::sign_in_bot(owner, session_id, clean).await
    }
}

pub async fn start_qr_login(owner: i64, session_id: i64) -> laravel::Result<BrowserAuthStep> {
    #[cfg(feature = "grammers-client")]
    {
        live::start_qr_login(owner, session_id).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::start_qr_login(owner, session_id).await
    }
}

pub async fn poll_qr_login(owner: i64, session_id: i64, challenge_id: &str) -> laravel::Result<BrowserAuthStep> {
    if challenge_id.trim().is_empty() {
        return Err(laravel::abort_with(422, "Challenge identifier is required."));
    }
    #[cfg(feature = "grammers-client")]
    {
        live::poll_qr_login(owner, session_id, challenge_id.trim()).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::poll_qr_login(owner, session_id, challenge_id.trim()).await
    }
}

pub async fn cancel_challenge(owner: i64, session_id: i64, challenge_id: &str) -> laravel::Result<()> {
    #[cfg(feature = "grammers-client")]
    {
        live::cancel_challenge(owner, session_id, challenge_id.trim()).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::cancel_challenge(owner, session_id, challenge_id.trim()).await
    }
}

pub async fn cancel_session_challenges(owner: i64, session_id: i64) -> laravel::Result<()> {
    #[cfg(feature = "grammers-client")]
    {
        live::cancel_session_challenges(owner, session_id).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::cancel_session_challenges(owner, session_id).await
    }
}

pub async fn logout_session(owner: i64, session_id: i64) -> laravel::Result<bool> {
    #[cfg(feature = "grammers-client")]
    {
        live::logout_session(owner, session_id).await
    }
    #[cfg(not(feature = "grammers-client"))]
    {
        stub::logout_session(owner, session_id).await
    }
}

#[cfg(feature = "grammers-client")]
pub(crate) use live::resolve_runtime_params;

#[cfg(all(test, feature = "grammers-client"))]
pub(crate) use live::{AuthCommand, insert_test_challenge, remove_test_challenge};

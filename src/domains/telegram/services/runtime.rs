//! Internal runtime. The session owner remains reserved until the sender pool is
//! proven stopped; dropping a runtime is not proof of shutdown.
use super::{
    proxy::ProxyRoute,
    registry::{self, ConnectionKind, SessionError},
    session::PostgresSession,
};
use grammers_client::{
    Client, SenderPool, SignInError,
    client::{LoginToken, PasswordToken},
    sender::{ConnectionParams, NoRetries},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::task::JoinHandle;

const RPC_DEADLINE: Duration = Duration::from_secs(45);
const MAX_AUTH_ATTEMPTS: u8 = 5;
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ROUTE_RECONNECTS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthOutcome {
    CodeRequired,
    PasswordRequired,
    InvalidCode,
    InvalidPassword,
    Authorized(i64),
    NotAuthorized,
    SignUpRequired,
}

enum Challenge {
    Idle,
    Code(LoginToken),
    Password(PasswordToken),
    Verified(i64),
    Blocked,
}

pub struct Runtime {
    session: Arc<PostgresSession>,
    client: Client,
    runner: Option<JoinHandle<()>>,
    sender_joined: bool,
    route_reconnects: u8,
    heartbeat: JoinHandle<()>,
    ownership_failed: Arc<AtomicBool>,
    evidence_unstored: AtomicBool,
    challenge: Challenge,
    attempts: u8,
    api_id: i32,
    proxied: bool,
}

impl Runtime {
    /// Start from a dedicated command/job, outside an enclosing DB transaction.
    /// No default direct connection: the caller must select a trusted route.
    pub async fn start(
        user_id: i64,
        id: i64,
        api_id: i32,
        proxy_url: Option<String>,
        allow_direct: bool,
    ) -> laravel::Result<Self> {
        Self::start_inner(user_id, id, api_id, proxy_url, allow_direct, false).await
    }

    pub(in crate::domains::telegram) async fn start_for_browser_auth(
        user_id: i64,
        id: i64,
        api_id: i32,
        proxy_url: Option<String>,
        allow_direct: bool,
    ) -> laravel::Result<Self> {
        Self::start_inner(user_id, id, api_id, proxy_url, allow_direct, true).await
    }

    async fn start_inner(
        user_id: i64,
        id: i64,
        api_id: i32,
        proxy_url: Option<String>,
        allow_direct: bool,
        allow_request_context: bool,
    ) -> laravel::Result<Self> {
        if api_id <= 0 || (!allow_direct && proxy_url.is_none()) {
            return Err(SessionError::Unavailable.into());
        }
        let proxy_url = proxy_url
            .as_deref()
            .map(ProxyRoute::parse)
            .transpose()?
            .map(ProxyRoute::into_url);
        let context = laravel::context::Context::current().ok_or(SessionError::Unavailable)?;
        if !allow_request_context && context.is_request() {
            return Err(SessionError::Unavailable.into());
        }
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let session = Arc::new(PostgresSession::open_guarded(user_id, id, &spool).await?);
        let proxied = proxy_url.is_some();
        let (client, runner) = Self::sender(&session, api_id, proxy_url);
        let ownership_failed = Arc::new(AtomicBool::new(false));
        let heartbeat = Self::spawn_heartbeat(session.clone(), ownership_failed.clone(), HEARTBEAT_INTERVAL);
        Ok(Self {
            session,
            client,
            runner: Some(runner),
            sender_joined: false,
            route_reconnects: 0,
            heartbeat,
            ownership_failed,
            evidence_unstored: AtomicBool::new(false),
            challenge: Challenge::Idle,
            attempts: 0,
            api_id,
            proxied,
        })
    }

    fn spawn_heartbeat(session: Arc<PostgresSession>, failed: Arc<AtomicBool>, interval: Duration) -> JoinHandle<()> {
        laravel::task::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                if !matches!(
                    tokio::time::timeout(HEARTBEAT_TIMEOUT, registry::heartbeat(session.lease())).await,
                    Ok(Ok(()))
                ) {
                    failed.store(true, Ordering::Release);
                    tracing::warn!(
                        session_id = session.lease().id(),
                        "Telegram ownership heartbeat failed; new work fenced"
                    );
                    break;
                }
            }
        })
    }

    /// Check persisted ownership at every logical RPC boundary, not per byte.
    /// Once uncertain, this runtime cannot resume even if the DB recovers.
    pub async fn check_ownership(&mut self) -> laravel::Result<()> {
        let valid = tokio::time::timeout(
            HEARTBEAT_TIMEOUT,
            super::rpc::ensure_valid_session(self.session.lease().user_id(), self.session.lease().id()),
        )
        .await;
        if let Ok(Err(ref error)) = valid
            && error.downcast_ref::<super::rpc::InvalidSession>().is_some()
        {
            self.ownership_failed.store(true, Ordering::Release);
            self.challenge = Challenge::Blocked;
            return Err(super::rpc::InvalidSession.into());
        }
        if !matches!(valid, Ok(Ok(())))
            || self.ownership_failed.load(Ordering::Acquire)
            || self.heartbeat.is_finished()
            || self.runner.as_ref().is_none_or(|runner| runner.is_finished())
            || !matches!(
                tokio::time::timeout(HEARTBEAT_TIMEOUT, registry::check_current(self.session.lease())).await,
                Ok(Ok(()))
            )
        {
            self.ownership_failed.store(true, Ordering::Release);
            self.challenge = Challenge::Blocked;
            self.client.disconnect();
            return Err(SessionError::Unavailable.into());
        }
        match tokio::time::timeout(
            HEARTBEAT_TIMEOUT,
            super::rpc::ensure_dc_route(self.session.lease().user_id(), self.session.lease().id()),
        )
        .await
        {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) if error.downcast_ref::<super::rpc::DcMigrationRequired>().is_some() => {
                self.challenge = Challenge::Blocked;
                Err(error)
            }
            _ => {
                self.ownership_failed.store(true, Ordering::Release);
                self.challenge = Challenge::Blocked;
                self.client.disconnect();
                Err(SessionError::Unavailable.into())
            }
        }
    }

    fn sender(session: &Arc<PostgresSession>, api_id: i32, proxy_url: Option<String>) -> (Client, JoinHandle<()>) {
        let pool = SenderPool::with_configuration(
            session.clone(),
            api_id,
            ConnectionParams {
                proxy_url,
                retry_policy: Box::new(NoRetries),
                ..Default::default()
            },
        );
        let client = Client::new(pool.handle);
        let runner = laravel::task::spawn(pool.runner.run());
        // This runtime is for RPCs; update consumption is not enabled yet.
        drop(pool.updates);
        (client, runner)
    }

    fn checked_result<T>(&self, result: laravel::Result<T>) -> laravel::Result<T> {
        if let Err(error) = &result {
            if error.downcast_ref::<super::rpc::ProviderEvidenceUnstored>().is_some() {
                self.evidence_unstored.store(true, Ordering::Release);
                self.ownership_failed.store(true, Ordering::Release);
            } else if crate::domains::transfers::durable::database_failure(error) {
                self.ownership_failed.store(true, Ordering::Release);
            }
        }
        result
    }

    fn unstored_provider_evidence(&self) -> laravel::Error {
        self.evidence_unstored.store(true, Ordering::Release);
        self.ownership_failed.store(true, Ordering::Release);
        super::rpc::ProviderEvidenceUnstored.into()
    }

    async fn restore_failure(&self, error: grammers_client::InvocationError) -> laravel::Error {
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && let Some(migration) = super::rpc::dc_migration(rpc)
        {
            if let Err(_error) =
                super::rpc::record_dc_migration(self.session.lease().user_id(), self.session.lease().id(), migration)
                    .await
            {
                return self.unstored_provider_evidence();
            }
            return migration.into();
        }
        if let grammers_client::InvocationError::Session(inner) = &error
            && let Some(migration) = inner.downcast_ref::<super::registry::SessionError>()
            && matches!(migration, super::registry::SessionError::DcMigration)
        {
            return match super::rpc::ensure_dc_route(self.session.lease().user_id(), self.session.lease().id()).await {
                Err(error) => error,
                Ok(()) => super::rpc::DcMigrationRequired { target: None }.into(),
            };
        }
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && super::rpc::is_invalid_session(rpc)
        {
            if let Err(_error) =
                super::rpc::record_invalid_session(self.session.lease().user_id(), self.session.lease().id()).await
            {
                return self.unstored_provider_evidence();
            }
            return super::rpc::InvalidSession.into();
        }
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && let Some(seconds) = super::rpc::flood_seconds(rpc)
        {
            if let Err(_error) =
                super::flood::record(self.session.lease().user_id(), self.session.lease().id(), seconds).await
            {
                return self.unstored_provider_evidence();
            }
            return super::publication::RemoteReadError::RateLimited(seconds).into();
        }
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && super::rpc::is_authentication(rpc)
        {
            if self.session.lease().account_id().is_some()
                && let Err(_error) =
                    super::rpc::record_authentication(self.session.lease().user_id(), self.session.lease().id()).await
            {
                return self.unstored_provider_evidence();
            }
            return super::rpc::AuthenticationRequired.into();
        }
        self.restore_error(error).into()
    }
    async fn check_flood(&self) -> laravel::Result<()> {
        super::flood::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await
    }

    fn restore_error(&self, error: grammers_client::InvocationError) -> SessionError {
        if self.proxied && super::proxy::before_dispatch(&error) {
            SessionError::ProxyBeforeDispatch
        } else {
            SessionError::Remote
        }
    }

    /// Check the real authorized identity before exposing an account as usable.
    pub async fn restore(&mut self) -> laravel::Result<AuthOutcome> {
        self.restore_expected(None, false).await
    }

    pub(crate) async fn restore_interactive(&mut self) -> laravel::Result<AuthOutcome> {
        self.restore_expected(None, true).await
    }

    async fn restore_expected(
        &mut self,
        expected: Option<(i64, i32)>,
        interactive: bool,
    ) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        self.check_flood().await?;
        super::rpc::ensure_dc_route(self.session.lease().user_id(), self.session.lease().id()).await?;
        if !interactive {
            super::rpc::ensure_authenticated(self.session.lease().user_id(), self.session.lease().id()).await?;
        }
        if !matches!(self.challenge, Challenge::Idle) {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        // Grammers is_authorized() collapses all 401 responses to false.
        // Preserve the typed reply on registered accounts. A fresh pending
        // connection may still enter the existing interactive login flow.
        if self.session.lease().account_id().is_some() {
            if let Err(error) = tokio::time::timeout(
                RPC_DEADLINE,
                self.client
                    .invoke(&grammers_client::tl::functions::updates::GetState {}),
            )
            .await
            .map_err(|_| SessionError::Remote)?
            {
                return Err(self.restore_failure(error).await);
            }
        } else {
            let authorized = match tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
                .await
                .map_err(|_| SessionError::Remote)?
            {
                Ok(value) => value,
                Err(error) => return Err(self.restore_failure(error).await),
            };
            if !authorized {
                self.challenge = Challenge::Idle;
                return Ok(AuthOutcome::NotAuthorized);
            }
        }
        self.finish(expected).await
    }

    pub async fn request_code(&mut self, phone: &str, api_hash: &str) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if self.session.lease().kind() != ConnectionKind::Personal
            || self.session.lease().account_id().is_some()
            || !matches!(self.challenge, Challenge::Idle)
            || !valid_phone(phone)
            || !valid_hash(api_hash)
        {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        let authorized = match tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        if authorized {
            return Err(SessionError::Identity.into());
        }
        self.check_ownership().await?;
        let token = match tokio::time::timeout(RPC_DEADLINE, self.client.request_login_code(phone, api_hash))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        self.challenge = Challenge::Code(token);
        Ok(AuthOutcome::CodeRequired)
    }

    pub async fn submit_code(&mut self, code: &str) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if code.is_empty()
            || code.len() > 12
            || !code.bytes().all(|b| b.is_ascii_digit())
            || self.attempts >= MAX_AUTH_ATTEMPTS
        {
            return Err(SessionError::Unavailable.into());
        }
        let Challenge::Code(token) = std::mem::replace(&mut self.challenge, Challenge::Blocked) else {
            return Err(SessionError::Unavailable.into());
        };
        self.attempts += 1;
        match tokio::time::timeout(RPC_DEADLINE, self.client.sign_in(&token, code))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(_) => self.finish(None).await,
            Err(SignInError::PasswordRequired(token)) => {
                self.challenge = Challenge::Password(token);
                self.attempts = 0;
                Ok(AuthOutcome::PasswordRequired)
            }
            Err(SignInError::InvalidCode) => {
                self.challenge = Challenge::Code(token);
                Ok(AuthOutcome::InvalidCode)
            }
            Err(SignInError::SignUpRequired) => Ok(AuthOutcome::SignUpRequired),
            Err(SignInError::Other(error)) => Err(self.restore_failure(error).await),
            Err(_) => Err(SessionError::Remote.into()),
        }
    }

    pub async fn submit_password(&mut self, password: &[u8]) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if password.is_empty() || password.len() > 1024 || self.attempts >= MAX_AUTH_ATTEMPTS {
            return Err(SessionError::Unavailable.into());
        }
        let Challenge::Password(token) = std::mem::replace(&mut self.challenge, Challenge::Blocked) else {
            return Err(SessionError::Unavailable.into());
        };
        self.attempts += 1;
        match tokio::time::timeout(RPC_DEADLINE, self.client.check_password(token, password))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(_) => self.finish(None).await,
            Err(SignInError::InvalidPassword(token)) => {
                self.challenge = Challenge::Password(token);
                Ok(AuthOutcome::InvalidPassword)
            }
            Err(SignInError::Other(error)) => Err(self.restore_failure(error).await),
            Err(_) => Err(SessionError::Remote.into()),
        }
    }

    pub async fn sign_in_bot(&mut self, token: &str, api_hash: &str) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if self.session.lease().kind() != ConnectionKind::Bot
            || self.session.lease().account_id().is_some()
            || !matches!(self.challenge, Challenge::Idle)
            || token.is_empty()
            || token.len() > 512
            || !valid_hash(api_hash)
        {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        let authorized = match tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        if authorized {
            return Err(SessionError::Identity.into());
        }
        self.check_ownership().await?;
        if let Err(error) = tokio::time::timeout(RPC_DEADLINE, self.client.bot_sign_in(token, api_hash))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            return Err(self.restore_failure(error).await);
        }
        self.finish(None).await
    }

    async fn finish(&mut self, expected: Option<(i64, i32)>) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        self.challenge = Challenge::Blocked;
        self.check_flood().await?;
        let user = match tokio::time::timeout(RPC_DEADLINE, self.client.get_me())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        let account = user.id().bare_id().ok_or(SessionError::Identity)?;
        let home_dc = grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
        self.finish_identity(expected, account, user.is_bot(), home_dc).await
    }

    async fn finish_identity(
        &mut self,
        expected: Option<(i64, i32)>,
        account: i64,
        is_bot: bool,
        home_dc: i32,
    ) -> laravel::Result<AuthOutcome> {
        self.challenge = Challenge::Blocked;
        if let Some(identity) = expected {
            if identity != (account, home_dc) {
                return Err(SessionError::Identity.into());
            }
            self.check_ownership().await?;
            super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
            registry::confirm_reconnect(self.session.lease(), account, is_bot, home_dc).await?;
        } else {
            registry::authorize(self.session.lease(), account, is_bot, home_dc).await?;
        }
        self.challenge = Challenge::Verified(account);
        Ok(AuthOutcome::Authorized(account))
    }

    pub fn forwarding_dc(&self) -> laravel::Result<i32> {
        if !matches!(self.challenge, Challenge::Verified(_)) || self.session.lease().kind() != ConnectionKind::Personal
        {
            return Err(SessionError::Identity.into());
        }
        Ok(grammers_client::session::Session::home_dc_id(self.session.as_ref())?)
    }

    /// Borrow the verified runtime so no transport can outlive sender ownership.
    pub async fn forward(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        width: std::num::NonZeroU32,
    ) -> laravel::Result<crate::domains::transfers::durable::pipeline::TickReport> {
        self.forward_with_decision(
            spool,
            binding,
            crate::domains::transfers::durable::pipeline::monitoring::Decision::fixed(width),
        )
        .await
    }

    pub async fn forward_with_decision(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        decision: crate::domains::transfers::durable::pipeline::monitoring::Decision,
    ) -> laravel::Result<crate::domains::transfers::durable::pipeline::TickReport> {
        self.check_ownership().await?;
        use crate::domains::transfers::durable::pipeline::{self, telegram::TelegramParts};
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = TelegramParts::from_verified(&self.client, &self.ownership_failed, binding, self.proxied);
        let result = pipeline::tick_with_decision(
            spool,
            &transport,
            binding.user_id,
            binding.transfer,
            "telegram-session-worker",
            decision,
        )
        .await;
        self.checked_result(result)
    }

    pub async fn publish(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
    ) -> laravel::Result<super::publication::MessageLocator> {
        self.check_ownership().await?;
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport =
            super::publication::telegram::TelegramPublication::new(&self.client, &self.ownership_failed, binding);
        let result = super::publication::publish_and_verify(spool, &transport, binding).await;
        self.checked_result(result)
    }

    pub async fn verify_publication(
        &mut self,
        binding: super::provider::UploadBinding,
        message_id: i32,
    ) -> laravel::Result<super::publication::MessageLocator> {
        self.check_ownership().await?;
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport =
            super::publication::telegram::TelegramPublication::new(&self.client, &self.ownership_failed, binding);
        let result = super::publication::verify_existing(&transport, binding, message_id).await;
        self.checked_result(result)
    }

    pub async fn audit_storage(
        &mut self,
        binding: super::provider::UploadBinding,
        full: bool,
    ) -> laravel::Result<super::remote_audit::Outcome> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport =
            super::publication::telegram::TelegramPublication::new(&self.client, &self.ownership_failed, binding);
        let result = super::remote_audit::audit(&transport, binding, full).await;
        self.checked_result(result)
    }

    pub async fn recover_missing_source(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        kind: crate::domains::transfers::durable::spool::RecoveryTarget,
        corrupt: bool,
    ) -> laravel::Result<()> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport =
            super::publication::telegram::TelegramPublication::new(&self.client, &self.ownership_failed, binding);
        let result = if corrupt {
            spool.recover_corrupted_source(&transport, binding, kind).await
        } else {
            spool.recover_missing_source(&transport, binding, kind).await
        };
        self.checked_result(result)
    }

    pub async fn settle_deletion(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        mode: super::deletion::Mode,
    ) -> laravel::Result<()> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport =
            super::publication::telegram::TelegramPublication::new(&self.client, &self.ownership_failed, binding);
        let result = super::deletion::settle(spool, &transport, binding, mode).await;
        self.checked_result(result)
    }

    pub async fn download_cache(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        width: u32,
    ) -> laravel::Result<crate::domains::transfers::durable::spool::CacheTick> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport =
            super::publication::telegram::TelegramPublication::new(&self.client, &self.ownership_failed, binding);
        let result = spool.fill_cache_parallel(&transport, binding, width).await;
        self.checked_result(result)
    }

    /// Only call between settled dispatches. Never release the session
    /// fence or create the replacement until the old sender has joined.
    pub async fn reconnect_proxy(&mut self, route: ProxyRoute) -> laravel::Result<()> {
        self.check_ownership().await?;
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        let Challenge::Verified(account) = self.challenge else {
            return Err(SessionError::Identity.into());
        };
        let dc = self.forwarding_dc()?;
        if self.route_reconnects >= MAX_ROUTE_RECONNECTS {
            self.challenge = Challenge::Blocked;
            return Err(SessionError::ReconnectBudget.into());
        }
        self.route_reconnects += 1;
        self.challenge = Challenge::Blocked;
        self.stop().await?;
        self.replace_joined_sender(route, account, dc).await
    }

    pub async fn send_direct_message(
        &mut self,
        username: Option<&str>,
        telegram_user_id: Option<i64>,
        text: &str,
    ) -> laravel::Result<()> {
        self.check_ownership().await?;
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        let Challenge::Verified(_) = self.challenge else {
            return Err(SessionError::Identity.into());
        };
        let mut peer_ref = None;
        if let Some(handle) = username
            .map(|u| u.trim().trim_start_matches('@'))
            .filter(|u| !u.is_empty())
            && let Some(peer) = tokio::time::timeout(RPC_DEADLINE, self.client.resolve_username(handle))
                .await
                .map_err(|_| SessionError::Remote)?
                .map_err(|_| SessionError::Remote)?
            && let Some(resolved) = peer.to_ref().await.map_err(|_| SessionError::Remote)?
        {
            peer_ref = Some(resolved);
        }
        if peer_ref.is_none()
            && let Some(uid) = telegram_user_id.filter(|id| *id > 0)
        {
            let target_id = grammers_session::types::PeerId::user_unchecked(uid);
            let mut dialogs = self.client.iter_dialogs();
            let mut scanned = 0usize;
            while scanned < 200 {
                let next_dialog = tokio::time::timeout(RPC_DEADLINE, dialogs.next())
                    .await
                    .map_err(|_| SessionError::Remote)?
                    .map_err(|_| SessionError::Remote)?;
                let Some(dialog) = next_dialog else {
                    break;
                };
                scanned += 1;
                if dialog.peer().id() == target_id
                    && let Some(resolved) = dialog.peer().to_ref().await.map_err(|_| SessionError::Remote)?
                {
                    peer_ref = Some(resolved);
                    break;
                }
            }
        }
        let target = peer_ref.ok_or(SessionError::Remote)?;
        tokio::time::timeout(RPC_DEADLINE, self.client.send_message(target, text))
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?;
        Ok(())
    }

    async fn replace_joined_sender(&mut self, route: ProxyRoute, account: i64, dc: i32) -> laravel::Result<()> {
        // The join may have taken time. Revalidate the exact lease, its
        // persisted restrictions and the committed session before spawning.
        if !self.sender_joined
            || self.runner.is_some()
            || self.ownership_failed.load(Ordering::Acquire)
            || self.heartbeat.is_finished()
            || !matches!(
                tokio::time::timeout(HEARTBEAT_TIMEOUT, registry::check_current(self.session.lease())).await,
                Ok(Ok(()))
            )
        {
            self.ownership_failed.store(true, Ordering::Release);
            return Err(SessionError::Unavailable.into());
        }
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        if grammers_client::session::Session::home_dc_id(self.session.as_ref())? != dc {
            return Err(SessionError::Identity.into());
        }
        let (client, runner) = Self::sender(&self.session, self.api_id, Some(route.into_url()));
        self.client = client;
        self.runner = Some(runner);
        self.sender_joined = false;
        self.proxied = true;
        self.challenge = Challenge::Idle;
        if self.restore_expected(Some((account, dc)), false).await? != AuthOutcome::Authorized(account) {
            self.challenge = Challenge::Blocked;
            return Err(SessionError::Identity.into());
        }
        Ok(())
    }

    async fn stop(&mut self) -> laravel::Result<()> {
        self.stop_with_deadline(RPC_DEADLINE).await
    }

    async fn stop_with_deadline(&mut self, deadline: Duration) -> laravel::Result<()> {
        self.challenge = Challenge::Blocked;
        self.client.disconnect();
        if self.sender_joined {
            return Ok(());
        }
        // Timeout must not detach the task or manufacture join proof.
        let runner = self.runner.as_mut().ok_or(SessionError::Shutdown)?;
        match tokio::time::timeout(deadline, runner).await {
            Ok(Ok(())) => {
                self.runner.take();
                self.sender_joined = true;
                Ok(())
            }
            Ok(Err(_)) => {
                self.runner.take();
                self.ownership_failed.store(true, Ordering::Release);
                Err(SessionError::Shutdown.into())
            }
            Err(_) => {
                self.ownership_failed.store(true, Ordering::Release);
                Err(SessionError::Shutdown.into())
            }
        }
    }

    pub async fn shutdown(mut self) -> laravel::Result<()> {
        self.stop().await?;
        if self.evidence_unstored.load(Ordering::Acquire) {
            self.heartbeat.abort();
            let _ = (&mut self.heartbeat).await;
            // Do not let a fresh automatic runtime forget an unrecorded
            // FloodWait, revocation, authentication block, or DC redirect.
            return Err(super::rpc::ProviderEvidenceUnstored.into());
        }
        if !registry::info(self.session.lease().user_id(), self.session.lease().id())
            .await?
            .invalid_session
        {
            grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
        }
        self.heartbeat.abort();
        let _ = (&mut self.heartbeat).await;
        registry::release(self.session.lease()).await
    }

    /// Only call in response to an explicit authorized logout request.
    pub async fn logout(mut self) -> laravel::Result<()> {
        self.check_ownership().await?;
        if let Err(error) = super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await {
            self.shutdown().await?;
            return Err(error);
        }
        if !matches!(self.challenge, Challenge::Verified(_)) {
            return Err(SessionError::Identity.into());
        }
        if let Err(error) = tokio::time::timeout(RPC_DEADLINE, self.client.sign_out())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            let error = self.restore_failure(error).await;
            self.shutdown().await?;
            return Err(error);
        }
        self.stop().await?;
        self.heartbeat.abort();
        let _ = (&mut self.heartbeat).await;
        registry::invalidate(self.session.lease()).await
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.heartbeat.abort();
        // Best effort only. Ownership is deliberately retained on abandoned runtimes.
        self.client.disconnect();
    }
}

fn valid_phone(value: &str) -> bool {
    value
        .strip_prefix('+')
        .is_some_and(|digits| (7..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_hash(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn runtime_test_app() -> laravel::Application {
        crate::testing::configure()
            .with_config(|config, _| {
                let root = tempfile::tempdir().expect("private session lock root");
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
                config.set(crate::config::SpoolStorage {
                    path: root.path().to_str().unwrap().into(),
                    global_limit_bytes: 64 * 1024 * 1024,
                    user_limit_bytes: 64 * 1024 * 1024,
                    min_free_bytes: 0,
                });
                config.set(root);
            })
            .create()
    }

    #[laravel::test(app = runtime_test_app)]
    async fn database_failure_unrecorded_provider_restriction_retains_session_after_join() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let mut runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        let fault = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let guard = fault.clone();
        db::default_connection()?.before_executing(move |q| {
            if guard.load(Ordering::Acquire) && q.sql.contains("SET flood_until=GREATEST") {
                return Err(db::DatabaseError::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset)).into());
            }
            Ok(())
        });
        let error = runtime
            .restore_failure(InvocationError::Rpc(RpcError {
                code: 420,
                name: "FLOOD_WAIT".into(),
                value: Some(180),
                caused_by: None,
            }))
            .await;
        assert!(
            error
                .downcast_ref::<super::super::rpc::ProviderEvidenceUnstored>()
                .is_some()
        );
        fault.store(false, Ordering::Release);
        assert!(runtime.check_ownership().await.is_err());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert!(
            runtime
                .shutdown()
                .await
                .unwrap_err()
                .downcast_ref::<super::super::rpc::ProviderEvidenceUnstored>()
                .is_some()
        );
        let info = registry::info(owner, id).await?;
        assert!(info.owned);
        assert_eq!(info.fence, fence);
        assert!(Runtime::start(owner, id, 1, Some(route), false).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn dc_migration_blocks_restore_and_keeps_registered_home_dc_and_owner() -> laravel::Result<()> {
        use super::super::{
            flood,
            rpc::{self, DcMigrationRequired},
        };
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let mut runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        let snapshot = db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        let err = runtime
            .restore_failure(InvocationError::Rpc(RpcError {
                code: 303,
                name: "NETWORK_MIGRATE".into(),
                value: Some(4),
                caused_by: None,
            }))
            .await;
        assert_eq!(
            err.downcast_ref::<DcMigrationRequired>(),
            Some(&DcMigrationRequired { target: Some(4) })
        );
        assert!(
            rpc::record_dc_migration(other, id, DcMigrationRequired { target: Some(3) })
                .await
                .is_err()
        );
        rpc::record_dc_migration(owner, id, DcMigrationRequired { target: Some(3) }).await?;
        flood::record(owner, id, 120).await?;
        assert!(runtime.session.set_home_dc_id(4).await.is_err());
        assert_eq!(runtime.session.home_dc_id()?, 2);
        assert!(
            registry::authorize(runtime.session.lease(), 123456789, false, 4)
                .await
                .is_err()
        );
        assert!(
            registry::authorize(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        let info = registry::info(owner, id).await?;
        assert!(info.dc_migration_required && info.owned && !info.invalid_session && !info.authentication_required);
        assert_eq!(info.migration_target_dc, Some(4));
        assert_eq!(info.fence, fence);
        assert!(registry::acquire(owner, id).await.is_err());
        assert!(
            runtime
                .restore_interactive()
                .await
                .unwrap_err()
                .downcast_ref::<DcMigrationRequired>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(
            db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            snapshot
        );
        runtime.shutdown().await?;
        let mut next = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert!(
            next.restore()
                .await
                .unwrap_err()
                .downcast_ref::<DcMigrationRequired>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(next.session.home_dc_id()?, 2);
        next.shutdown().await?;
        assert_eq!(
            db::query!(
                "SELECT verified_home_dc=2 AND flood_until>clock_timestamp() FROM telegram_sessions WHERE id={id}"
            )
            .scalar::<bool>()
            .await?,
            Some(true)
        );
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn dc_migration_registered_checkpoint_cannot_follow_login_helper() -> laravel::Result<()> {
        use super::super::rpc::DcMigrationRequired;
        use crate::models::User;
        use grammers_client::session::Session;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        // Pending login is not bound to a verified account/DC yet.
        initial.set_home_dc_id(3).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let session = PostgresSession::open(owner, id).await?;
        assert!(session.set_home_dc_id(4).await.is_err());
        assert_eq!(session.home_dc_id()?, 2);
        let marker = super::super::rpc::ensure_dc_route(owner, id).await.unwrap_err();
        assert_eq!(
            marker.downcast_ref::<DcMigrationRequired>(),
            Some(&DcMigrationRequired { target: Some(4) })
        );
        session.close().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn invalid_session_quarantines_owner_until_join_and_never_reuses_checkpoint() -> laravel::Result<()> {
        use super::super::{
            flood,
            rpc::{self, InvalidSession},
        };
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let mut runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        flood::record(owner, id, 180).await?;
        assert!(rpc::record_invalid_session(other, id).await.is_err());
        let reply = InvocationError::Rpc(RpcError {
            code: 406,
            name: "AUTH_KEY_DUPLICATED".into(),
            value: None,
            caused_by: None,
        });
        let error = runtime.restore_failure(reply).await;
        assert!(error.downcast_ref::<InvalidSession>().is_some());
        assert!(!error.to_string().contains("AUTH_KEY_DUPLICATED"));
        let info = registry::info(owner, id).await?;
        assert!(info.invalid_session && info.owned);
        assert_eq!(info.state, registry::SessionState::Authorized);
        assert_eq!(info.fence, fence);
        let retained = db::query!("SELECT encrypted_snapshot IS NOT NULL FROM telegram_sessions WHERE id={id}")
            .scalar::<bool>()
            .await?;
        assert_eq!(retained, Some(true));
        assert!(registry::acquire(owner, id).await.is_err());
        assert!(
            registry::authorize(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        assert!(
            registry::save(runtime.session.lease(), "forbidden checkpoint")
                .await
                .is_err()
        );
        assert!(
            runtime
                .restore_interactive()
                .await
                .unwrap_err()
                .downcast_ref::<InvalidSession>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        runtime.shutdown().await?;
        let info = registry::info(owner, id).await?;
        assert!(info.invalid_session && !info.owned);
        assert_eq!(info.state, registry::SessionState::Invalidated);
        assert_eq!(info.fence, fence + 1);
        assert_eq!(info.account_id, Some(123456789));
        assert_eq!(db::query!("SELECT encrypted_snapshot IS NULL AND verified_home_dc IS NULL AND flood_until>clock_timestamp() FROM telegram_sessions WHERE id={id}").scalar::<bool>().await?,Some(true));
        assert!(Runtime::start(owner, id, 1, Some(route), false).await.is_err());
        rpc::record_invalid_session(owner, id).await?;
        assert_eq!(registry::info(owner, id).await?.fence, info.fence);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn invalid_session_guarded_recovery_requires_original_lock_release() -> laravel::Result<()> {
        use super::super::rpc;
        use crate::models::User;
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let session = PostgresSession::open_guarded(owner, id, &spool).await?;
        let fence = registry::info(owner, id).await?.fence;
        rpc::record_invalid_session(owner, id).await?;
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(registry::recover_stale_local(&spool, owner, id, fence).await.is_err());
        drop(session);
        registry::recover_stale_local(&spool, owner, id, fence).await?;
        let info = registry::info(owner, id).await?;
        assert_eq!(info.state, registry::SessionState::Invalidated);
        assert!(info.invalid_session && !info.owned);
        assert_eq!(info.fence, fence + 1);
        assert_eq!(
            db::query!("SELECT count(*) FROM telegram_session_recovery_receipts WHERE session_id={id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        assert!(registry::acquire(owner, id).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn authentication_failure_blocks_fresh_runtime_and_requires_verified_identity() -> laravel::Result<()> {
        use super::super::{flood, rpc::AuthenticationRequired};
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        let typed = InvocationError::Rpc(RpcError {
            code: 401,
            name: "UNAUTHORIZED_fixture_sensitive_payload".into(),
            value: None,
            caused_by: None,
        });
        let error = runtime.restore_failure(typed).await;
        assert!(error.downcast_ref::<AuthenticationRequired>().is_some());
        assert!(!error.to_string().contains("fixture_sensitive_payload"));
        assert!(registry::info(owner, id).await?.authentication_required);
        assert!(registry::info(other, id).await.is_err());
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        let mut next = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert!(
            next.restore()
                .await
                .unwrap_err()
                .downcast_ref::<AuthenticationRequired>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        let next_fence = registry::info(owner, id).await?.fence;
        assert!(next_fence > fence);
        assert!(
            registry::authorize(next.session.lease(), 123456790, false, 2)
                .await
                .is_err()
        );
        assert!(
            registry::authorize(next.session.lease(), 123456789, false, 4)
                .await
                .is_err()
        );
        assert!(registry::info(owner, id).await?.authentication_required);
        flood::record(owner, id, 120).await?;
        // Simulate only the verified identity checkpoint; no external auth RPC.
        registry::authorize(next.session.lease(), 123456789, false, 2).await?;
        assert!(!registry::info(owner, id).await?.authentication_required);
        assert_eq!(registry::info(owner, id).await?.fence, next_fence);
        assert!(flood::ensure_ready(owner, id).await.is_err());
        next.shutdown().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn flood_wait_blocks_runtime_restore_before_socks_connection() -> laravel::Result<()> {
        use super::super::{flood, publication::RemoteReadError};
        use crate::models::User;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        flood::record(owner, id, 120).await?;
        let mut runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        let err = runtime.restore().await.unwrap_err();
        assert!(
            matches!(err.downcast_ref::<RemoteReadError>(),Some(RemoteReadError::RateLimited(seconds)) if *seconds>0 && *seconds<=120)
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert!(registry::info(owner, id).await?.owned);
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        assert!(flood::ensure_ready(owner, id).await.is_err());
        Ok(())
    }

    async fn reconnect_fixture() -> laravel::Result<(i64, i64, Runtime)> {
        use crate::models::User;
        use grammers_client::session::Session;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let mut runtime = Runtime::start(owner, id, 1, Some("socks5://127.0.0.1:1".into()), false).await?;
        // Simulate only the verified checkpoint, without contacting Telegram.
        runtime.challenge = Challenge::Verified(123456789);
        Ok((owner, id, runtime))
    }

    #[laravel::test(app = runtime_test_app)]
    async fn reconnect_identity_completion_preserves_fence_and_rejects_late_restrictions() -> laravel::Result<()> {
        use laravel::db;
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        let expected = Some((123456789, 2));
        let fence = registry::info(owner, id).await?.fence;
        let snapshot = db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        // Exercise the post-get_me boundary directly; no remote authentication
        // is simulated as successful. The real registry and guard are used.
        for (account, bot, dc) in [(123456790, false, 2), (123456789, true, 2), (123456789, false, 4)] {
            assert!(runtime.finish_identity(expected, account, bot, dc).await.is_err());
            assert!(runtime.forwarding_dc().is_err());
            assert_eq!(registry::info(owner, id).await?.fence, fence);
        }
        assert_eq!(
            runtime.finish_identity(expected, 123456789, false, 2).await?,
            AuthOutcome::Authorized(123456789)
        );
        assert_eq!(runtime.forwarding_dc()?, 2);
        assert!(registry::acquire(owner, id).await.is_err());
        super::super::rpc::record_authentication(owner, id).await?;
        let auth = db::query!("SELECT authentication_required_at::text FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        // Directly exercise the final atomic predicate, independently of
        // the earlier readiness check, modeling a late provider restriction.
        assert!(
            registry::confirm_reconnect(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        assert!(runtime.finish_identity(expected, 123456789, false, 2).await.is_err());
        assert!(runtime.forwarding_dc().is_err());
        assert_eq!(
            db::query!("SELECT authentication_required_at::text FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            auth
        );
        db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL WHERE id={id}")
            .update()
            .await?;
        super::super::flood::record(owner, id, 180).await?;
        let flood = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        assert!(
            registry::confirm_reconnect(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        assert!(runtime.finish_identity(expected, 123456789, false, 2).await.is_err());
        assert_eq!(
            db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            flood
        );
        db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?;
        assert_eq!(
            runtime.finish_identity(expected, 123456789, false, 2).await?,
            AuthOutcome::Authorized(123456789)
        );
        assert_eq!(
            db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            snapshot
        );
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_rechecks_new_flood_after_join_and_releases_clean_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        let fence = registry::info(owner, id).await?.fence;
        let old = runtime.runner.as_ref().unwrap().abort_handle();
        super::super::flood::record(owner, id, 120).await?;
        let error = runtime.reconnect_proxy(route.clone()).await.unwrap_err();
        assert!(
            error
                .downcast_ref::<super::super::publication::RemoteReadError>()
                .is_some()
        );
        assert_eq!(runtime.route_reconnects, 0);
        assert!(!old.is_finished());
        laravel::db::query!(
            "UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={id}"
        )
        .update()
        .await?;
        runtime.stop().await?;
        assert!(old.is_finished() && runtime.sender_joined && runtime.runner.is_none());
        // Deterministically model a restriction recorded at the join boundary.
        super::super::flood::record(owner, id, 180).await?;
        let error = runtime.replace_joined_sender(route, 123456789, 2).await.unwrap_err();
        assert!(
            error
                .downcast_ref::<super::super::publication::RemoteReadError>()
                .is_some()
        );
        assert!(runtime.runner.is_none());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        assert!(registry::acquire(owner, id).await.is_err());
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        assert!(super::super::flood::ensure_ready(owner, id).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_timeout_retains_join_handle_and_fences_replacement() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        runtime.stop().await?;
        // A controlled delayed task models a sender that has not joined yet.
        let (release, wait) = tokio::sync::oneshot::channel::<()>();
        runtime.runner = Some(tokio::spawn(async move {
            let _ = wait.await;
        }));
        runtime.sender_joined = false;
        let fence = registry::info(owner, id).await?.fence;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        assert!(matches!(
            runtime
                .stop_with_deadline(Duration::from_millis(10))
                .await
                .unwrap_err()
                .downcast_ref::<SessionError>(),
            Some(SessionError::Shutdown)
        ));
        assert!(runtime.runner.is_some());
        assert!(!runtime.sender_joined);
        assert!(runtime.ownership_failed.load(Ordering::Acquire));
        assert!(
            runtime
                .replace_joined_sender(route.clone(), 123456789, 2)
                .await
                .is_err()
        );
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        release.send(()).unwrap();
        runtime.stop_with_deadline(Duration::from_secs(2)).await?;
        assert!(runtime.sender_joined && runtime.runner.is_none());
        assert!(runtime.replace_joined_sender(route, 123456789, 2).await.is_err());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_failed_join_never_releases_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        runtime.stop().await?;
        let pending = tokio::spawn(std::future::pending::<()>());
        pending.abort();
        runtime.runner = Some(pending);
        runtime.sender_joined = false;
        let fence = registry::info(owner, id).await?.fence;
        assert!(runtime.stop().await.is_err());
        assert!(!runtime.sender_joined);
        assert!(runtime.shutdown().await.is_err());
        let info = registry::info(owner, id).await?;
        assert!(info.owned);
        assert_eq!(info.fence, fence);
        assert!(registry::acquire(owner, id).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_budget_stops_route_churn_and_preserves_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        runtime.route_reconnects = MAX_ROUTE_RECONNECTS;
        let old = runtime.runner.as_ref().unwrap().abort_handle();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        let fence = registry::info(owner, id).await?.fence;
        let error = runtime.reconnect_proxy(route.clone()).await.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<SessionError>(),
            Some(SessionError::ReconnectBudget)
        ));
        assert!(runtime.reconnect_proxy(route).await.is_err());
        assert!(runtime.forwarding_dc().is_err());
        assert!(!old.is_finished());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        assert!(old.is_finished());
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_after_join_refuses_authentication_and_stale_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        runtime.stop().await?;
        super::super::rpc::record_authentication(owner, id).await?;
        let error = runtime
            .replace_joined_sender(route.clone(), 123456789, 2)
            .await
            .unwrap_err();
        assert!(
            error
                .downcast_ref::<super::super::rpc::AuthenticationRequired>()
                .is_some()
        );
        assert!(runtime.runner.is_none());
        laravel::db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL,last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}").update().await?;
        assert!(runtime.replace_joined_sender(route, 123456789, 2).await.is_err());
        assert!(runtime.ownership_failed.load(Ordering::Acquire));
        assert!(runtime.runner.is_none());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn proxy_reconnect_failure_joins_old_pool_and_keeps_owner_until_shutdown() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::session::Session;
        use laravel::db;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let owner = i64::try_from(User::factory().create().await?.id).unwrap();
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;

        // The previous lazy sender never makes a network request. Mark its
        // identity verified only in this test, so the real reconnect code can
        // be exercised without authenticating a real Telegram account.
        let mut runtime = Runtime::start(owner, id, 1, Some("socks5://127.0.0.1:1".into()), false).await?;
        let previous = runtime.runner.as_ref().unwrap().abort_handle();
        let fence = db::query!("SELECT fence FROM telegram_sessions WHERE id={id}")
            .scalar::<i64>()
            .await?
            .unwrap();
        let denied = ProxyRoute::parse("socks5://127.0.0.1:1")?;
        assert!(runtime.reconnect_proxy(denied).await.is_err());
        assert!(!previous.is_finished());
        runtime.challenge = Challenge::Verified(123456789);

        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut hello = [0; 2];
            socket.read_exact(&mut hello).await?;
            assert_eq!(hello[0], 5);
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods).await?;
            assert!(methods.contains(&0));
            socket.write_all(&[5, 255]).await?;
            Ok::<(), std::io::Error>(())
        });
        let result = runtime.reconnect_proxy(route).await;
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .expect("local proxy reached")??;
        assert!(
            result
                .unwrap_err()
                .downcast_ref::<SessionError>()
                .is_some_and(|e| matches!(e, SessionError::ProxyBeforeDispatch))
        );
        assert!(previous.is_finished());
        assert_eq!(runtime.route_reconnects, 1);
        assert!(
            runtime
                .reconnect_proxy(ProxyRoute::parse("socks5://127.0.0.1:1")?)
                .await
                .is_err()
        );
        assert_eq!(runtime.route_reconnects, 1);
        assert!(runtime.forwarding_dc().is_err());
        assert!(registry::info(owner, id).await?.owned);
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(
            db::query!("SELECT fence FROM telegram_sessions WHERE id={id}")
                .scalar::<i64>()
                .await?,
            Some(fence)
        );
        assert_eq!(
            db::query!("SELECT verified_home_dc FROM telegram_sessions WHERE id={id}")
                .scalar::<i32>()
                .await?,
            Some(2)
        );
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn proxy_forward_socks_rejection_is_safe_before_part_dispatch() -> laravel::Result<()> {
        use crate::domains::transfers::{
            ByteCount, FileSize,
            durable::{self, pipeline::TickOutcome, spool::TusReservationOptions},
        };
        use crate::models::User;
        use grammers_client::session::Session;
        use laravel::db;
        use std::num::NonZeroU32;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let (public_id, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(1024)?,
                NonZeroU32::new(524288).unwrap(),
                NonZeroU32::new(4000).unwrap(),
                NonZeroU32::new(1).unwrap(),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let transfer = durable::tus_info(owner, &public_id).await?.id;
        let binding = super::super::provider::bind(owner, transfer, id).await?;
        let ingress = durable::acquire_ingress(owner, transfer, 60).await?;
        spool.append_ingress(&ingress, ByteCount::ZERO, vec![42; 1024]).await?;
        durable::release_ingress(&ingress).await?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut hello = [0; 2];
            socket.read_exact(&mut hello).await?;
            assert_eq!(hello[0], 5);
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods).await?;
            socket.write_all(&[5, 255]).await?;
            Ok::<(), std::io::Error>(())
        });
        let mut runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        // Test-only verified marker: no real account or MTProto connection.
        runtime.challenge = Challenge::Verified(123456789);
        let fence = registry::info(owner, id).await?.fence;
        let report = runtime.forward(&spool, binding, NonZeroU32::new(1).unwrap()).await?;
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .expect("local SOCKS server reached")??;
        assert_eq!(report.outcome, TickOutcome::RetryScheduled);
        assert_eq!(report.progress.confirmed, ByteCount::ZERO);
        let key = transfer.get();
        let row=db::query!("SELECT retry_class,state,retry_count,retry_at>clock_timestamp() AS waiting,lease_owner IS NULL AS released FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
        assert_eq!(row.try_get::<String>("retry_class")?, "proxy");
        assert_eq!(row.try_get::<String>("state")?, "retry_waiting");
        assert_eq!(row.try_get::<i32>("retry_count")?, 1);
        assert!(row.try_get::<bool>("waiting")? && row.try_get::<bool>("released")?);
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn stale_runtime_refuses_new_work_but_clean_shutdown_releases_owner() -> laravel::Result<()> {
        use super::registry::OwnershipHealth;
        use crate::models::User;
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let mut runtime = Runtime::start(owner, id, 1, None, true).await?;
        runtime.check_ownership().await?;
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(runtime.check_ownership().await.is_err());
        assert_eq!(
            registry::info(owner, id).await?.ownership_health,
            OwnershipHealth::Stale
        );
        // Even a manually refreshed diagnostic timestamp cannot revive this runtime.
        db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp() WHERE id={id}")
            .update()
            .await?;
        assert!(runtime.restore().await.is_err());
        assert!(registry::acquire(owner, id).await.is_err());
        runtime.shutdown().await?;
        assert_eq!(
            registry::info(owner, id).await?.ownership_health,
            OwnershipHealth::Unowned
        );
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn heartbeat_task_updates_idle_owner_and_latches_failure() -> laravel::Result<()> {
        use crate::models::User;
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let session = Arc::new(PostgresSession::open_guarded(owner, id, &spool).await?);
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '30 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        let failed = Arc::new(AtomicBool::new(false));
        let task = Runtime::spawn_heartbeat(session.clone(), failed.clone(), Duration::from_millis(10));
        tokio::time::timeout(Duration::from_secs(3),async {
            loop {
                if db::query!("SELECT last_heartbeat_at>clock_timestamp()-interval '5 seconds' FROM telegram_sessions WHERE id={id}").scalar::<bool>().await.unwrap()==Some(true) {break;}
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.expect("heartbeat advances during idle work");
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .expect("heartbeat stops on stale ownership")?;
        assert!(failed.load(Ordering::Acquire));
        assert!(registry::info(owner, id).await?.owned);
        Arc::try_unwrap(session)
            .ok()
            .expect("heartbeat released its reference")
            .close()
            .await?;
        Ok(())
    }

    // Subprocess fixture: independent OS process holding the exact persistent inode.
    #[test]
    #[ignore = "subprocess fixture for session ownership crash recovery"]
    fn session_guard_subprocess_fixture() {
        use std::io::Write;
        let path = std::env::var_os("ROXI_TEST_SESSION_LOCK").expect("fixture path");
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
        rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();
        println!("SESSION_LOCK_READY");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }

    #[laravel::test(app = runtime_test_app)]
    async fn stale_session_recovery_requires_original_unlocked_inode_and_exact_fence() -> laravel::Result<()> {
        use crate::models::User;
        use laravel::db;
        use tokio::io::{AsyncBufReadExt, BufReader};
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let app_config = laravel::config();
        let config = app_config.section::<crate::config::SpoolStorage>();
        let spool = config.open()?;
        let path = std::path::Path::new(&config.path).join(format!(".telegram-session-{owner}-{id}.lock"));
        let session = PostgresSession::open_guarded(owner, id, &spool).await?;
        let info = registry::info(owner, id).await?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        // Abandonment does not release the DB reservation.
        drop(session);
        assert!(registry::info(owner, id).await?.owned);
        assert!(
            registry::recover_stale_local(&spool, other, id, info.fence)
                .await
                .is_err()
        );
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence + 1)
                .await
                .is_err()
        );
        // Same bytes copied into a replacement inode do not prove the old lock is free.
        let original = path.with_extension("original");
        std::fs::rename(&path, &original)?;
        std::fs::copy(&original, &path)?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        std::fs::remove_file(&path)?;
        std::fs::rename(&original, &path)?;
        let mut child = tokio::process::Command::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "domains::telegram::services::runtime::tests::session_guard_subprocess_fixture",
                "--nocapture",
            ])
            .env("ROXI_TEST_SESSION_LOCK", &path)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.contains("SESSION_LOCK_READY") {
                    return;
                }
            }
            panic!("lock subprocess exited before readiness");
        })
        .await
        .expect("subprocess lock readiness");
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        child.kill().await?;
        child.wait().await?;
        registry::recover_stale_local(&spool, owner, id, info.fence).await?;
        let recovered = registry::info(owner, id).await?;
        assert!(!recovered.owned);
        assert_eq!(recovered.fence, info.fence + 1);
        assert_eq!(
            db::query!(
                "SELECT count(*) FROM telegram_session_recovery_receipts WHERE session_id={id} AND user_id={owner}"
            )
            .scalar::<i64>()
            .await?,
            Some(1)
        );
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        let next = PostgresSession::open_guarded(owner, id, &spool).await?;
        assert!(registry::info(owner, id).await?.fence > recovered.fence);
        next.close().await?;
        // A legacy or unguarded reservation cannot use the local recovery path.
        let legacy = registry::acquire(owner, id).await?;
        let legacy_fence = registry::info(owner, id).await?.fence;
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, legacy_fence)
                .await
                .is_err()
        );
        registry::release(&legacy).await?;
        Ok(())
    }

    #[test]
    fn authentication_input_is_bounded() {
        assert!(valid_phone("+12345678901"));
        assert!(!valid_phone("12345678901"));
        assert!(!valid_phone("+123"));
        assert!(!valid_phone("+12345 6789"));
        assert!(valid_hash("0123456789abcdef0123456789abcdef"));
        assert!(!valid_hash("secret"));
    }
}

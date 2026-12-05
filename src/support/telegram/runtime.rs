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
use std::{sync::Arc, time::Duration};
use tokio::task::JoinHandle;

const RPC_DEADLINE: Duration = Duration::from_secs(45);
const MAX_AUTH_ATTEMPTS: u8 = 5;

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
    challenge: Challenge,
    attempts: u8,
    api_id: i32,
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
        if api_id <= 0 || (!allow_direct && proxy_url.is_none()) {
            return Err(SessionError::Unavailable.into());
        }
        let proxy_url = proxy_url
            .as_deref()
            .map(ProxyRoute::parse)
            .transpose()?
            .map(ProxyRoute::into_url);
        let context = laravel::context::Context::current().ok_or(SessionError::Unavailable)?;
        if context.is_request() {
            return Err(SessionError::Unavailable.into());
        }
        let session = Arc::new(PostgresSession::open(user_id, id).await?);
        let (client, runner) = Self::sender(&session, api_id, proxy_url);
        Ok(Self {
            session,
            client,
            runner: Some(runner),
            challenge: Challenge::Idle,
            attempts: 0,
            api_id,
        })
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

    /// Check the real authorized identity before exposing an account as usable.
    pub async fn restore(&mut self) -> laravel::Result<AuthOutcome> {
        self.restore_expected(None).await
    }

    async fn restore_expected(&mut self, expected: Option<(i64, i32)>) -> laravel::Result<AuthOutcome> {
        if !matches!(self.challenge, Challenge::Idle) {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        if !tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?
        {
            if self.session.lease().account_id().is_none() {
                self.challenge = Challenge::Idle;
            }
            return Ok(AuthOutcome::NotAuthorized);
        }
        self.finish(expected).await
    }

    pub async fn request_code(&mut self, phone: &str, api_hash: &str) -> laravel::Result<AuthOutcome> {
        if self.session.lease().kind() != ConnectionKind::Personal
            || self.session.lease().account_id().is_some()
            || !matches!(self.challenge, Challenge::Idle)
            || !valid_phone(phone)
            || !valid_hash(api_hash)
        {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        if tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?
        {
            return Err(SessionError::Identity.into());
        }
        let token = tokio::time::timeout(RPC_DEADLINE, self.client.request_login_code(phone, api_hash))
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?;
        self.challenge = Challenge::Code(token);
        Ok(AuthOutcome::CodeRequired)
    }

    pub async fn submit_code(&mut self, code: &str) -> laravel::Result<AuthOutcome> {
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
            Err(_) => Err(SessionError::Remote.into()),
        }
    }

    pub async fn submit_password(&mut self, password: &[u8]) -> laravel::Result<AuthOutcome> {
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
            Err(_) => Err(SessionError::Remote.into()),
        }
    }

    pub async fn sign_in_bot(&mut self, token: &str, api_hash: &str) -> laravel::Result<AuthOutcome> {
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
        if tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?
        {
            return Err(SessionError::Identity.into());
        }
        tokio::time::timeout(RPC_DEADLINE, self.client.bot_sign_in(token, api_hash))
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?;
        self.finish(None).await
    }

    async fn finish(&mut self, expected: Option<(i64, i32)>) -> laravel::Result<AuthOutcome> {
        self.challenge = Challenge::Blocked;
        let user = tokio::time::timeout(RPC_DEADLINE, self.client.get_me())
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?;
        let account = user.id().bare_id().ok_or(SessionError::Identity)?;
        let home_dc = grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
        if expected.is_some_and(|identity| identity != (account, home_dc)) {
            return Err(SessionError::Identity.into());
        }
        registry::authorize(self.session.lease(), account, user.is_bot(), home_dc).await?;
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
        spool: &crate::support::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        width: std::num::NonZeroU32,
    ) -> laravel::Result<crate::support::transfers::durable::pipeline::TickReport> {
        use crate::support::transfers::durable::pipeline::{self, telegram::TelegramParts};
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = TelegramParts::from_verified(&self.client, binding);
        pipeline::tick(
            spool,
            &transport,
            binding.user_id,
            binding.transfer,
            "telegram-session-worker",
            width,
        )
        .await
    }

    pub async fn publish(
        &mut self,
        spool: &crate::support::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
    ) -> laravel::Result<super::publication::MessageLocator> {
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = super::publication::telegram::TelegramPublication::new(&self.client, binding);
        super::publication::publish_and_verify(spool, &transport, binding).await
    }

    pub async fn verify_publication(
        &mut self,
        binding: super::provider::UploadBinding,
        message_id: i32,
    ) -> laravel::Result<super::publication::MessageLocator> {
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = super::publication::telegram::TelegramPublication::new(&self.client, binding);
        super::publication::verify_existing(&transport, binding, message_id).await
    }

    pub async fn audit_storage(
        &mut self,
        binding: super::provider::UploadBinding,
        full: bool,
    ) -> laravel::Result<super::remote_audit::Outcome> {
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = super::publication::telegram::TelegramPublication::new(&self.client, binding);
        super::remote_audit::audit(&transport, binding, full).await
    }

    pub async fn recover_missing_source(
        &mut self,
        spool: &crate::support::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        kind: crate::support::transfers::durable::spool::RecoveryTarget,
        corrupt: bool,
    ) -> laravel::Result<()> {
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = super::publication::telegram::TelegramPublication::new(&self.client, binding);
        if corrupt {
            spool.recover_corrupted_source(&transport, binding, kind).await
        } else {
            spool.recover_missing_source(&transport, binding, kind).await
        }
    }

    pub async fn settle_deletion(
        &mut self,
        spool: &crate::support::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        mode: super::deletion::Mode,
    ) -> laravel::Result<()> {
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = super::publication::telegram::TelegramPublication::new(&self.client, binding);
        super::deletion::settle(spool, &transport, binding, mode).await
    }

    pub async fn download_cache(
        &mut self,
        spool: &crate::support::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        width: u32,
    ) -> laravel::Result<crate::support::transfers::durable::spool::CacheTick> {
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.session.lease().user_id() != binding.user_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        let transport = super::publication::telegram::TelegramPublication::new(&self.client, binding);
        spool.fill_cache_parallel(&transport, binding, width).await
    }

    /// Only call between settled dispatches. The old pool must join before
    /// creating the replacement; the database owner token is never released.
    pub async fn reconnect_proxy(&mut self, route: ProxyRoute) -> laravel::Result<()> {
        let Challenge::Verified(account) = self.challenge else {
            return Err(SessionError::Identity.into());
        };
        let dc = self.forwarding_dc()?;
        self.challenge = Challenge::Blocked;
        self.stop().await?;
        // A cancelled or ambiguous session write must not be reused.
        if grammers_client::session::Session::home_dc_id(self.session.as_ref())? != dc {
            return Err(SessionError::Identity.into());
        }
        let (client, runner) = Self::sender(&self.session, self.api_id, Some(route.into_url()));
        self.client = client;
        self.runner = Some(runner);
        self.challenge = Challenge::Idle;
        if self.restore_expected(Some((account, dc))).await? != AuthOutcome::Authorized(account) {
            self.challenge = Challenge::Blocked;
            return Err(SessionError::Identity.into());
        }
        Ok(())
    }

    async fn stop(&mut self) -> laravel::Result<()> {
        self.client.disconnect();
        let runner = self.runner.take().ok_or(SessionError::Shutdown)?;
        tokio::time::timeout(RPC_DEADLINE, runner)
            .await
            .map_err(|_| SessionError::Shutdown)?
            .map_err(|_| SessionError::Shutdown)?;
        Ok(())
    }

    pub async fn shutdown(mut self) -> laravel::Result<()> {
        self.stop().await?;
        grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
        registry::release(self.session.lease()).await
    }

    /// Only call in response to an explicit authorized logout request.
    pub async fn logout(mut self) -> laravel::Result<()> {
        if !matches!(self.challenge, Challenge::Verified(_)) {
            return Err(SessionError::Identity.into());
        }
        tokio::time::timeout(RPC_DEADLINE, self.client.sign_out())
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?;
        self.stop().await?;
        registry::invalidate(self.session.lease()).await
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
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
    #[laravel::test(app = crate::testing::create)]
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
        assert!(result.is_err());
        assert!(previous.is_finished());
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

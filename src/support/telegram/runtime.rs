//! Internal runtime. The session owner remains reserved until the sender pool is
//! proven stopped; dropping a runtime is not proof of shutdown.
use super::{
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
        if api_id <= 0
            || (!allow_direct && proxy_url.is_none())
            || proxy_url
                .as_ref()
                .is_some_and(|url| !url.starts_with("socks5://") || url.len() > 2048)
        {
            return Err(SessionError::Unavailable.into());
        }
        let context = laravel::context::Context::current().ok_or(SessionError::Unavailable)?;
        if context.is_request() {
            return Err(SessionError::Unavailable.into());
        }
        let session = Arc::new(PostgresSession::open(user_id, id).await?);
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
        Ok(Self {
            session,
            client,
            runner: Some(runner),
            challenge: Challenge::Idle,
            attempts: 0,
        })
    }

    /// Check the real authorized identity before exposing an account as usable.
    pub async fn restore(&mut self) -> laravel::Result<AuthOutcome> {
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
        self.finish().await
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
            Ok(_) => self.finish().await,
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
            Ok(_) => self.finish().await,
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
        self.finish().await
    }

    async fn finish(&mut self) -> laravel::Result<AuthOutcome> {
        self.challenge = Challenge::Blocked;
        let user = tokio::time::timeout(RPC_DEADLINE, self.client.get_me())
            .await
            .map_err(|_| SessionError::Remote)?
            .map_err(|_| SessionError::Remote)?;
        let account = user.id().bare_id().ok_or(SessionError::Identity)?;
        let home_dc = grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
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

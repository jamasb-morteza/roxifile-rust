use crate::domains::telegram::dto::discovery::{DialogListPage, RawDiscoveredMessage, RawDocumentLocator};
use std::{fmt, future::Future};

pub const MAX_REFERENCE_REFRESHES: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshedDocumentRef {
    pub document_id: i64,
    pub access_hash: i64,
    pub dc_id: i32,
    pub file_reference: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryError {
    FileReferenceExpired,
    InvalidFileReference,
    FloodWait(u32),
    Unauthorized,
    NotFound,
    FeatureDisabled,
    Unavailable(String),
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileReferenceExpired => write!(f, "Telegram file reference expired."),
            Self::InvalidFileReference => write!(f, "Telegram document reference is invalid."),
            Self::FloodWait(seconds) => write!(f, "Telegram rate limit active; retry in {seconds}s."),
            Self::Unauthorized => write!(f, "Telegram session is not authorized or was revoked."),
            Self::NotFound => write!(f, "Telegram chat or message could not be found."),
            Self::FeatureDisabled => write!(
                f,
                "Live Telegram discovery requires the `grammers-client` Cargo feature."
            ),
            Self::Unavailable(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

impl DiscoveryError {
    pub fn into_laravel_error(self) -> laravel::Error {
        match self {
            Self::FileReferenceExpired => laravel::abort_with(410, "Telegram file reference expired."),
            Self::InvalidFileReference => laravel::abort_with(410, "Telegram document reference is invalid."),
            Self::FloodWait(sec) => {
                laravel::abort_with(429, format!("Telegram flood wait active; retry in {sec} seconds."))
            }
            Self::Unauthorized => laravel::abort_with(409, "Telegram session is not authorized."),
            Self::NotFound => laravel::abort_with(404, "Target Telegram chat or message unavailable."),
            Self::FeatureDisabled => laravel::abort_with(
                503,
                "Live Telegram client runtime is disabled in this build (enable `grammers-client`).",
            ),
            Self::Unavailable(msg) => laravel::abort_with(503, msg),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScannedMessagesPage {
    pub chat_title: String,
    pub messages: Vec<RawDiscoveredMessage>,
    pub next_offset_id: Option<i32>,
    pub has_more: bool,
}

pub trait TelegramDiscoveryBackend: Send + Sync {
    fn list_dialogs(
        &self,
        limit: usize,
        offset: usize,
        kind_filter: Option<&str>,
        query: Option<&str>,
    ) -> impl Future<Output = Result<DialogListPage, DiscoveryError>> + Send;

    fn list_messages(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
        limit: usize,
        offset_id: Option<i32>,
        media_filter: Option<&str>,
    ) -> impl Future<Output = Result<ScannedMessagesPage, DiscoveryError>> + Send;

    fn refresh_document_reference(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
        message_id: i32,
        expected_document_id: i64,
    ) -> impl Future<Output = Result<RefreshedDocumentRef, DiscoveryError>> + Send;

    fn read_document_chunk(
        &self,
        locator: &RawDocumentLocator,
        offset: i64,
        limit: i32,
    ) -> impl Future<Output = Result<Vec<u8>, DiscoveryError>> + Send;
}

/// Reads an aligned chunk from Telegram, transparently refreshing expired
/// `file_reference` tokens up to `MAX_REFERENCE_REFRESHES` times while
/// verifying `document_id` equality before retrying the exact same offset.
pub async fn read_chunk_with_reference_recovery<B, P, Fut>(
    backend: &B,
    locator: &mut RawDocumentLocator,
    offset: i64,
    limit: i32,
    mut persist_ref: P,
) -> Result<(Vec<u8>, bool), DiscoveryError>
where
    B: TelegramDiscoveryBackend,
    P: FnMut(RefreshedDocumentRef) -> Fut + Send,
    Fut: Future<Output = laravel::Result<()>> + Send,
{
    let mut refreshed_any = false;
    let mut attempts = 0u8;
    loop {
        match backend.read_document_chunk(locator, offset, limit).await {
            Ok(bytes) => return Ok((bytes, refreshed_any)),
            Err(DiscoveryError::FileReferenceExpired) if attempts < MAX_REFERENCE_REFRESHES => {
                attempts += 1;
                let refreshed = backend
                    .refresh_document_reference(
                        &locator.peer_kind,
                        &locator.external_chat_id,
                        locator.message_id,
                        locator.document_id,
                    )
                    .await?;
                if refreshed.document_id != locator.document_id {
                    return Err(DiscoveryError::InvalidFileReference);
                }
                if refreshed.file_reference.is_empty() {
                    return Err(DiscoveryError::InvalidFileReference);
                }
                persist_ref(refreshed.clone())
                    .await
                    .map_err(|err| DiscoveryError::Unavailable(format!("Failed to persist file reference: {err}")))?;
                locator.access_hash = refreshed.access_hash;
                if refreshed.dc_id > 0 {
                    locator.dc_id = refreshed.dc_id;
                }
                locator.file_reference = refreshed.file_reference;
                refreshed_any = true;
            }
            Err(err) => return Err(err),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedRemoteDestination {
    pub destination_kind: String,
    pub chat_id: i64,
    pub bare_id: i64,
    pub title: String,
}

pub trait TelegramDestinationCreator: Send + Sync {
    fn create_destination(
        &self,
        owner: i64,
        session_id: i64,
        destination_kind: &str,
        title: &str,
        about: &str,
    ) -> impl Future<Output = Result<CreatedRemoteDestination, laravel::Error>> + Send;
}

pub struct LiveDestinationCreator;

#[cfg(not(feature = "grammers-client"))]
impl TelegramDestinationCreator for LiveDestinationCreator {
    async fn create_destination(
        &self,
        _owner: i64,
        _session_id: i64,
        _destination_kind: &str,
        _title: &str,
        _about: &str,
    ) -> Result<CreatedRemoteDestination, laravel::Error> {
        Err(DiscoveryError::FeatureDisabled.into_laravel_error())
    }
}

#[cfg(feature = "grammers-client")]
impl TelegramDestinationCreator for LiveDestinationCreator {
    async fn create_destination(
        &self,
        owner: i64,
        session_id: i64,
        destination_kind: &str,
        title: &str,
        about: &str,
    ) -> Result<CreatedRemoteDestination, laravel::Error> {
        let backend = LiveDiscoveryBackend::connect(owner, session_id).await?;
        let created = {
            let mut guard = backend.runtime.lock().await;
            let runtime = guard
                .as_mut()
                .ok_or_else(|| DiscoveryError::Unavailable("Discovery runtime closed.".into()).into_laravel_error())?;
            runtime
                .create_storage_destination(destination_kind, title, about)
                .await
                .map_err(DiscoveryError::into_laravel_error)
        };
        let shutdown_res = backend.shutdown().await;
        let result = created?;
        shutdown_res?;
        Ok(result)
    }
}

#[cfg(not(feature = "grammers-client"))]
pub struct LiveDiscoveryBackend;

#[cfg(not(feature = "grammers-client"))]
impl LiveDiscoveryBackend {
    pub async fn connect(_owner: i64, _session_id: i64) -> laravel::Result<Self> {
        Err(DiscoveryError::FeatureDisabled.into_laravel_error())
    }

    pub async fn shutdown(self) -> laravel::Result<()> {
        Ok(())
    }
}

#[cfg(not(feature = "grammers-client"))]
impl TelegramDiscoveryBackend for LiveDiscoveryBackend {
    async fn list_dialogs(
        &self,
        _limit: usize,
        _offset: usize,
        _kind_filter: Option<&str>,
        _query: Option<&str>,
    ) -> Result<DialogListPage, DiscoveryError> {
        Err(DiscoveryError::FeatureDisabled)
    }

    async fn list_messages(
        &self,
        _peer_kind: &str,
        _external_chat_id: &str,
        _limit: usize,
        _offset_id: Option<i32>,
        _media_filter: Option<&str>,
    ) -> Result<ScannedMessagesPage, DiscoveryError> {
        Err(DiscoveryError::FeatureDisabled)
    }

    async fn refresh_document_reference(
        &self,
        _peer_kind: &str,
        _external_chat_id: &str,
        _message_id: i32,
        _expected_document_id: i64,
    ) -> Result<RefreshedDocumentRef, DiscoveryError> {
        Err(DiscoveryError::FeatureDisabled)
    }

    async fn read_document_chunk(
        &self,
        _locator: &RawDocumentLocator,
        _offset: i64,
        _limit: i32,
    ) -> Result<Vec<u8>, DiscoveryError> {
        Err(DiscoveryError::FeatureDisabled)
    }
}

#[cfg(feature = "grammers-client")]
fn map_discovery_connect_error(err: laravel::Error) -> laravel::Error {
    use crate::domains::telegram::actions::registry::SessionError;
    use crate::domains::transfers::durable::spool::SpoolError;
    if let Some(session_err) = err.downcast_ref::<SessionError>() {
        match session_err {
            SessionError::Unavailable => {
                return laravel::abort_with(409, "Telegram connection is currently busy in another process.");
            }
            SessionError::Corrupt | SessionError::Identity => {
                return laravel::abort_with(409, "Telegram session data is invalid; please reconnect.");
            }
            SessionError::ProxyBeforeDispatch => {
                return laravel::abort_with(502, "Could not connect to Telegram through the assigned proxy route.");
            }
            SessionError::Remote => {
                return laravel::abort_with(504, "Telegram did not respond in time over the assigned route.");
            }
            _ => {}
        }
    }
    if let Some(spool_err) = err.downcast_ref::<SpoolError>() {
        match spool_err {
            SpoolError::Quota => {
                return laravel::abort_with(
                    503,
                    "Spool quota exceeded or configuration differs from the persisted budget.",
                );
            }
            SpoolError::Busy => {
                return laravel::abort_with(409, "Telegram connection is currently busy in another process.");
            }
            _ => {}
        }
    }
    err
}

#[cfg(feature = "grammers-client")]
fn session_discovery_gate(session_id: i64) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock, Weak};

    static GATES: OnceLock<Mutex<HashMap<i64, Weak<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let mut map = GATES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if map.len() > 256 {
        map.retain(|_, weak| weak.strong_count() > 0);
    }
    if let Some(existing) = map.get(&session_id).and_then(Weak::upgrade) {
        return existing;
    }
    let gate = Arc::new(tokio::sync::Mutex::new(()));
    map.insert(session_id, Arc::downgrade(&gate));
    gate
}

#[cfg(feature = "grammers-client")]
async fn try_recover_stale_local_lock(owner: i64, session_id: i64) -> laravel::Result<bool> {
    use crate::domains::telegram::actions::registry::{self, OwnershipHealth};

    let info = registry::info(owner, session_id).await?;
    if !info.owned || info.ownership_health != OwnershipHealth::Stale {
        return Ok(false);
    }
    let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
    Ok(registry::recover_stale_local(&spool, owner, session_id, info.fence)
        .await
        .is_ok())
}

#[cfg(feature = "grammers-client")]
enum ShutdownTask {
    Spawned(tokio::task::JoinHandle<laravel::Result<()>>),
    Inline(Box<super::runtime::Runtime>, Option<tokio::sync::OwnedMutexGuard<()>>),
}

#[cfg(feature = "grammers-client")]
fn spawn_runtime_shutdown(
    runtime: super::runtime::Runtime,
    gate_guard: Option<tokio::sync::OwnedMutexGuard<()>>,
    context: Option<laravel::context::Context>,
) -> ShutdownTask {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return ShutdownTask::Inline(Box::new(runtime), gate_guard);
    };
    let Some(context) = context.or_else(laravel::context::Context::current) else {
        return ShutdownTask::Inline(Box::new(runtime), gate_guard);
    };
    ShutdownTask::Spawned(handle.spawn(context.scope(async move {
        let _gate = gate_guard;
        let result = runtime.shutdown().await;
        if let Err(err) = &result {
            tracing::warn!(
                error = %err,
                "Failed to cleanly release Telegram discovery session"
            );
        }
        result
    })))
}

#[cfg(feature = "grammers-client")]
pub struct LiveDiscoveryBackend {
    runtime: tokio::sync::Mutex<Option<super::runtime::Runtime>>,
    session_gate: std::sync::Mutex<Option<tokio::sync::OwnedMutexGuard<()>>>,
    context: std::sync::Mutex<Option<laravel::context::Context>>,
}

#[cfg(feature = "grammers-client")]
impl Drop for LiveDiscoveryBackend {
    fn drop(&mut self) {
        let runtime = self.runtime.get_mut().take();
        let gate_guard = self.session_gate.get_mut().unwrap_or_else(|e| e.into_inner()).take();
        let context = self.context.get_mut().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(runtime) = runtime {
            // Cancelled HTTP futures drop outside `Context::current()`, so reuse the captured context.
            match spawn_runtime_shutdown(runtime, gate_guard, context) {
                ShutdownTask::Spawned(_) => {}
                ShutdownTask::Inline(runtime, gate_guard) => {
                    drop(runtime);
                    drop(gate_guard);
                }
            }
        }
    }
}

#[cfg(feature = "grammers-client")]
impl LiveDiscoveryBackend {
    pub async fn connect(owner: i64, session_id: i64) -> laravel::Result<Self> {
        use crate::domains::telegram::actions::registry::SessionError;
        use crate::domains::transfers::durable::spool::SpoolError;
        use std::time::Duration;

        super::super::actions::discovery::ensure_authorized_session(owner, session_id).await?;
        let context = laravel::context::Context::current();
        let gate_guard = tokio::time::timeout(Duration::from_secs(40), session_discovery_gate(session_id).lock_owned())
            .await
            .map_err(|_| laravel::abort_with(409, "Telegram connection is currently busy in another process."))?;

        let (api_id, _api_hash, proxy_url, allow_direct) =
            super::browser_auth::resolve_runtime_params(owner, session_id).await?;

        let backoffs_ms = [350_u64, 850_u64, 1500_u64];
        let mut attempt = 0_usize;
        let runtime = loop {
            match super::runtime::Runtime::start_for_browser_auth(
                owner,
                session_id,
                api_id,
                proxy_url.clone(),
                allow_direct,
            )
            .await
            {
                Ok(rt) => break rt,
                Err(err) => {
                    let is_session_busy = matches!(err.downcast_ref::<SessionError>(), Some(SessionError::Unavailable));
                    let is_spool_busy = matches!(err.downcast_ref::<SpoolError>(), Some(SpoolError::Busy));
                    if attempt == 0
                        && is_session_busy
                        && try_recover_stale_local_lock(owner, session_id).await.unwrap_or(false)
                    {
                        attempt += 1;
                        continue;
                    }
                    if (is_session_busy || is_spool_busy) && attempt < backoffs_ms.len() {
                        let delay = Duration::from_millis(backoffs_ms[attempt]);
                        attempt += 1;
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_discovery_connect_error(err));
                }
            }
        };

        let backend = Self {
            runtime: tokio::sync::Mutex::new(Some(runtime)),
            session_gate: std::sync::Mutex::new(Some(gate_guard)),
            context: std::sync::Mutex::new(context),
        };
        let restore_result = {
            let mut guard = backend.runtime.lock().await;
            let rt = guard
                .as_mut()
                .ok_or_else(|| DiscoveryError::Unavailable("Discovery runtime closed.".into()).into_laravel_error())?;
            rt.restore().await
        };
        match restore_result {
            Ok(super::runtime::AuthOutcome::Authorized(_)) => Ok(backend),
            Ok(_) => {
                let _ = backend.shutdown().await;
                Err(DiscoveryError::Unauthorized.into_laravel_error())
            }
            Err(err) => {
                let _ = backend.shutdown().await;
                Err(map_discovery_connect_error(err))
            }
        }
    }

    pub async fn shutdown(self) -> laravel::Result<()> {
        let runtime = self.runtime.lock().await.take();
        let gate_guard = self.session_gate.lock().unwrap_or_else(|e| e.into_inner()).take();
        let context = self.context.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(runtime) = runtime {
            match spawn_runtime_shutdown(runtime, gate_guard, context) {
                ShutdownTask::Spawned(join) => join
                    .await
                    .map_err(|_| laravel::abort_with(500, "Telegram discovery session shutdown task failed."))?,
                ShutdownTask::Inline(runtime, _gate_guard) => (*runtime).shutdown().await,
            }
        } else {
            Ok(())
        }
    }
}

#[cfg(feature = "grammers-client")]
impl TelegramDiscoveryBackend for LiveDiscoveryBackend {
    async fn list_dialogs(
        &self,
        limit: usize,
        offset: usize,
        kind_filter: Option<&str>,
        query: Option<&str>,
    ) -> Result<DialogListPage, DiscoveryError> {
        let mut guard = self.runtime.lock().await;
        let runtime = guard
            .as_mut()
            .ok_or_else(|| DiscoveryError::Unavailable("Discovery runtime closed.".into()))?;
        runtime.list_dialogs(limit, offset, kind_filter, query).await
    }

    async fn list_messages(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
        limit: usize,
        offset_id: Option<i32>,
        media_filter: Option<&str>,
    ) -> Result<ScannedMessagesPage, DiscoveryError> {
        let mut guard = self.runtime.lock().await;
        let runtime = guard
            .as_mut()
            .ok_or_else(|| DiscoveryError::Unavailable("Discovery runtime closed.".into()))?;
        runtime
            .list_messages(peer_kind, external_chat_id, limit, offset_id, media_filter)
            .await
    }

    async fn refresh_document_reference(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
        message_id: i32,
        expected_document_id: i64,
    ) -> Result<RefreshedDocumentRef, DiscoveryError> {
        let mut guard = self.runtime.lock().await;
        let runtime = guard
            .as_mut()
            .ok_or_else(|| DiscoveryError::Unavailable("Discovery runtime closed.".into()))?;
        runtime
            .refresh_document_reference(peer_kind, external_chat_id, message_id, expected_document_id)
            .await
    }

    async fn read_document_chunk(
        &self,
        locator: &RawDocumentLocator,
        offset: i64,
        limit: i32,
    ) -> Result<Vec<u8>, DiscoveryError> {
        let mut guard = self.runtime.lock().await;
        let runtime = guard
            .as_mut()
            .ok_or_else(|| DiscoveryError::Unavailable("Discovery runtime closed.".into()))?;
        runtime.read_document_chunk(locator, offset, limit).await
    }
}

#[cfg(all(test, feature = "grammers-client"))]
mod tests {
    use super::*;
    use crate::domains::telegram::{
        actions::registry::{self, ConnectionKind},
        services::{runtime::Runtime, session::PostgresSession},
    };
    use crate::models::User;
    use grammers_client::session::Session;
    use laravel::db;
    use std::time::Duration;

    fn discovery_test_app() -> laravel::Application {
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

    #[laravel::test(app = discovery_test_app)]
    async fn dropping_live_discovery_backend_releases_session_ownership_and_unblocks_gate() -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 987654321, false, 2).await?;
        initial.close().await?;

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let runtime = Runtime::start_for_browser_auth(owner, id, 1, Some(route), false).await?;
        let gate_guard = session_discovery_gate(id).lock_owned().await;
        let backend = LiveDiscoveryBackend {
            runtime: tokio::sync::Mutex::new(Some(runtime)),
            session_gate: std::sync::Mutex::new(Some(gate_guard)),
            context: std::sync::Mutex::new(laravel::context::Context::current()),
        };

        assert!(registry::info(owner, id).await?.owned);

        // Simulate Axum cancelling/dropping an aborted HTTP request without calling shutdown().
        drop(backend);

        // The next caller acquires the gate only once detached shutdown completes.
        let next_guard = tokio::time::timeout(Duration::from_secs(5), session_discovery_gate(id).lock_owned())
            .await
            .map_err(|_| laravel::abort_with(500, "Discovery session gate stayed blocked after Drop"))?;
        drop(next_guard);

        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn dropping_live_discovery_backend_outside_laravel_context_releases_ownership() -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 987654323, false, 2).await?;
        initial.close().await?;

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let runtime = Runtime::start_for_browser_auth(owner, id, 1, Some(route), false).await?;
        let gate_guard = session_discovery_gate(id).lock_owned().await;
        let backend = LiveDiscoveryBackend {
            runtime: tokio::sync::Mutex::new(Some(runtime)),
            session_gate: std::sync::Mutex::new(Some(gate_guard)),
            context: std::sync::Mutex::new(laravel::context::Context::current()),
        };

        assert!(registry::info(owner, id).await?.owned);

        // Cancelled Hyper/Axum request futures unwind their TaskLocal Context before dropping inner state.
        let drop_task = tokio::spawn(async move {
            assert!(laravel::context::Context::current().is_none());
            drop(backend);
        });
        drop_task
            .await
            .map_err(|_| laravel::abort_with(500, "Dropping LiveDiscoveryBackend panicked outside Laravel context"))?;

        let next_guard = tokio::time::timeout(Duration::from_secs(5), session_discovery_gate(id).lock_owned())
            .await
            .map_err(|_| laravel::abort_with(500, "Discovery session gate stayed blocked after Drop"))?;
        drop(next_guard);

        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn stale_local_lock_recovers_while_healthy_lock_is_never_stolen() -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 987654322, false, 2).await?;
        initial.close().await?;

        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let guarded = PostgresSession::open_guarded(owner, id, &spool).await?;
        let session_guard = spool.lock_session(owner, id, false);
        assert!(session_guard.is_err(), "active flock must prevent second lock");
        assert!(!try_recover_stale_local_lock(owner, id).await?);

        // Release the process flock without releasing the DB owner_token (simulating abrupt process death).
        drop(guarded);
        assert!(registry::info(owner, id).await?.owned);
        assert!(
            !try_recover_stale_local_lock(owner, id).await?,
            "healthy recent heartbeat lock must not be recovered"
        );

        // Age heartbeat past the 90-second staleness window.
        db::query!(
            "UPDATE telegram_sessions
             SET last_heartbeat_at = clock_timestamp() - interval '120 seconds'
             WHERE id={id} AND user_id={owner}"
        )
        .update()
        .await?;
        assert!(try_recover_stale_local_lock(owner, id).await?);
        assert!(!registry::info(owner, id).await?.owned);

        let receipts = db::query!(
            "SELECT COUNT(*) FROM telegram_session_recovery_receipts WHERE session_id={id} AND user_id={owner}"
        )
        .scalar::<i64>()
        .await?;
        assert_eq!(receipts, Some(1));
        Ok(())
    }
}

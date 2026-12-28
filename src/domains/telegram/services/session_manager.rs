//! One verified Grammers sender per (owner, connection), shared by independent work classes.
use super::{
    discovery::DiscoveryError,
    proxy::ProxyRoute,
    registry::{self, SessionError},
    runtime::Runtime,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

type Key = (i64, i64);
const MAX_SESSIONS: usize = 32;
const PLAYBACK_SLOTS: usize = 4;
const IDLE: Duration = Duration::from_secs(20);

#[derive(Clone, PartialEq)]
pub(crate) struct Route {
    pub(crate) api_id: i32,
    pub(crate) proxy: Option<ProxyRoute>,
    pub(crate) direct: bool,
}

impl Route {
    pub(crate) async fn for_account(owner: i64, id: i64) -> laravel::Result<Self> {
        let (api_id, _, proxy, direct) = super::browser_auth::resolve_runtime_params(owner, id).await?;
        Ok(Self {
            api_id,
            direct: direct && proxy.is_none(),
            proxy,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Work {
    Playback,
    Browse,
    Sync,
    Transfer,
    Inbox,
    Notification,
}

struct Connection {
    route: Route,
    owner: Arc<SessionOwner>,
}

struct Slot {
    connection: tokio::sync::Mutex<Option<Connection>>,
    lanes: [Arc<Semaphore>; 6],
    used: Mutex<Instant>,
}

impl Slot {
    fn new() -> Self {
        Self {
            connection: tokio::sync::Mutex::new(None),
            lanes: [PLAYBACK_SLOTS, 2, 1, 1, 1, 1].map(|size| Arc::new(Semaphore::new(size))),
            used: Mutex::new(Instant::now()),
        }
    }
    async fn permit(&self, work: Work) -> laravel::Result<OwnedSemaphorePermit> {
        let lane = self.lanes[work as usize].clone();
        tokio::time::timeout(Duration::from_secs(40), lane.acquire_owned())
            .await
            .map_err(|_| laravel::abort_with(503, "Telegram operation queue timed out."))?
            .map_err(|_| SessionError::Unavailable.into())
    }
    async fn close(&self) -> laravel::Result<()> {
        let mut state = self.connection.lock().await;
        if let Some(connection) = state.take() {
            let owner = Arc::try_unwrap(connection.owner).map_err(|_| SessionError::Unavailable)?;
            owner.shutdown().await?;
        }
        Ok(())
    }
}

// The supervisor retains warm senders. Without it, concurrent web requests share
// an entry only for the lifetime of their handles, including aborted responses.
#[derive(Default)]
pub(crate) struct SessionPool {
    slots: Mutex<HashMap<Key, Arc<Slot>>>,
}
tokio::task_local! { static CURRENT: Arc<SessionPool>; }

pub(crate) fn supervised() -> bool {
    CURRENT.try_with(|_| ()).is_ok()
}

impl SessionPool {
    pub(crate) async fn scope<F: std::future::Future>(self: &Arc<Self>, task: F) -> F::Output {
        CURRENT.scope(self.clone(), task).await
    }
    fn slot(&self, key: Key) -> laravel::Result<Arc<Slot>> {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if slots.len() >= MAX_SESSIONS && !slots.contains_key(&key) {
            return Err(laravel::abort_with(503, "Telegram session capacity reached."));
        }
        Ok(slots.entry(key).or_insert_with(|| Arc::new(Slot::new())).clone())
    }
    pub(crate) fn owned_ids(&self) -> Vec<i64> {
        self.slots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(|(&(_, id), slot)| slot.connection.try_lock().ok()?.as_ref().map(|_| id))
            .collect()
    }
    pub(crate) async fn retire(&self, key: Key) -> laravel::Result<()> {
        let slot = {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            if slots.get(&key).is_some_and(|slot| Arc::strong_count(slot) > 1) {
                return Err(laravel::abort_with(
                    409,
                    "Telegram connection is currently busy in another process.",
                ));
            }
            slots.remove(&key)
        };
        if let Some(slot) = slot {
            slot.close().await?;
        }
        Ok(())
    }
    pub(crate) async fn drain(&self, stopping: bool) -> laravel::Result<()> {
        // A disconnected response may still be finishing its current bounded chunk.
        if stopping {
            tokio::time::timeout(Duration::from_secs(120), async {
                while self
                    .slots
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .values()
                    .any(|slot| Arc::strong_count(slot) > 1)
                {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .map_err(|_| SessionError::Shutdown)?;
        }
        let pending = {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            let mut pending = Vec::new();
            slots.retain(|_, slot| {
                if Arc::strong_count(slot) == 1
                    && (stopping || slot.used.lock().unwrap_or_else(|e| e.into_inner()).elapsed() >= IDLE)
                {
                    pending.push(slot.clone());
                    false
                } else {
                    true
                }
            });
            pending
        };
        // A slow sender shutdown must not delay unrelated accounts.
        let results = futures_util::future::join_all(pending.iter().map(|slot| slot.close())).await;
        let outcome = results.into_iter().collect::<laravel::Result<()>>();
        if stopping && !self.slots.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            return Err(SessionError::Shutdown.into());
        }
        outcome
    }
}

type LocalSlots = HashMap<(String, Key), Weak<Slot>>;
fn current_slot(key: Key) -> laravel::Result<Arc<Slot>> {
    if let Ok(slot) = CURRENT.try_with(|pool| pool.slot(key)) {
        return slot;
    }
    static LOCAL: OnceLock<Mutex<LocalSlots>> = OnceLock::new();
    let key = (
        laravel::config().section::<crate::config::SpoolStorage>().path.clone(),
        key,
    );
    let mut slots = LOCAL
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    slots.retain(|_, slot| slot.strong_count() > 0);
    if let Some(slot) = slots.get(&key).and_then(Weak::upgrade) {
        return Ok(slot);
    }
    if slots.len() >= MAX_SESSIONS {
        return Err(laravel::abort(503));
    }
    let slot = Arc::new(Slot::new());
    slots.insert(key, Arc::downgrade(&slot));
    Ok(slot)
}

pub(crate) async fn is_shared(user: i64, id: i64) -> laravel::Result<bool> {
    use super::session_broker::{self, Command};
    if let Some(shared) = session_broker::request(user, Command::IsShared { session: id }).await? {
        return Ok(shared);
    }
    let slot = current_slot((user, id))?;
    let state = slot.connection.lock().await;
    Ok(state
        .as_ref()
        .and_then(|c| c.owner.runtime.as_ref())
        .and_then(Runtime::verified_account)
        .is_some())
}

pub(crate) struct SharedSession {
    owner: Arc<SessionOwner>,
    slot: Arc<Slot>,
    _permit: OwnedSemaphorePermit,
}
impl std::ops::Deref for SharedSession {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        self.owner.runtime.as_ref().expect("leased sender")
    }
}

impl SharedSession {
    pub(crate) fn playback_active(&self) -> bool {
        self.slot.lanes[Work::Playback as usize].available_permits() < PLAYBACK_SLOTS
    }

    pub(crate) async fn acquire(user: i64, id: i64, route: Route, work: Work) -> laravel::Result<Self> {
        let slot = current_slot((user, id))?;
        let permit = slot.permit(work).await?;
        let mut state = tokio::time::timeout(Duration::from_secs(32), slot.connection.lock())
            .await
            .map_err(|_| laravel::abort_with(503, "Telegram operation queue timed out."))?;
        let info = registry::info(user, id).await?;
        if info.state != registry::SessionState::Authorized || info.account_id.is_none() {
            return Err(SessionError::Identity.into());
        }
        super::rpc::ensure_ready(user, id).await?;
        if let Some(active) = state.as_ref()
            && (active.route != route
                || active.owner.runtime.as_ref().and_then(Runtime::verified_account) != info.account_id)
        {
            if Arc::strong_count(&active.owner) > 1 {
                return Err(SessionError::Unavailable.into());
            }
            let old = state.take().ok_or(SessionError::Unavailable)?;
            Arc::try_unwrap(old.owner)
                .map_err(|_| SessionError::Unavailable)?
                .shutdown()
                .await?;
        }
        if state.is_none() {
            let owner = SessionOwner::connect(user, id, route.clone(), Duration::from_secs(20)).await?;
            if owner.runtime.as_ref().and_then(Runtime::verified_account) != info.account_id {
                owner.shutdown().await?;
                return Err(SessionError::Identity.into());
            }
            *state = Some(Connection {
                route,
                owner: Arc::new(owner),
            });
        }
        let owner = state.as_ref().ok_or(SessionError::Unavailable)?.owner.clone();
        drop(state);
        let session = Self {
            owner,
            slot,
            _permit: permit,
        };
        session.check_shared_ownership().await?;
        Ok(session)
    }

    pub(crate) async fn release(self) -> laravel::Result<()> {
        let Self { owner, slot, _permit } = self;
        drop(owner);
        *slot.used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        if let Ok(last) = Arc::try_unwrap(slot) {
            last.close().await?;
        }
        Ok(())
    }
}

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

pub(in crate::domains::telegram) async fn try_recover_stale_local_lock(
    owner: i64,
    session_id: i64,
) -> laravel::Result<bool> {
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

enum ShutdownTask {
    Spawned(tokio::task::JoinHandle<laravel::Result<()>>),
    Inline(Box<super::runtime::Runtime>, Option<tokio::sync::OwnedMutexGuard<()>>),
}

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
        let result = runtime.shutdown_shared().await;
        if let Err(err) = &result {
            tracing::warn!(
                detail = %super::privacy::redact_log_text(&err.to_string()),
                "Failed to cleanly release Telegram discovery session"
            );
        }
        result
    })))
}

struct SessionOwner {
    runtime: Option<Runtime>,
    session_gate: Option<tokio::sync::OwnedMutexGuard<()>>,
    context: Option<laravel::context::Context>,
}

impl Drop for SessionOwner {
    fn drop(&mut self) {
        let runtime = self.runtime.take();
        let gate_guard = self.session_gate.take();
        let context = self.context.take();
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

impl SessionOwner {
    async fn connect(owner: i64, session_id: i64, route: Route, deadline: Duration) -> laravel::Result<Self> {
        let gate_guard = tokio::time::timeout(
            std::time::Duration::from_secs(40),
            session_discovery_gate(session_id).lock_owned(),
        )
        .await
        .map_err(|_| laravel::abort_with(409, "Telegram connection is currently busy in another process."))?;

        // Cancellation between acquiring the DB lease and constructing the Drop guard would strand ownership.
        let mut backend = laravel::task::spawn(Self::start_guarded(owner, session_id, gate_guard, route)).await??;
        let restore_result = backend
            .runtime
            .as_mut()
            .ok_or(SessionError::Unavailable)?
            .restore_shared(deadline)
            .await;
        match restore_result {
            Ok(super::runtime::AuthOutcome::Authorized(_)) => Ok(backend),
            Ok(_) => {
                let _ = backend.shutdown().await;
                Err(DiscoveryError::Unauthorized.into_laravel_error())
            }
            Err(err) => {
                let failed_to_open = backend.runtime.as_ref().is_some_and(Runtime::failed_to_open_tunnel);
                backend.shutdown().await?;
                if matches!(err.downcast_ref::<SessionError>(), Some(SessionError::Remote)) && failed_to_open {
                    return Err(DiscoveryError::ProxyUnavailable.into_laravel_error());
                }
                Err(err)
            }
        }
    }

    async fn start_guarded(
        owner: i64,
        session_id: i64,
        gate_guard: tokio::sync::OwnedMutexGuard<()>,
        route: Route,
    ) -> laravel::Result<Self> {
        use crate::domains::transfers::durable::spool::SpoolError;
        let Route {
            api_id,
            proxy: proxy_url,
            direct: allow_direct,
        } = route;
        let backoffs_ms = [350_u64, 850_u64, 1500_u64];
        let mut attempt = 0_usize;
        let mut waiter = None;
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
                    if is_spool_busy
                        && registry::info(owner, session_id).await?.ownership_health == registry::OwnershipHealth::Stale
                    {
                        return Err(laravel::abort_with(
                            503,
                            "Telegram worker stopped responding. Restart the Telegram supervisor.",
                        ));
                    }
                    if attempt == 0
                        && is_session_busy
                        && try_recover_stale_local_lock(owner, session_id).await.unwrap_or(false)
                    {
                        attempt += 1;
                        continue;
                    }
                    if (is_session_busy || is_spool_busy) && attempt < backoffs_ms.len() {
                        if waiter.is_none() {
                            waiter = laravel::config()
                                .section::<crate::config::SpoolStorage>()
                                .open()
                                .and_then(|spool| spool.request_session_yield(owner, session_id))
                                .unwrap_or(None);
                        }
                        let delay = Duration::from_millis(backoffs_ms[attempt]);
                        attempt += 1;
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(err);
                }
            }
        };

        Ok(Self {
            runtime: Some(runtime),
            session_gate: Some(gate_guard),
            context: laravel::context::Context::current(),
        })
    }

    async fn shutdown(mut self) -> laravel::Result<()> {
        let runtime = self.runtime.take();
        let gate_guard = self.session_gate.take();
        let context = self.context.take();
        if let Some(runtime) = runtime {
            match spawn_runtime_shutdown(runtime, gate_guard, context) {
                ShutdownTask::Spawned(join) => join
                    .await
                    .map_err(|_| laravel::abort_with(500, "Telegram discovery session shutdown task failed."))?,
                ShutdownTask::Inline(runtime, _gate_guard) => (*runtime).shutdown_shared().await,
            }
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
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

    const FIXTURE_KEY: &str = "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn discovery_test_app() -> laravel::Application {
        crate::testing::configure()
            .with_env("APP_KEY", FIXTURE_KEY)
            .with_config(|config, _| {
                let root = tempfile::tempdir().expect("private session lock root");
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
                config.set(crate::config::TelegramLogin {
                    api_id: 1,
                    api_hash: "test-only".into(),
                    phone: String::new(),
                    proxy_url: String::new(),
                });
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

    fn music_page() -> super::super::discovery::ScannedMessagesPage {
        use crate::domains::telegram::dto::discovery::{DiscoveredDocument, RawDiscoveredMessage, RawDocumentLocator};
        super::super::discovery::ScannedMessagesPage {
            chat_title: "Station".into(),
            next_offset_id: None,
            has_more: false,
            messages: vec![RawDiscoveredMessage {
                message_id: 37,
                chat_title: "Station".into(),
                message_date_unix: None,
                caption: String::new(),
                document: Some(DiscoveredDocument {
                    message_id: 37,
                    document_id: "907".into(),
                    dc_id: 2,
                    filename: "fixture.mp3".into(),
                    mime_type: "audio/mpeg".into(),
                    size_bytes: 600 * 1024,
                    media_kind: "audio".into(),
                    title: "Fixture".into(),
                    artist: "Artist".into(),
                    album: String::new(),
                    duration_seconds: 30,
                    width: None,
                    height: None,
                    has_file_reference: true,
                }),
                raw_locator: Some(RawDocumentLocator {
                    peer_kind: "channel".into(),
                    external_chat_id: "-1001234567890".into(),
                    message_id: 37,
                    document_id: 907,
                    access_hash: 100,
                    dc_id: 2,
                    file_reference: vec![1, 2, 3],
                }),
            }],
        }
    }

    #[tokio::test]
    #[ignore = "web client subprocess for shared sender test"]
    async fn web_sync_client() -> laravel::Result<()> {
        use crate::domains::{
            media::dto::library::{SyncChatTracksResult, SyncStage},
            telegram::services::session_broker::{self, Command},
        };
        let owner = std::env::var("ROXI_TEST_BROKER_USER")?.parse()?;
        let chat = std::env::var("ROXI_TEST_BROKER_CHAT")?.parse()?;
        let app = crate::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_env("APP_KEY", FIXTURE_KEY)
            .with_env("ROXIFILE_SPOOL_PATH", std::env::var("ROXI_TEST_BROKER_ROOT")?)
            .with_env("ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES", "67108864")
            .with_env("ROXIFILE_SPOOL_USER_LIMIT_BYTES", "67108864")
            .with_env("ROXIFILE_SPOOL_MIN_FREE_BYTES", "0")
            .create();
        app.scope(async || {
            let (progress, mut stages) = tokio::sync::mpsc::channel(8);
            let result = session_broker::request_reporting::<SyncChatTracksResult>(
                owner,
                Command::Sync {
                    chat,
                    session: None,
                    full: false,
                    limit: None,
                    playlist_id: None,
                },
                Some(&progress),
            )
            .await?
            .expect("worker unavailable");
            assert_eq!(stages.try_recv()?, SyncStage::Connecting);
            assert_eq!(stages.try_recv()?, SyncStage::Fetching);
            assert_eq!(stages.try_recv()?, SyncStage::Indexing { scanned: 1 });
            assert_eq!(stages.try_recv()?, SyncStage::Saving { tracks: 1 });
            assert_eq!(
                stages.try_recv()?,
                SyncStage::PageSaved {
                    pages: 1,
                    scanned: 1,
                    inserted: 1,
                    total_tracks: 1
                }
            );
            assert_eq!(result.inserted, 1);
            assert_eq!(result.chat.last_synced_message_id, 37);
            println!("WEB_SYNC_FINISHED");
            Ok(())
        })
        .await
    }

    async fn sync_during_playback(
        owner: i64,
        id: i64,
        transfer: &SharedSession,
        refill: Arc<tokio::sync::Notify>,
    ) -> laravel::Result<()> {
        use crate::domains::{
            media::{actions::library, dto::library::UpsertMediaChatInput},
            telegram::actions::discovery,
        };
        let actor = discovery::broker_actor(owner).await?;
        let chat = library::upsert_chat(
            &actor,
            UpsertMediaChatInput {
                session_id: Some(id),
                peer_kind: "channel".into(),
                external_chat_id: "-1001234567890".into(),
                title: "Station".into(),
                username: None,
            },
        )
        .await?;
        let indexed =
            discovery::index_message_page(owner, id, "channel".into(), "-1001234567890".into(), music_page()).await?;
        let document = indexed.data[0].indexed_document_id.as_ref().unwrap().parse()?;
        let (first, stream) = discovery::stream_document_range(&actor, document, Some("bytes=0-"), false).await?;
        assert_eq!(first.bytes, vec![1; 512 * 1024]);
        assert!(transfer.playback_active());
        let mut stream = stream.unwrap();
        // The final block cannot complete before a separate web process commits sync.
        let output = tokio::time::timeout(
            Duration::from_secs(10),
            tokio::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "domains::telegram::services::session_manager::tests::web_sync_client",
                    "--ignored",
                    "--nocapture",
                ])
                .env("ROXI_TEST_BROKER_USER", owner.to_string())
                .env("ROXI_TEST_BROKER_CHAT", &chat.id)
                .env(
                    "ROXI_TEST_BROKER_ROOT",
                    &laravel::config().section::<crate::config::SpoolStorage>().path,
                )
                .kill_on_drop(true)
                .output(),
        )
        .await??;
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("WEB_SYNC_FINISHED"),
            "child sync failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(transfer.playback_active());
        refill.notify_one();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), stream.recv())
                .await?
                .unwrap()?,
            vec![2; 88 * 1024]
        );
        assert!(stream.recv().await.is_none());
        Ok(())
    }

    async fn assert_worker_admission(
        app: &laravel::Application,
        owner: i64,
        id: i64,
        pool: &SessionPool,
    ) -> laravel::Result<()> {
        use crate::domains::{
            telegram::{actions::discovery, orchestration},
            transfers::{ByteCount, durable},
        };
        use laravel::testing::prelude::*;
        let actor = discovery::broker_actor(owner).await?;
        let result = app
            .post("/tus")
            .acting_as(&actor)
            .header("tus-resumable", "1.0.0")
            .header("upload-length", "524288")
            .header("roxifile-telegram-session", id.to_string())
            .await;
        result.assert_created();
        let public_id = result.header("location").unwrap().rsplit('/').next().unwrap();
        let transfer = durable::tus_info(owner, public_id).await?.id;
        let ingress = durable::acquire_ingress(owner, transfer, 60).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; 524288]).await?;
        let candidate = orchestration::SessionCandidate {
            user_id: owner,
            session_id: id,
            dc_id: 2,
        };
        assert!(orchestration::candidates(0).await?.is_empty());
        assert_eq!(
            orchestration::candidates_with_owned(0, &pool.owned_ids()).await?,
            vec![candidate]
        );
        assert!(!orchestration::is_ready(candidate, true).await?);
        assert!(orchestration::is_ready_with_owner(candidate, true, true).await?);
        Ok(())
    }

    fn direct_permitted_app() -> laravel::Application {
        crate::testing::configure()
            .with_env("APP_KEY", FIXTURE_KEY)
            .with_env("TELEGRAM_APP_ID", "1")
            .with_env("TELEGRAM_API_HASH", "test-only")
            .with_env("TELEGRAM_ADMIN_ALLOW_DIRECT", "true")
            .create()
    }

    #[laravel::test(app = direct_permitted_app)]
    async fn direct_permission_never_overrides_a_configured_proxy_list() -> laravel::Result<()> {
        use crate::domains::networking::proxy_registry;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        assert!(Route::for_account(owner, id).await?.direct);
        let first = proxy_registry::create(owner, "Primary", &ProxyRoute::parse("socks5://127.0.0.1:1")?).await?;
        let second = proxy_registry::create(owner, "Backup", &ProxyRoute::parse("http://127.0.0.1:2")?).await?;
        proxy_registry::assign_many(owner, id, &[first, second], 3).await?;
        let route = Route::for_account(owner, id).await?;
        assert!(!route.direct);
        proxy_registry::assign_many(owner, id, &[first, second], 2).await?;
        assert!(route != Route::for_account(owner, id).await?);
        proxy_registry::configure(owner, first, false, false).await?;
        let backup = Route::for_account(owner, id).await?;
        assert!(!backup.direct);
        assert_eq!(backup.proxy.unwrap().as_str(), "http://127.0.0.1:2");
        proxy_registry::configure(owner, second, false, false).await?;
        assert!(Route::for_account(owner, id).await.is_err());
        proxy_registry::configure(owner, second, true, false).await?;
        db::query!("UPDATE telegram_proxies SET encrypted_route='corrupt' WHERE id={second}")
            .update()
            .await?;
        assert!(Route::for_account(owner, id).await.is_err());
        proxy_registry::assign(owner, id, None).await?;
        assert!(Route::for_account(owner, id).await?.direct);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn login_tries_the_persisted_routes_in_order_before_sending_any_telegram_request() -> laravel::Result<()> {
        use crate::domains::networking::proxy_registry;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let first = TcpListener::bind("127.0.0.1:0").await?;
        let second = TcpListener::bind("127.0.0.1:0").await?;
        let mut proxies = Vec::new();
        for (name, listener) in [("Primary", &first), ("Backup", &second)] {
            let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
            proxies.push(proxy_registry::create(owner, name, &route).await?);
        }
        proxy_registry::assign_many(owner, id, &proxies, 2).await?;
        let route = Route::for_account(owner, id).await?;
        let mut runtime = Runtime::start_for_browser_auth(owner, id, route.api_id, route.proxy, route.direct).await?;
        let reject = async {
            for listener in [&first, &second] {
                for _ in 0..2 {
                    let (mut socket, _) = listener.accept().await?;
                    let mut hello = [0u8; 3];
                    socket.read_exact(&mut hello).await?;
                    assert_eq!(hello, [5, 1, 0]);
                    socket.write_all(&[5, 255]).await?;
                }
            }
            Ok::<(), std::io::Error>(())
        };
        let (server, login) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(
                reject,
                runtime.request_code("+10000000000", "0123456789abcdef0123456789abcdef")
            )
        })
        .await?;
        server?;
        let err = login.unwrap_err();
        assert!(matches!(
            err.downcast_ref::<SessionError>(),
            Some(SessionError::ProxyBeforeDispatch)
        ));
        runtime.shutdown().await?;
        let info = registry::info(owner, id).await?;
        assert_eq!(info.state, registry::SessionState::Pending);
        assert!(!info.owned);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn login_reports_the_live_backup_only_until_its_tunnel_closes() -> laravel::Result<()> {
        use crate::domains::{networking::proxy_registry, telegram::actions::connections::connection_routes};
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let user = User::factory().create().await?;
        let owner = i64::try_from(user.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let first = TcpListener::bind("127.0.0.1:0").await?;
        let second = TcpListener::bind("127.0.0.1:0").await?;
        let mut proxies = Vec::new();
        for (name, listener) in [("Primary", &first), ("Backup", &second)] {
            let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
            proxies.push(proxy_registry::create(owner, name, &route).await?);
        }
        proxy_registry::assign_many(owner, id, &proxies, 1).await?;
        let route = Route::for_account(owner, id).await?;
        let mut runtime = Runtime::start_for_browser_auth(owner, id, route.api_id, route.proxy, false).await?;
        let observe = async {
            let (mut rejected, _) = first.accept().await?;
            rejected.read_exact(&mut [0; 3]).await?;
            rejected.write_all(&[5, 255]).await?;
            let (mut accepted, _) = second.accept().await?;
            accepted.read_exact(&mut [0; 3]).await?;
            accepted.write_all(&[5, 0]).await?;
            accepted.read_exact(&mut [0; 10]).await?;
            accepted.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
            // This loopback fixture stops at the first byte, before a Telegram login can be sent.
            accepted.read_exact(&mut [0; 1]).await?;
            loop {
                let status = connection_routes(&user).await?.remove(0);
                if status.mode == "proxy" {
                    assert!(status.in_use);
                    assert_eq!(status.active_proxies.len(), 1);
                    assert_eq!(status.active_proxies[0].id, proxies[1].to_string());
                    assert_eq!(status.active_proxies[0].name, "Backup");
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            drop(accepted);
            loop {
                let status = connection_routes(&user).await?.remove(0);
                if status.mode == "idle" {
                    assert!(status.in_use);
                    assert!(status.active_proxies.is_empty());
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok::<(), laravel::Error>(())
        };
        let (observed, login) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(
                observe,
                runtime.request_code("+10000000000", "0123456789abcdef0123456789abcdef")
            )
        })
        .await?;
        observed?;
        assert!(login.is_err());
        assert!(!runtime.failed_to_open_tunnel());
        runtime.shutdown().await?;
        assert!(!connection_routes(&user).await?[0].in_use);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn silent_proxy_during_shared_restore_closes_the_socket_and_releases_the_lease() -> laravel::Result<()> {
        use tokio::io::AsyncReadExt;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 987654321, false, 2).await?;
        initial.close().await?;

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = Route {
            api_id: 1,
            proxy: Some(ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?),
            direct: false,
        };
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await?;
            let mut hello = [0u8; 3];
            first.read_exact(&mut hello).await?;
            assert_eq!(hello, [5, 1, 0]);
            // No reply. A timed out restore must actually close the first socket.
            assert_eq!(first.read(&mut hello).await?, 0);
            assert!(
                tokio::time::timeout(Duration::from_millis(120), listener.accept())
                    .await
                    .is_err(),
                "no second diagnostic connection after a timed-out restore"
            );
            Ok::<_, std::io::Error>(())
        });
        let error = tokio::time::timeout(
            Duration::from_secs(4),
            SessionOwner::connect(owner, id, route, Duration::from_millis(300)),
        )
        .await?
        .err()
        .expect("silent proxy");
        tokio::time::timeout(Duration::from_secs(1), server).await???;
        let error = super::super::discovery::map_discovery_connect_error(error);
        assert_eq!(error.status().as_u16(), 502);
        assert!(super::super::discovery::public_error(&error).contains("assigned proxy"));
        assert!(!registry::info(owner, id).await?.owned);
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        PostgresSession::open_guarded(owner, id, &spool).await?.close().await?;
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn shared_sender_multiplexes_web_and_worker_without_releasing_its_fence(
        app: laravel::Application,
    ) -> laravel::Result<()> {
        use crate::domains::{
            networking::{proxy::ProxyRoute, proxy_registry},
            telegram::{
                dto::discovery::{DialogListPage, ListDialogsQuery},
                services::session_broker::{self, Broker, Command},
            },
        };
        use std::os::unix::fs::PermissionsExt;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let stranger = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let proxy = proxy_registry::create(owner, "Local fixture", &ProxyRoute::parse("socks5://127.0.0.1:1")?).await?;
        proxy_registry::assign(owner, id, Some(proxy)).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let _lock = spool.lock_supervisor()?;
        let held = PostgresSession::open_guarded(owner, id, &spool).await?;
        held.set_home_dc_id(2).await?;
        registry::authorize(held.lease(), 987654325, false, 2).await?;
        held.close().await?;
        let pool = Arc::new(SessionPool::default());
        let route = Route::for_account(owner, id).await?;
        let gate = session_discovery_gate(id).lock_owned().await;
        let mut sender = SessionOwner::start_guarded(owner, id, gate, route.clone()).await?;
        // The remote login and media responses are fixtures. The Grammers runner,
        // PostgreSQL lease, private spool, admission and socket are real.
        sender.runtime.as_mut().unwrap().set_verified_fixture(987654325);
        let refill = Arc::new(tokio::sync::Notify::new());
        sender.runtime.as_mut().unwrap().music_fixture = Some((music_page(), refill.clone()));
        *pool.slot((owner, id))?.connection.lock().await = Some(Connection {
            route: route.clone(),
            owner: Arc::new(sender),
        });
        let fence = registry::info(owner, id).await?.fence;
        let dialogs = || Command::Dialogs {
            session: id,
            query: ListDialogsQuery {
                exact: true,
                ..Default::default()
            },
        };
        assert!(
            session_broker::request::<DialogListPage>(owner, dialogs())
                .await?
                .is_none()
        );
        let broker = Broker::start(&spool, pool.clone())?;
        assert_eq!(
            std::fs::metadata(spool.telegram_socket())?.permissions().mode() & 0o777,
            0o600
        );
        let acquire = |work| pool.scope(SharedSession::acquire(owner, id, route.clone(), work));
        assert_worker_admission(&app, owner, id, &pool).await?;
        let transfer = acquire(Work::Transfer).await?;
        assert!(is_shared(owner, id).await?);
        assert!(!transfer.playback_active());
        let sync = acquire(Work::Sync).await?;
        assert!(std::ptr::eq(&*transfer, &*sync));
        let mut waiting = Box::pin(acquire(Work::Sync));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut waiting)
                .await
                .is_err()
        );
        let playback = tokio::time::timeout(Duration::from_secs(2), acquire(Work::Playback)).await??;
        assert!(std::ptr::eq(&*playback, &*sync));
        // No handle in an exact lookup returns an empty result without a Telegram RPC.
        let page = tokio::time::timeout(
            Duration::from_secs(3),
            session_broker::request::<DialogListPage>(owner, dialogs()),
        )
        .await??
        .unwrap();
        assert!(page.data.is_empty());
        assert_eq!(
            session_broker::request::<DialogListPage>(stranger, dialogs())
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            404
        );
        assert_eq!(
            session_broker::request::<()>(owner, Command::Retire { session: id })
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            409
        );
        assert!(spool.lock_session(owner, id, false).is_err());
        assert_eq!(pool.owned_ids(), vec![id]);
        let actor = crate::domains::telegram::actions::discovery::broker_actor(owner).await?;
        assert_eq!(
            crate::domains::telegram::connections::release_session_lock(&actor, id)
                .await
                .err()
                .unwrap()
                .status()
                .as_u16(),
            409
        );
        let other = Route {
            proxy: Some(ProxyRoute::parse("socks5://127.0.0.1:2")?),
            ..route.clone()
        };
        assert!(
            pool.scope(SharedSession::acquire(owner, id, other, Work::Browse))
                .await
                .is_err()
        );
        assert!(transfer.playback_active());
        drop(playback);
        assert!(!transfer.playback_active());
        pool.drain(false).await?;
        sync.check_shared_ownership().await?;
        sync.release().await?;
        let next = tokio::time::timeout(Duration::from_secs(2), waiting).await??;
        assert!(std::ptr::eq(&*next, &*transfer));
        next.release().await?;
        sync_during_playback(owner, id, &transfer, refill).await?;
        // Stop with a media request waiting on the simulated remote. Shutdown must
        // cancel the range without waiting for the rest of the track or closing the worker lease.
        let document = db::query!(
            "SELECT id FROM telegram_chat_documents WHERE user_id={owner} AND session_id={id} AND document_id=907"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        let head =
            crate::domains::telegram::actions::discovery::DocumentRange::prepare(&actor, document, None, true).await?;
        head.check_playback().await?;
        assert_eq!(
            head.output.status_code, 200,
            "a shared sender is not an exclusive busy lease"
        );
        let (_, stream) = session_broker::stream(owner, document, Some("bytes=0-"))
            .await?
            .unwrap();
        assert!(transfer.playback_active());
        tokio::time::timeout(Duration::from_secs(3), broker.shutdown()).await??;
        assert!(stream.unwrap().recv().await.unwrap().is_err());
        transfer.check_shared_ownership().await?;
        let broker = Broker::start(&spool, pool.clone())?;
        transfer.release().await?;
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        super::super::flood::record(owner, id, 30).await?;
        assert_eq!(
            session_broker::request::<DialogListPage>(owner, dialogs())
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            429
        );
        assert!(
            session_broker::request::<()>(owner, Command::Retire { session: id })
                .await?
                .is_some()
        );
        assert!(!registry::info(owner, id).await?.owned);
        broker.shutdown().await?;
        pool.drain(true).await?;
        assert!(!spool.telegram_socket().exists());
        Ok(())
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
        let runtime = Runtime::start_for_browser_auth(owner, id, 1, Some(ProxyRoute::parse(&route)?), false).await?;
        let gate_guard = session_discovery_gate(id).lock_owned().await;
        let backend = SessionOwner {
            runtime: Some(runtime),
            session_gate: Some(gate_guard),
            context: laravel::context::Context::current(),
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
        let runtime = Runtime::start_for_browser_auth(owner, id, 1, Some(ProxyRoute::parse(&route)?), false).await?;
        let gate_guard = session_discovery_gate(id).lock_owned().await;
        let backend = SessionOwner {
            runtime: Some(runtime),
            session_gate: Some(gate_guard),
            context: laravel::context::Context::current(),
        };

        assert!(registry::info(owner, id).await?.owned);

        // Cancelled Hyper/Axum request futures unwind their TaskLocal Context before dropping inner state.
        let drop_task = tokio::spawn(async move {
            assert!(laravel::context::Context::current().is_none());
            drop(backend);
        });
        drop_task
            .await
            .map_err(|_| laravel::abort_with(500, "Dropping SessionOwner panicked outside Laravel context"))?;

        let next_guard = tokio::time::timeout(Duration::from_secs(5), session_discovery_gate(id).lock_owned())
            .await
            .map_err(|_| laravel::abort_with(500, "Discovery session gate stayed blocked after Drop"))?;
        drop(next_guard);

        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn discovery_backoff_requests_a_drained_handoff_and_clears_the_signal() -> laravel::Result<()> {
        use crate::domains::networking::{proxy::ProxyRoute, proxy_registry};

        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let route = ProxyRoute::parse("socks5://127.0.0.1:1")?;
        let proxy = proxy_registry::create(owner, "Local fixture", &route).await?;
        proxy_registry::assign(owner, id, Some(proxy)).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let held = PostgresSession::open_guarded(owner, id, &spool).await?;
        held.set_home_dc_id(2).await?;
        registry::authorize(held.lease(), 987654324, false, 2).await?;
        let gate = session_discovery_gate(id).lock_owned().await;
        // Exercise real discovery startup, stopping before the network restore.
        let handoff = async {
            tokio::time::timeout(Duration::from_secs(2), async {
                while !spool.session_yield_requested(owner, id)? {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                held.close().await
            })
            .await??;
            Ok::<(), laravel::Error>(())
        };
        let route = Route::for_account(owner, id).await?;
        let (backend, ()) = tokio::try_join!(SessionOwner::start_guarded(owner, id, gate, route), handoff)?;
        assert!(!spool.session_yield_requested(owner, id)?);
        assert!(registry::info(owner, id).await?.owned);
        backend.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = discovery_test_app)]
    async fn interactive_waiters_signal_only_the_contended_worker_and_never_take_its_lease() -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let worker = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let http = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let held = PostgresSession::open_guarded(owner, id, &worker).await?;
        assert!(!worker.session_yield_requested(owner, id)?);
        let first = http.request_session_yield(owner, id)?.unwrap();
        let second = http.request_session_yield(owner, id)?.unwrap();
        assert!(worker.session_yield_requested(owner, id)?);
        assert!(!worker.session_yield_requested(owner + 1, id)?);
        assert!(!worker.session_yield_requested(owner, id + 1)?);
        drop(first);
        assert!(worker.session_yield_requested(owner, id)?);
        assert!(http.lock_session(owner, id, false).is_err());
        assert!(registry::info(owner, id).await?.owned);
        held.close().await?;
        let next = PostgresSession::open_guarded(owner, id, &http).await?;
        drop(second);
        assert!(!worker.session_yield_requested(owner, id)?);
        next.close().await?;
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
        let still_held = spool.lock_session(owner, id, false)?;
        let gate = session_discovery_gate(id).lock_owned().await;
        let route = Route {
            api_id: 1,
            proxy: Some(ProxyRoute::parse("socks5://127.0.0.1:1")?),
            direct: false,
        };
        let error = SessionOwner::start_guarded(owner, id, gate, route)
            .await
            .err()
            .expect("stale process");
        assert_eq!(error.status().as_u16(), 503);
        assert!(super::super::discovery::public_error(&error).contains("worker stopped responding"));
        assert!(registry::info(owner, id).await?.owned);
        drop(still_held);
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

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
pub struct LiveDiscoveryBackend {
    runtime: tokio::sync::Mutex<Option<super::runtime::Runtime>>,
}

#[cfg(feature = "grammers-client")]
impl LiveDiscoveryBackend {
    pub async fn connect(owner: i64, session_id: i64) -> laravel::Result<Self> {
        super::super::actions::discovery::ensure_authorized_session(owner, session_id).await?;
        let (api_id, _api_hash, proxy_url, allow_direct) =
            super::browser_auth::resolve_runtime_params(owner, session_id).await?;
        let mut runtime =
            super::runtime::Runtime::start_for_browser_auth(owner, session_id, api_id, proxy_url, allow_direct)
                .await
                .map_err(map_discovery_connect_error)?;
        match runtime.restore().await {
            Ok(super::runtime::AuthOutcome::Authorized(_)) => Ok(Self {
                runtime: tokio::sync::Mutex::new(Some(runtime)),
            }),
            Ok(_) => {
                let _ = runtime.shutdown().await;
                Err(DiscoveryError::Unauthorized.into_laravel_error())
            }
            Err(err) => {
                let _ = runtime.shutdown().await;
                Err(map_discovery_connect_error(err))
            }
        }
    }

    pub async fn shutdown(self) -> laravel::Result<()> {
        if let Some(runtime) = self.runtime.into_inner() {
            runtime.shutdown().await?;
        }
        Ok(())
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

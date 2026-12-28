//! Saved Messages publication and independent bounded destination verification.
use super::{
    provider::{self, ProviderError, UploadBinding, UploadDestination},
    rpc::TemporaryRpcFailure,
};
use crate::domains::transfers::{
    FileSize, Sha256Digest,
    durable::{
        self, DestinationEvidence,
        spool::{PublicationSource, Spool},
    },
};
use laravel::db;
use sha2::{Digest, Sha256};
use std::{future::Future, time::Duration};

const CHUNK: usize = 512 * 1024;
const DEADLINE: Duration = Duration::from_secs(30);
const MAX_REFERENCE_REFRESHES: u8 = 2;
// Bound retries across the entire read-only verification, not per chunk.
const MAX_TEMPORARY_READ_RETRIES: u8 = 2;
const TEMPORARY_READ_BASE_SECONDS: u32 = 5;
const TEMPORARY_READ_CAP_SECONDS: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageLocator {
    pub destination: UploadDestination,
    pub account_id: i64,
    pub message_id: i32,
    pub document_id: i64,
    pub dc_id: i32,
}
impl MessageLocator {
    pub fn key(self) -> String {
        self.destination
            .locator_key(self.account_id, self.message_id, self.document_id, self.dc_id)
    }
}

pub struct PublishRequest {
    pub file_id: i64,
    pub random_id: i64,
    pub parts: u32,
    pub size: FileSize,
    pub md5: String,
    pub filename: String,
    pub caption: String,
}

#[derive(Debug, thiserror::Error)]
pub enum RemoteReadError {
    #[error("Telegram requires a read wait of {0} seconds")]
    RateLimited(u32),
}

/// Only an explicit provider reference-expiry response is eligible for
/// immediate read-only refresh. Other errors retain their existing policy.
#[derive(Debug, thiserror::Error)]
#[error("Telegram file reference expired")]
pub struct FileReferenceExpired;

/// A non-refreshable reference/file identifier rejection.
#[derive(Debug, thiserror::Error)]
#[error("Telegram file reference or identifier is invalid")]
pub struct InvalidFileReference;

pub(crate) fn reference_failure(error: &laravel::Error) -> bool {
    error.downcast_ref::<FileReferenceExpired>().is_some() || error.downcast_ref::<InvalidFileReference>().is_some()
}

pub struct RemoteDocument<L> {
    pub locator: MessageLocator,
    pub size: FileSize,
    pub filename: String,
    pub caption: String,
    pub location: L,
}

/// Internal boundary: only a verified runtime may create the live adapter.
/// All remote results are checked before the fenced completion commit.
pub trait PublicationTransport: Sync {
    type Location: Send + Sync;
    fn scope(&self) -> &str;
    /// Read-only current destination check, before any durable send intent.
    /// This does not prove that temporary uploaded parts still exist.
    fn preflight(&self) -> impl Future<Output = laravel::Result<()>> + Send;
    fn publish(&self, request: &PublishRequest) -> impl Future<Output = laravel::Result<i32>> + Send;
    fn inspect(&self, message_id: i32) -> impl Future<Output = laravel::Result<RemoteDocument<Self::Location>>> + Send;
    fn read_chunk(
        &self,
        location: &Self::Location,
        offset: i64,
    ) -> impl Future<Output = laravel::Result<Vec<u8>>> + Send;
}

fn request(binding: UploadBinding, source: &PublicationSource, random_id: i64) -> laravel::Result<PublishRequest> {
    let (scope, id) = source
        .provider_id
        .rsplit_once(':')
        .ok_or(ProviderError::ScopeMismatch)?;
    let file_id = id.parse::<i64>().map_err(|_| ProviderError::ScopeMismatch)?;
    if scope != binding.scope() || file_id == 0 || random_id == 0 {
        return Err(ProviderError::ScopeMismatch.into());
    }
    Ok(PublishRequest {
        file_id,
        random_id,
        parts: source.parts,
        size: source.size,
        md5: source.md5.clone(),
        filename: format!("roxifile-{}.bin", binding.transfer.get()),
        caption: format!("RoxiFile upload {random_id}"),
    })
}

/// One attempt only. An existing intent (including an ambiguous result) is
/// never automatically republished, even after worker restart.
pub async fn publish_and_verify(
    spool: &Spool,
    transport: &impl PublicationTransport,
    binding: UploadBinding,
) -> laravel::Result<MessageLocator> {
    if provider::read(binding.user_id, binding.transfer).await? != Some(binding) || transport.scope() != binding.scope()
    {
        return Err(ProviderError::ScopeMismatch.into());
    }
    provider::check_scope(binding.user_id, binding.transfer, transport.scope()).await?;
    super::rpc::ensure_ready(provider::service_owner(binding).await?, binding.session_id).await?;
    let id = binding.transfer.get();
    let source_started = std::time::Instant::now();
    let lease = durable::acquire_new_publication(binding.user_id, binding.transfer).await?;
    let preparation = async {
        let source = spool.publication_source(&lease).await?;
        tracing::info!(target:"roxifile_bench", transfer_id=id, seconds=source_started.elapsed().as_secs_f64(), "source verification");
        let random_id = db::query!("SELECT ('x'||substr(replace(gen_random_uuid()::text,'-',''),1,16))::bit(64)::bigint")
            .scalar::<i64>().await?.ok_or(ProviderError::Unavailable)?;
        let req=request(binding,&source,random_id)?;
        let key=format!("telegram:publication:{random_id}");
        let dest=binding.destination_key();
        provider::check_scope(binding.user_id,binding.transfer,transport.scope()).await?;
        // Never hold a PostgreSQL row lock across remote I/O. The following
        // intent transaction rechecks all local eligibility after the probe.
        super::rpc::call(binding,async {tokio::time::timeout(DEADLINE,transport.preflight()).await?}).await?;
        durable::begin_publication(&lease,&key,&dest,source.sha256).await?;
        Ok::<_,laravel::Error>((source,req,key,dest))
    }.await;
    let (source, req, key, dest) = match preparation {
        Ok(prepared) => prepared,
        Err(error) => {
            // If an intent actually committed despite an ambiguous database
            // error, this conditional release cannot clear that checkpoint.
            let _ = durable::release_prepublication(&lease, &error).await;
            return Err(error);
        }
    };

    let result = async {
        let started = std::time::Instant::now();
        let message_id = match super::rpc::call(binding,async {tokio::time::timeout(DEADLINE, transport.publish(&req)).await?}).await {
            Ok(id)=>id,
            Err(error)=>{
                if let Some(missing)=error.downcast_ref::<super::rpc::MissingMultipartPart>()
                    && missing.index<req.parts
                {
                    durable::record_missing_multipart(&lease,missing.index,true).await?;
                }
                return Err(error);
            }
        };
        tracing::info!(target:"roxifile_bench", transfer_id=id, seconds=started.elapsed().as_secs_f64(), "publication RPC");
        if message_id <= 0 {
            return Err(ProviderError::Unavailable.into());
        }
        durable::confirm_checkpoint(||durable::record_telegram_receipt(&lease,&key,&dest,message_id)).await?;
        verify_message(transport, binding, &lease, &key, source.size, source.sha256, message_id).await
    }
    .await;
    if result.is_err() {
        // Even a timeout can mean the server accepted the message.
        // Never retry sendMedia or retire source bytes in this situation.
        let _ = durable::publication_uncertain(&lease).await;
    }
    result
}

/// Reconcile a known destination message without issuing another publication RPC.
/// The operator supplies a message ID, but the original intent and full byte hash
/// decide whether it can be accepted.
pub async fn verify_existing(
    transport: &impl PublicationTransport,
    binding: UploadBinding,
    message_id: i32,
) -> laravel::Result<MessageLocator> {
    if message_id <= 0
        || provider::read(binding.user_id, binding.transfer).await? != Some(binding)
        || transport.scope() != binding.scope()
    {
        return Err(ProviderError::ScopeMismatch.into());
    }
    provider::check_scope(binding.user_id, binding.transfer, transport.scope()).await?;
    super::rpc::ensure_ready(provider::service_owner(binding).await?, binding.session_id).await?;
    let snapshot = durable::read_finalization(binding.user_id, binding.transfer).await?;
    if !matches!(snapshot.state.as_str(), "publishing" | "verifying" | "needs_review")
        || snapshot.destination_key.as_deref() != Some(binding.destination_key().as_str())
    {
        return Err(ProviderError::Unavailable.into());
    }
    if snapshot.telegram_message_id.is_some_and(|known| known != message_id) {
        return Err(ProviderError::ScopeMismatch.into());
    }
    let key = snapshot.publication_key.ok_or(ProviderError::Unavailable)?;
    let digest = snapshot.source_digest.ok_or(ProviderError::Unavailable)?;
    let progress = durable::read_progress(binding.user_id, binding.transfer).await?;
    if progress.confirmed != progress.total || progress.ingress != progress.total || progress.total.get() == 0 {
        return Err(ProviderError::Unavailable.into());
    }
    let size = FileSize::new(progress.total.get())?;
    // Only the verified, exclusively owned runtime may expose the real transport.
    let lease =
        durable::acquire_finalization(binding.user_id, binding.transfer, "telegram-reconciliation", 300).await?;
    let result = verify_message(transport, binding, &lease, &key, size, digest, message_id).await;
    if result.is_err() {
        let _ = durable::publication_uncertain(&lease).await;
    }
    result
}

/// The same immutable metadata contract is enforced on initial inspection,
/// reference refresh and the last inspection before the completion commit.
pub(crate) fn check_document<L>(
    remote: &RemoteDocument<L>,
    binding: UploadBinding,
    message_id: i32,
    size: FileSize,
    random_id: i64,
    expected: Option<MessageLocator>,
) -> laravel::Result<()> {
    if remote.locator.destination != binding.destination
        || remote.locator.account_id != binding.account_id
        || remote.locator.message_id != message_id
        || message_id <= 0
        || remote.locator.document_id == 0
        || remote.locator.dc_id != binding.dc_id
        || remote.size != size
        || remote.filename != format!("roxifile-{}.bin", binding.transfer.get())
        || remote.caption != format!("RoxiFile upload {random_id}")
        || expected.is_some_and(|locator| remote.locator != locator)
    {
        return Err(ProviderError::ScopeMismatch.into());
    }
    Ok(())
}

/// A read-only refresh budget for one operation, anchored to its already
/// validated document identity. Never accepts a replacement message/document.
pub(crate) struct ReferenceRefresh {
    binding: UploadBinding,
    locator: MessageLocator,
    size: FileSize,
    random_id: i64,
    remaining: u8,
}

impl ReferenceRefresh {
    pub(crate) fn new<L>(binding: UploadBinding, remote: &RemoteDocument<L>, random_id: i64) -> Self {
        Self {
            binding,
            locator: remote.locator,
            size: remote.size,
            random_id,
            remaining: MAX_REFERENCE_REFRESHES,
        }
    }

    /// The caller supplies its original read result so successful offsets in
    /// a drained parallel batch need not be requested a second time.
    pub(crate) async fn retry_expired<T, F>(
        &mut self,
        transport: &T,
        remote: &mut RemoteDocument<T::Location>,
        offset: i64,
        mut result: laravel::Result<Vec<u8>>,
        mut before_rpc: impl FnMut() -> F,
    ) -> laravel::Result<Vec<u8>>
    where
        T: PublicationTransport,
        F: Future<Output = laravel::Result<()>>,
    {
        while self.remaining > 0
            && result
                .as_ref()
                .err()
                .is_some_and(|e| e.downcast_ref::<FileReferenceExpired>().is_some())
        {
            self.remaining -= 1;
            before_rpc().await?;
            provider::check_scope(self.binding.user_id, self.binding.transfer, transport.scope()).await?;
            let refreshed = super::rpc::call(self.binding, async {
                tokio::time::timeout(DEADLINE, transport.inspect(self.locator.message_id)).await?
            })
            .await?;
            check_document(
                &refreshed,
                self.binding,
                self.locator.message_id,
                self.size,
                self.random_id,
                Some(self.locator),
            )?;
            *remote = refreshed;
            before_rpc().await?;
            provider::check_scope(self.binding.user_id, self.binding.transfer, transport.scope()).await?;
            result = super::rpc::call(self.binding, async {
                tokio::time::timeout(DEADLINE, transport.read_chunk(&remote.location, offset)).await?
            })
            .await;
        }
        result
    }
}

/// Only used for metadata and byte reads of an already known message. Never
/// call with SendMedia. Retain the same fence, locator and hash cursor.
async fn verification_read<T, F: Future<Output = laravel::Result<T>>>(
    lease: &durable::UploadLease,
    binding: UploadBinding,
    scope: &str,
    retries: &mut u8,
    mut read: impl FnMut() -> F,
) -> laravel::Result<T> {
    loop {
        match super::rpc::call(binding, async { tokio::time::timeout(DEADLINE, read()).await? }).await {
            Err(error)
                if error.downcast_ref::<TemporaryRpcFailure>().is_some() && *retries < MAX_TEMPORARY_READ_RETRIES =>
            {
                let delay = durable::jittered_delay_ms(
                    durable::RetryLane::Verification,
                    binding.transfer.get(),
                    u32::from(*retries),
                    TEMPORARY_READ_BASE_SECONDS,
                    TEMPORARY_READ_CAP_SECONDS,
                );
                *retries += 1;
                tokio::time::sleep(Duration::from_millis(delay)).await;
                provider::check_scope(binding.user_id, binding.transfer, scope).await?;
                durable::renew(lease, 300).await?;
            }
            result => return result,
        }
    }
}

async fn verify_message(
    transport: &impl PublicationTransport,
    binding: UploadBinding,
    lease: &durable::UploadLease,
    key: &str,
    size: FileSize,
    source_digest: Sha256Digest,
    message_id: i32,
) -> laravel::Result<MessageLocator> {
    let random_id = key
        .strip_prefix("telegram:publication:")
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value != 0)
        .ok_or(ProviderError::ScopeMismatch)?;
    let dest = binding.destination_key();
    durable::renew(lease, 300).await?;
    let mut retries = 0;
    let mut remote = verification_read(lease, binding, transport.scope(), &mut retries, || {
        transport.inspect(message_id)
    })
    .await?;
    check_document(&remote, binding, message_id, size, random_id, None)?;
    let locator = remote.locator;
    let file = remote.locator.key();
    durable::confirm_checkpoint(|| durable::record_telegram_receipt(lease, key, &dest, message_id)).await?;
    durable::observe_publication(lease, key, &dest, &file).await?;
    let started = std::time::Instant::now();
    let mut hash = Sha256::new();
    let mut offset = 0_u64;
    let mut content = crate::domains::catalog::ContentType::Unknown;
    let mut exif = None;
    let mut refreshes = 0;
    while offset < size.get() {
        durable::renew(lease, 300).await?;
        let bytes = match verification_read(lease, binding, transport.scope(), &mut retries, || {
            transport.read_chunk(&remote.location, offset as i64)
        })
        .await
        {
            Ok(bytes) => bytes,
            Err(error)
                if error.downcast_ref::<FileReferenceExpired>().is_some() && refreshes < MAX_REFERENCE_REFRESHES =>
            {
                refreshes += 1;
                // This is a read, not a publication retry. Keep the existing
                // digest and offset; never mix bytes from different documents.
                provider::check_scope(binding.user_id, binding.transfer, transport.scope()).await?;
                durable::renew(lease, 300).await?;
                let refreshed = verification_read(lease, binding, transport.scope(), &mut retries, || {
                    transport.inspect(message_id)
                })
                .await?;
                check_document(&refreshed, binding, message_id, size, random_id, Some(locator))?;
                remote = refreshed;
                continue;
            }
            Err(error) => return Err(error),
        };
        let expected = (size.get() - offset).min(CHUNK as u64) as usize;
        if bytes.len() != expected {
            return Err(ProviderError::ScopeMismatch.into());
        }
        if offset == 0 {
            content = crate::domains::catalog::ContentType::detect(&bytes);
            if content.mime().starts_with("image/") {
                let parsed = crate::domains::media::services::exif::extract_image_metadata(&bytes, content.mime());
                if !parsed.is_empty() {
                    exif = Some(parsed);
                }
            }
        }
        hash.update(&bytes);
        offset += bytes.len() as u64;
    }
    let digest = Sha256Digest::from_bytes(hash.finalize().into());
    tracing::info!(target:"roxifile_bench", transfer_id=binding.transfer.get(), seconds=started.elapsed().as_secs_f64(), bytes=offset, "destination download and hash");
    if digest != source_digest {
        return Err(ProviderError::ScopeMismatch.into());
    }
    provider::check_scope(binding.user_id, binding.transfer, transport.scope()).await?;
    // Check that the message still resolves to the same document after the
    // checksum scan. This cannot guarantee future remote availability.
    durable::renew(lease, 300).await?;
    let final_document = verification_read(lease, binding, transport.scope(), &mut retries, || {
        transport.inspect(message_id)
    })
    .await?;
    check_document(&final_document, binding, message_id, size, random_id, Some(locator))?;
    durable::commit_verification_with_content_and_exif(
        lease,
        DestinationEvidence {
            publication_key: key,
            destination: &dest,
            file_identifier: &file,
            size,
            digest,
        },
        content,
        exif.as_ref(),
    )
    .await?;
    Ok(locator)
}

#[cfg(feature = "grammers-client")]
pub(crate) mod telegram {
    use super::*;
    use grammers_client::{Client, InvocationError, tl};
    use std::sync::atomic::{AtomicBool, Ordering};

    fn read_error(error: InvocationError) -> laravel::Error {
        match error {
            InvocationError::Rpc(error) if error.name == "FILE_REFERENCE_EXPIRED" => FileReferenceExpired.into(),
            InvocationError::Rpc(error)
                if matches!(
                    error.name.as_str(),
                    "FILE_REFERENCE_INVALID" | "FILE_REFERENCE_EMPTY" | "FILE_ID_INVALID"
                ) =>
            {
                InvalidFileReference.into()
            }
            InvocationError::Rpc(error) if super::super::rpc::flood_seconds(&error).is_some() => {
                RemoteReadError::RateLimited(super::super::rpc::flood_seconds(&error).unwrap()).into()
            }
            InvocationError::Rpc(error) if super::super::rpc::is_invalid_session(&error) => {
                super::super::rpc::InvalidSession.into()
            }
            InvocationError::Rpc(error) if super::super::rpc::is_authentication(&error) => {
                super::super::rpc::AuthenticationRequired.into()
            }
            InvocationError::Rpc(error) if super::super::rpc::dc_migration(&error).is_some() => {
                super::super::rpc::dc_migration(&error).unwrap().into()
            }
            InvocationError::Rpc(error) if super::super::rpc::is_temporary(&error) => TemporaryRpcFailure.into(),
            _ => ProviderError::Unavailable.into(),
        }
    }

    fn publish_error(error: InvocationError, part_count: u32) -> laravel::Error {
        if let InvocationError::Rpc(rpc) = &error
            && let Some(missing) = super::super::rpc::missing_multipart_part(rpc, part_count)
        {
            return missing.into();
        }
        read_error(error)
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum TargetPeer {
        SavedMessages,
        DirectUser { user_id: i64, access_hash: i64 },
        Channel { channel_id: i64, access_hash: i64 },
        BasicGroup { chat_id: i64 },
    }

    impl TargetPeer {
        fn input_peer(self) -> tl::enums::InputPeer {
            match self {
                Self::SavedMessages => tl::enums::InputPeer::PeerSelf,
                Self::DirectUser { user_id, access_hash } => tl::types::InputPeerUser { user_id, access_hash }.into(),
                Self::Channel {
                    channel_id,
                    access_hash,
                } => tl::types::InputPeerChannel {
                    channel_id,
                    access_hash,
                }
                .into(),
                Self::BasicGroup { chat_id } => tl::types::InputPeerChat { chat_id }.into(),
            }
        }

        fn input_user(self) -> laravel::Result<tl::enums::InputUser> {
            match self {
                Self::DirectUser { user_id, access_hash } => Ok(tl::types::InputUser { user_id, access_hash }.into()),
                _ => Err(ProviderError::Unsupported.into()),
            }
        }

        fn matches_peer(self, peer: &tl::enums::Peer, account: i64) -> bool {
            match (self, peer) {
                (Self::SavedMessages, tl::enums::Peer::User(p)) => p.user_id == account,
                (Self::DirectUser { user_id, .. }, tl::enums::Peer::User(p)) => p.user_id == user_id,
                (Self::Channel { channel_id, .. }, tl::enums::Peer::Channel(p)) => p.channel_id == channel_id,
                (Self::BasicGroup { chat_id }, tl::enums::Peer::Chat(p)) => p.chat_id == chat_id,
                _ => false,
            }
        }
    }

    fn direct_message_sender_matches(
        outgoing: bool,
        recipient_peer: &tl::enums::Peer,
        sender: Option<&tl::enums::Peer>,
        service_user_id: i64,
        recipient_user_id: i64,
    ) -> bool {
        if !outgoing || !matches!(recipient_peer, tl::enums::Peer::User(peer) if peer.user_id == recipient_user_id) {
            return false;
        }
        match sender {
            Some(tl::enums::Peer::User(peer)) => peer.user_id == service_user_id,
            Some(_) => false,
            None => true,
        }
    }

    pub(crate) fn normalize_bot_api_chat_id(destination: UploadDestination) -> laravel::Result<(bool, i64)> {
        match destination {
            UploadDestination::SavedMessages => Err(ProviderError::Unsupported.into()),
            UploadDestination::PrivateChat(_) | UploadDestination::BotChat(_) | UploadDestination::DirectUser(_) => {
                Err(ProviderError::Unsupported.into())
            }
            UploadDestination::Channel(id) => {
                if id <= -1_000_000_000_001 {
                    let bare = id
                        .checked_neg()
                        .and_then(|v| v.checked_sub(1_000_000_000_000))
                        .filter(|v| *v > 0)
                        .ok_or(ProviderError::Unsupported)?;
                    Ok((true, bare))
                } else if id > 0 {
                    Ok((true, id))
                } else {
                    Err(ProviderError::Unsupported.into())
                }
            }
            UploadDestination::Group(id) => {
                if id <= -1_000_000_000_001 {
                    let bare = id
                        .checked_neg()
                        .and_then(|v| v.checked_sub(1_000_000_000_000))
                        .filter(|v| *v > 0)
                        .ok_or(ProviderError::Unsupported)?;
                    Ok((true, bare))
                } else if id < 0 {
                    let bare = id.checked_neg().filter(|v| *v > 0).ok_or(ProviderError::Unsupported)?;
                    Ok((false, bare))
                } else if id > 0 {
                    Ok((false, id))
                } else {
                    Err(ProviderError::Unsupported.into())
                }
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct ManagedChannelGuard {
        pub(crate) drive_id: i64,
        pub(crate) service_session_id: i64,
        pub(crate) beneficiary_user_id: i64,
        pub(crate) beneficiary_access_hash: i64,
        pub(crate) is_group: bool,
    }

    pub(crate) fn check_managed_channel_rights(
        channel: &tl::types::Channel,
        participant: Option<&tl::enums::ChannelParticipant>,
        expected_creator_id: i64,
    ) -> Result<(), &'static str> {
        if channel.left {
            return Err("service_left");
        }
        if channel.restricted || !channel.broadcast || channel.megagroup {
            return Err("channel_inaccessible");
        }
        if channel.username.as_deref().is_some_and(|u| !u.is_empty())
            || channel.usernames.as_ref().is_some_and(|list| !list.is_empty())
        {
            return Err("channel_not_private");
        }
        let service_has_rights = channel.creator
            || matches!(
                channel.admin_rights,
                Some(tl::enums::ChatAdminRights::Rights(ref r)) if r.post_messages && r.delete_messages
            );
        if !service_has_rights {
            return Err(if channel.admin_rights.is_none() {
                "service_not_admin"
            } else {
                "service_missing_post_rights"
            });
        }
        if !matches!(
            participant,
            Some(tl::enums::ChannelParticipant::Creator(c)) if c.user_id == expected_creator_id
        ) {
            return Err("owner_not_creator");
        }
        Ok(())
    }

    pub(crate) fn check_managed_group_rights(
        channel: &tl::types::Channel,
        participant: Option<&tl::enums::ChannelParticipant>,
        expected_creator_id: i64,
    ) -> Result<(), &'static str> {
        if channel.left {
            return Err("service_left");
        }
        if channel.restricted || !channel.megagroup || channel.broadcast || channel.gigagroup {
            return Err("group_inaccessible");
        }
        if channel.username.as_deref().is_some_and(|u| !u.is_empty())
            || channel.usernames.as_ref().is_some_and(|list| !list.is_empty())
        {
            return Err("group_not_private");
        }
        let banned_send = matches!(
            channel.banned_rights,
            Some(tl::enums::ChatBannedRights::Rights(ref b)) if b.send_messages || b.send_media || b.send_docs
        );
        if banned_send {
            return Err("service_send_restricted");
        }
        let service_has_rights = channel.creator
            || matches!(
                channel.admin_rights,
                Some(tl::enums::ChatAdminRights::Rights(ref r)) if r.delete_messages
            );
        if !service_has_rights {
            return Err(if channel.admin_rights.is_none() {
                "service_not_admin"
            } else {
                "service_missing_delete_rights"
            });
        }
        if !matches!(
            participant,
            Some(tl::enums::ChannelParticipant::Creator(c)) if c.user_id == expected_creator_id
        ) {
            return Err("owner_not_creator");
        }
        Ok(())
    }

    pub struct TelegramPublication<'a> {
        client: &'a Client,
        ownership_failed: &'a AtomicBool,
        binding: UploadBinding,
        scope: String,
        is_bot: bool,
        target: TargetPeer,
        managed_channel: Option<ManagedChannelGuard>,
    }
    impl<'a> TelegramPublication<'a> {
        pub(crate) fn new(
            client: &'a Client,
            ownership_failed: &'a AtomicBool,
            binding: UploadBinding,
            is_bot: bool,
            target: TargetPeer,
        ) -> Self {
            Self {
                client,
                ownership_failed,
                binding,
                scope: binding.scope(),
                is_bot,
                target,
                managed_channel: None,
            }
        }
        pub(crate) fn with_managed_channel(mut self, guard: Option<ManagedChannelGuard>) -> Self {
            self.managed_channel = guard;
            self
        }
        fn check_ownership(&self) -> laravel::Result<()> {
            if self.ownership_failed.load(Ordering::Acquire) {
                return Err(ProviderError::Unavailable.into());
            }
            if self.is_bot && self.target == TargetPeer::SavedMessages {
                return Err(ProviderError::ScopeMismatch.into());
            }
            Ok(())
        }
    }

    fn sent_id(updates: tl::enums::Updates, random_id: i64) -> laravel::Result<i32> {
        let items = match updates {
            tl::enums::Updates::UpdateShortSentMessage(s) => {
                return if s.id > 0 {
                    Ok(s.id)
                } else {
                    Err(ProviderError::Unavailable.into())
                };
            }
            tl::enums::Updates::Updates(u) => u.updates,
            tl::enums::Updates::Combined(u) => u.updates,
            tl::enums::Updates::UpdateShort(u) => vec![u.update],
            _ => return Err(ProviderError::Unavailable.into()),
        };
        let mut matches = items.into_iter().filter_map(|u| match u {
            tl::enums::Update::MessageId(m) if m.random_id == random_id && m.id > 0 => Some(m.id),
            _ => None,
        });
        let id = matches.next().ok_or(ProviderError::Unavailable)?;
        if matches.next().is_some() {
            return Err(ProviderError::Unavailable.into());
        }
        Ok(id)
    }

    fn check_self_user(users: &[tl::enums::User], account: i64, is_bot: bool) -> laravel::Result<()> {
        if matches!(users,[tl::enums::User::User(user)] if user.id==account && user.is_self && user.bot == is_bot && !user.deleted && !user.min)
        {
            Ok(())
        } else {
            Err(ProviderError::ScopeMismatch.into())
        }
    }

    impl PublicationTransport for TelegramPublication<'_> {
        type Location = tl::enums::InputFileLocation;
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn preflight(&self) -> laravel::Result<()> {
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            let users = self
                .client
                .invoke_in_dc(
                    self.binding.dc_id,
                    &tl::functions::users::GetUsers {
                        id: vec![tl::enums::InputUser::UserSelf],
                    },
                )
                .await
                .map_err(read_error)?;
            check_self_user(&users, self.binding.account_id, self.is_bot)?;
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            super::super::rpc::ensure_ready(provider::service_owner(self.binding).await?, self.binding.session_id)
                .await?;
            match self.target {
                TargetPeer::SavedMessages => {
                    // Empty Saved Messages is valid. Only accept normal history
                    // result variants and never persist or log existing messages.
                    let history = self
                        .client
                        .invoke_in_dc(
                            self.binding.dc_id,
                            &tl::functions::messages::GetHistory {
                                peer: tl::enums::InputPeer::PeerSelf,
                                offset_id: 0,
                                offset_date: 0,
                                add_offset: 0,
                                limit: 1,
                                max_id: 0,
                                min_id: 0,
                                hash: 0,
                            },
                        )
                        .await
                        .map_err(read_error)?;
                    match history {
                        tl::enums::messages::Messages::Messages(_) | tl::enums::messages::Messages::Slice(_) => Ok(()),
                        _ => Err(ProviderError::Unavailable.into()),
                    }
                }
                TargetPeer::Channel {
                    channel_id,
                    access_hash,
                } => {
                    let res = self
                        .client
                        .invoke_in_dc(
                            self.binding.dc_id,
                            &tl::functions::channels::GetChannels {
                                id: vec![
                                    tl::types::InputChannel {
                                        channel_id,
                                        access_hash,
                                    }
                                    .into(),
                                ],
                            },
                        )
                        .await
                        .map_err(read_error)?;
                    let chats = match res {
                        tl::enums::messages::Chats::Chats(v) => v.chats,
                        tl::enums::messages::Chats::Slice(v) => v.chats,
                    };
                    let [tl::enums::Chat::Channel(ch)] = chats.as_slice() else {
                        if let Some(guard) = self.managed_channel {
                            let _ = super::super::managed_channels::record_permission_loss(
                                guard.drive_id,
                                guard.service_session_id,
                                "channel_inaccessible",
                            )
                            .await;
                        }
                        return Err(ProviderError::Unavailable.into());
                    };
                    if ch.id != channel_id || ch.left || ch.restricted {
                        if let Some(guard) = self.managed_channel {
                            let reason = if ch.left {
                                "service_left"
                            } else {
                                "channel_inaccessible"
                            };
                            let _ = super::super::managed_channels::record_permission_loss(
                                guard.drive_id,
                                guard.service_session_id,
                                reason,
                            )
                            .await;
                        }
                        return Err(ProviderError::Unavailable.into());
                    }
                    if let Some(guard) = self.managed_channel {
                        let participant = match self
                            .client
                            .invoke_in_dc(
                                self.binding.dc_id,
                                &tl::functions::channels::GetParticipant {
                                    channel: tl::types::InputChannel {
                                        channel_id,
                                        access_hash,
                                    }
                                    .into(),
                                    participant: tl::types::InputPeerUser {
                                        user_id: guard.beneficiary_user_id,
                                        access_hash: guard.beneficiary_access_hash,
                                    }
                                    .into(),
                                },
                            )
                            .await
                        {
                            Ok(tl::enums::channels::ChannelParticipant::Participant(p)) => Some(p.participant),
                            Err(InvocationError::Rpc(rpc))
                                if matches!(
                                    rpc.name.as_str(),
                                    "USER_NOT_PARTICIPANT"
                                        | "CHAT_ADMIN_REQUIRED"
                                        | "CHANNEL_PRIVATE"
                                        | "CHANNEL_INVALID"
                                ) =>
                            {
                                None
                            }
                            Err(error) => return Err(read_error(error)),
                        };
                        let rights_check = if guard.is_group {
                            check_managed_group_rights(ch, participant.as_ref(), guard.beneficiary_user_id)
                        } else {
                            check_managed_channel_rights(ch, participant.as_ref(), guard.beneficiary_user_id)
                        };
                        match rights_check {
                            Ok(()) => {
                                if guard.is_group {
                                    super::super::managed_groups::record_rights_verified(
                                        guard.drive_id,
                                        guard.service_session_id,
                                        &ch.title,
                                    )
                                    .await?;
                                } else {
                                    super::super::managed_channels::record_rights_verified(
                                        guard.drive_id,
                                        guard.service_session_id,
                                        &ch.title,
                                    )
                                    .await?;
                                }
                            }
                            Err(reason) => {
                                if guard.is_group {
                                    let _ = super::super::managed_groups::record_permission_loss(
                                        guard.drive_id,
                                        guard.service_session_id,
                                        reason,
                                    )
                                    .await;
                                } else {
                                    let _ = super::super::managed_channels::record_permission_loss(
                                        guard.drive_id,
                                        guard.service_session_id,
                                        reason,
                                    )
                                    .await;
                                }
                                return Err(ProviderError::Unavailable.into());
                            }
                        }
                    }
                    Ok(())
                }
                TargetPeer::BasicGroup { chat_id } => {
                    let res = self
                        .client
                        .invoke_in_dc(
                            self.binding.dc_id,
                            &tl::functions::messages::GetChats { id: vec![chat_id] },
                        )
                        .await
                        .map_err(read_error)?;
                    let chats = match res {
                        tl::enums::messages::Chats::Chats(v) => v.chats,
                        tl::enums::messages::Chats::Slice(v) => v.chats,
                    };
                    match chats.as_slice() {
                        [tl::enums::Chat::Chat(c)] if c.id == chat_id && !c.deactivated && !c.left => Ok(()),
                        _ => Err(ProviderError::Unavailable.into()),
                    }
                }
                TargetPeer::DirectUser { user_id, .. } => {
                    let users = self
                        .client
                        .invoke_in_dc(
                            self.binding.dc_id,
                            &tl::functions::users::GetUsers {
                                id: vec![self.target.input_user()?],
                            },
                        )
                        .await
                        .map_err(read_error)?;
                    match users.as_slice() {
                        [tl::enums::User::User(user)]
                            if user.id == user_id
                                && user.bot == matches!(self.binding.destination, UploadDestination::BotChat(_))
                                && !user.deleted
                                && !user.is_self
                                && !user.min
                                && user.access_hash.is_some() =>
                        {
                            Ok(())
                        }
                        _ => Err(ProviderError::ScopeMismatch.into()),
                    }
                }
            }
        }
        async fn publish(&self, r: &PublishRequest) -> laravel::Result<i32> {
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            let parts = i32::try_from(r.parts).map_err(|_| ProviderError::Unsupported)?;
            let file = if r.size.get() > 10 * 1024 * 1024 {
                tl::types::InputFileBig {
                    id: r.file_id,
                    parts,
                    name: r.filename.clone(),
                }
                .into()
            } else {
                tl::types::InputFile {
                    id: r.file_id,
                    parts,
                    name: r.filename.clone(),
                    md5_checksum: r.md5.clone(),
                }
                .into()
            };
            let media = tl::types::InputMediaUploadedDocument {
                nosound_video: false,
                force_file: true,
                spoiler: false,
                file,
                thumb: None,
                mime_type: "application/octet-stream".to_owned(),
                attributes: vec![
                    tl::types::DocumentAttributeFilename {
                        file_name: r.filename.clone(),
                    }
                    .into(),
                ],
                stickers: None,
                video_cover: None,
                video_timestamp: None,
                ttl_seconds: None,
            }
            .into();
            let updates = self
                .client
                .invoke_in_dc(
                    self.binding.dc_id,
                    &tl::functions::messages::SendMedia {
                        silent: true,
                        background: false,
                        clear_draft: false,
                        noforwards: false,
                        update_stickersets_order: false,
                        invert_media: false,
                        allow_paid_floodskip: false,
                        peer: self.target.input_peer(),
                        reply_to: None,
                        media,
                        message: r.caption.clone(),
                        random_id: r.random_id,
                        reply_markup: None,
                        entities: None,
                        schedule_date: None,
                        schedule_repeat_period: None,
                        send_as: None,
                        quick_reply_shortcut: None,
                        effect: None,
                        allow_paid_stars: None,
                        suggested_post: None,
                    },
                )
                .await
                .map_err(|error| publish_error(error, r.parts))?;
            sent_id(updates, r.random_id)
        }
        async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<Self::Location>> {
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            let result = match self.target {
                TargetPeer::Channel {
                    channel_id,
                    access_hash,
                } => self
                    .client
                    .invoke_in_dc(
                        self.binding.dc_id,
                        &tl::functions::channels::GetMessages {
                            channel: tl::types::InputChannel {
                                channel_id,
                                access_hash,
                            }
                            .into(),
                            id: vec![tl::types::InputMessageId { id }.into()],
                        },
                    )
                    .await
                    .map_err(read_error)?,
                TargetPeer::DirectUser { .. } | TargetPeer::SavedMessages | TargetPeer::BasicGroup { .. } => self
                    .client
                    .invoke_in_dc(
                        self.binding.dc_id,
                        &tl::functions::messages::GetMessages {
                            id: vec![tl::types::InputMessageId { id }.into()],
                        },
                    )
                    .await
                    .map_err(read_error)?,
            };
            let messages = match result {
                tl::enums::messages::Messages::Messages(v) => v.messages,
                tl::enums::messages::Messages::Slice(v) => v.messages,
                tl::enums::messages::Messages::ChannelMessages(v) => v.messages,
                _ => return Err(ProviderError::Unavailable.into()),
            };
            if messages.len() != 1 {
                return Err(ProviderError::Unavailable.into());
            }
            let Some(tl::enums::Message::Message(message)) = messages.into_iter().next() else {
                return Err(ProviderError::Unavailable.into());
            };
            if message.id != id || !self.target.matches_peer(&message.peer_id, self.binding.account_id) {
                return Err(ProviderError::ScopeMismatch.into());
            }
            if let TargetPeer::DirectUser { user_id, .. } = self.target
                && !direct_message_sender_matches(
                    message.out,
                    &message.peer_id,
                    message.from_id.as_ref(),
                    self.binding.account_id,
                    user_id,
                )
            {
                return Err(ProviderError::ScopeMismatch.into());
            }
            let Some(tl::enums::MessageMedia::Document(media)) = message.media else {
                return Err(ProviderError::Unsupported.into());
            };
            let Some(tl::enums::Document::Document(doc)) = media.document else {
                return Err(ProviderError::Unavailable.into());
            };
            if doc.dc_id != self.binding.dc_id || doc.id == 0 || doc.file_reference.is_empty() || doc.size <= 0 {
                return Err(ProviderError::ScopeMismatch.into());
            }
            let mut names = doc.attributes.iter().filter_map(|attr| match attr {
                tl::enums::DocumentAttribute::Filename(f) => Some(f.file_name.clone()),
                _ => None,
            });
            let filename = names.next().ok_or(ProviderError::Unavailable)?;
            if names.next().is_some() {
                return Err(ProviderError::ScopeMismatch.into());
            }
            let locator = MessageLocator {
                destination: self.binding.destination,
                account_id: self.binding.account_id,
                message_id: id,
                document_id: doc.id,
                dc_id: doc.dc_id,
            };
            Ok(RemoteDocument {
                locator,
                size: FileSize::new(doc.size as u64)?,
                filename,
                caption: message.message,
                location: tl::types::InputDocumentFileLocation {
                    id: doc.id,
                    access_hash: doc.access_hash,
                    file_reference: doc.file_reference,
                    thumb_size: String::new(),
                }
                .into(),
            })
        }
        async fn read_chunk(&self, location: &Self::Location, offset: i64) -> laravel::Result<Vec<u8>> {
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            let result = self
                .client
                .invoke_in_dc(
                    self.binding.dc_id,
                    &tl::functions::upload::GetFile {
                        precise: false,
                        cdn_supported: false,
                        location: location.clone(),
                        offset,
                        limit: CHUNK as i32,
                    },
                )
                .await
                .map_err(read_error)?;
            match result {
                tl::enums::upload::File::File(file) => Ok(file.bytes),
                _ => Err(ProviderError::Unsupported.into()),
            }
        }
    }
    impl super::super::deletion::DeletionTransport for TelegramPublication<'_> {
        async fn delete_message(&self, id: i32) -> laravel::Result<()> {
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            if id <= 0 {
                return Err(ProviderError::ScopeMismatch.into());
            }
            let tl::enums::messages::AffectedMessages::Messages(result) = match self.target {
                TargetPeer::Channel {
                    channel_id,
                    access_hash,
                } => self
                    .client
                    .invoke_in_dc(
                        self.binding.dc_id,
                        &tl::functions::channels::DeleteMessages {
                            channel: tl::types::InputChannel {
                                channel_id,
                                access_hash,
                            }
                            .into(),
                            id: vec![id],
                        },
                    )
                    .await
                    .map_err(read_error)?,
                TargetPeer::DirectUser { .. } | TargetPeer::SavedMessages | TargetPeer::BasicGroup { .. } => self
                    .client
                    .invoke_in_dc(
                        self.binding.dc_id,
                        &tl::functions::messages::DeleteMessages {
                            revoke: true,
                            id: vec![id],
                        },
                    )
                    .await
                    .map_err(read_error)?,
            };
            if result.pts_count <= 0 {
                return Err(ProviderError::Unavailable.into());
            }
            Ok(())
        }
        async fn absent(&self, id: i32) -> laravel::Result<bool> {
            self.check_ownership()?;
            provider::ensure_runtime_binding(self.binding, provider::service_owner(self.binding).await?).await?;
            if id <= 0 {
                return Err(ProviderError::ScopeMismatch.into());
            }
            let result = match self.target {
                TargetPeer::Channel {
                    channel_id,
                    access_hash,
                } => self
                    .client
                    .invoke_in_dc(
                        self.binding.dc_id,
                        &tl::functions::channels::GetMessages {
                            channel: tl::types::InputChannel {
                                channel_id,
                                access_hash,
                            }
                            .into(),
                            id: vec![tl::types::InputMessageId { id }.into()],
                        },
                    )
                    .await
                    .map_err(read_error)?,
                TargetPeer::DirectUser { .. } | TargetPeer::SavedMessages | TargetPeer::BasicGroup { .. } => self
                    .client
                    .invoke_in_dc(
                        self.binding.dc_id,
                        &tl::functions::messages::GetMessages {
                            id: vec![tl::types::InputMessageId { id }.into()],
                        },
                    )
                    .await
                    .map_err(read_error)?,
            };
            let messages = match result {
                tl::enums::messages::Messages::Messages(v) => v.messages,
                tl::enums::messages::Messages::Slice(v) => v.messages,
                tl::enums::messages::Messages::ChannelMessages(v) => v.messages,
                _ => return Err(ProviderError::Unavailable.into()),
            };
            explicit_absence(messages, id, self.binding.account_id, self.target)
        }
    }

    fn explicit_absence(
        messages: Vec<tl::enums::Message>,
        id: i32,
        account: i64,
        target: TargetPeer,
    ) -> laravel::Result<bool> {
        if messages.len() != 1 || id <= 0 {
            return Err(ProviderError::Unavailable.into());
        }
        match &messages[0] {
            tl::enums::Message::Empty(m)
                if m.id == id && m.peer_id.as_ref().is_none_or(|peer| target.matches_peer(peer, account)) =>
            {
                Ok(true)
            }
            tl::enums::Message::Message(m) if m.id == id && target.matches_peer(&m.peer_id, account) => Ok(false),
            _ => Err(ProviderError::ScopeMismatch.into()),
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn temporary_read_classification_does_not_promote_uncertain_io() {
            let rpc = |code, name: &str| {
                InvocationError::Rpc(grammers_client::sender::RpcError {
                    code,
                    name: name.into(),
                    value: None,
                    caused_by: None,
                })
            };
            assert!(
                read_error(rpc(500, "INTERNAL"))
                    .downcast_ref::<TemporaryRpcFailure>()
                    .is_some()
            );
            for error in [
                rpc(401, "AUTH_KEY_UNREGISTERED"),
                rpc(400, "FILE_REFERENCE_EXPIRED"),
                rpc(420, "FLOOD_WAIT"),
                InvocationError::Io(std::io::ErrorKind::TimedOut.into()),
                InvocationError::Dropped("unknown"),
            ] {
                assert!(read_error(error).downcast_ref::<TemporaryRpcFailure>().is_none());
            }
        }

        #[test]
        fn multipart_missing_part_is_only_a_publication_adapter_error() {
            use crate::domains::telegram::rpc::MissingMultipartPart;
            let rpc = || {
                InvocationError::Rpc(grammers_client::sender::RpcError {
                    code: 400,
                    name: "FILE_PART_MISSING".into(),
                    value: Some(0),
                    caused_by: None,
                })
            };
            assert_eq!(
                publish_error(rpc(), 1).downcast_ref::<MissingMultipartPart>(),
                Some(&MissingMultipartPart { index: 0 })
            );
            assert!(read_error(rpc()).downcast_ref::<MissingMultipartPart>().is_none());
            assert!(publish_error(rpc(), 0).downcast_ref::<MissingMultipartPart>().is_none());
        }

        #[test]
        fn dc_migration_read_adapter_never_promotes_redirect_to_reference_refresh() {
            let error = InvocationError::Rpc(grammers_client::sender::RpcError {
                code: 303,
                name: "FILE_MIGRATE".into(),
                value: Some(4),
                caused_by: None,
            });
            let error = read_error(error);
            assert_eq!(
                error.downcast_ref::<crate::domains::telegram::rpc::DcMigrationRequired>(),
                Some(&crate::domains::telegram::rpc::DcMigrationRequired { target: Some(4) })
            );
            assert!(!reference_failure(&error));
            assert!(error.downcast_ref::<TemporaryRpcFailure>().is_none());
        }

        #[test]
        fn only_explicit_reference_expiry_is_refreshable() {
            let error = |name: &str| {
                InvocationError::Rpc(grammers_client::sender::RpcError {
                    code: 400,
                    name: name.to_owned(),
                    value: None,
                    caused_by: None,
                })
            };
            assert!(
                read_error(error("FILE_REFERENCE_EXPIRED"))
                    .downcast_ref::<FileReferenceExpired>()
                    .is_some()
            );
            let indexed = grammers_client::sender::RpcError::from(tl::types::RpcError {
                error_code: 400,
                error_message: "FILE_REFERENCE_1_EXPIRED".into(),
            });
            assert!(
                read_error(InvocationError::Rpc(indexed))
                    .downcast_ref::<FileReferenceExpired>()
                    .is_some()
            );
            for name in ["FILE_REFERENCE_INVALID", "FILE_REFERENCE_EMPTY", "FILE_ID_INVALID"] {
                assert!(read_error(error(name)).downcast_ref::<InvalidFileReference>().is_some());
            }
            for name in ["FILE_REFERENCE_INVALID", "FILE_ID_INVALID", "AUTH_KEY_UNREGISTERED"] {
                assert!(read_error(error(name)).downcast_ref::<FileReferenceExpired>().is_none());
            }
            assert!(
                read_error(error("FLOOD_WAIT"))
                    .downcast_ref::<RemoteReadError>()
                    .is_some()
            );
        }

        #[test]
        fn deletion_absence_requires_exact_message_empty() {
            let empty = |id, peer| vec![tl::enums::Message::Empty(tl::types::MessageEmpty { id, peer_id: peer })];
            assert!(explicit_absence(empty(17, None), 17, 42, TargetPeer::SavedMessages).unwrap());
            assert!(explicit_absence(empty(18, None), 17, 42, TargetPeer::SavedMessages).is_err());
            assert!(explicit_absence(vec![], 17, 42, TargetPeer::SavedMessages).is_err());
            assert!(
                explicit_absence(
                    empty(17, Some(tl::types::PeerUser { user_id: 43 }.into())),
                    17,
                    42,
                    TargetPeer::SavedMessages
                )
                .is_err()
            );
            assert!(
                explicit_absence(
                    [empty(17, None), empty(17, None)].concat(),
                    17,
                    42,
                    TargetPeer::SavedMessages
                )
                .is_err()
            );

            let channel_target = TargetPeer::Channel {
                channel_id: 1999888777,
                access_hash: 555,
            };
            assert!(
                explicit_absence(
                    empty(17, Some(tl::types::PeerChannel { channel_id: 1999888777 }.into())),
                    17,
                    42,
                    channel_target
                )
                .unwrap()
            );
            assert!(
                explicit_absence(
                    empty(17, Some(tl::types::PeerChannel { channel_id: 111 }.into())),
                    17,
                    42,
                    channel_target
                )
                .is_err()
            );

            let direct_user = TargetPeer::DirectUser {
                user_id: 700_123,
                access_hash: 88,
            };
            let recipient: tl::enums::Peer = tl::types::PeerUser { user_id: 700_123 }.into();
            let service: tl::enums::Peer = tl::types::PeerUser { user_id: 42 }.into();
            let wrong_sender: tl::enums::Peer = tl::types::PeerUser { user_id: 99 }.into();
            let channel_sender: tl::enums::Peer = tl::types::PeerChannel { channel_id: 700_123 }.into();
            assert!(direct_message_sender_matches(true, &recipient, None, 42, 700_123));
            assert!(direct_message_sender_matches(
                true,
                &recipient,
                Some(&service),
                42,
                700_123
            ));
            assert!(!direct_message_sender_matches(false, &recipient, None, 42, 700_123));
            assert!(!direct_message_sender_matches(
                false,
                &recipient,
                Some(&service),
                42,
                700_123
            ));
            assert!(!direct_message_sender_matches(
                true,
                &recipient,
                Some(&wrong_sender),
                42,
                700_123
            ));
            assert!(!direct_message_sender_matches(
                true,
                &recipient,
                Some(&channel_sender),
                42,
                700_123
            ));
            assert!(!direct_message_sender_matches(true, &service, None, 42, 700_123));
            assert!(direct_user.matches_peer(&tl::types::PeerUser { user_id: 700_123 }.into(), 42));
            assert!(!direct_user.matches_peer(&tl::types::PeerUser { user_id: 42 }.into(), 42));
            assert!(matches!(
                direct_user.input_peer(),
                tl::enums::InputPeer::User(tl::types::InputPeerUser {
                    user_id: 700_123,
                    access_hash: 88
                })
            ));
            assert!(matches!(
                direct_user.input_user().unwrap(),
                tl::enums::InputUser::User(tl::types::InputUser {
                    user_id: 700_123,
                    access_hash: 88
                })
            ));

            let group_target = TargetPeer::BasicGroup { chat_id: 555444333 };
            assert!(
                explicit_absence(
                    empty(17, Some(tl::types::PeerChat { chat_id: 555444333 }.into())),
                    17,
                    42,
                    group_target
                )
                .unwrap()
            );
            assert!(
                explicit_absence(
                    empty(17, Some(tl::types::PeerUser { user_id: 42 }.into())),
                    17,
                    42,
                    group_target
                )
                .is_err()
            );
        }

        #[test]
        fn normalize_bot_api_chat_id_handles_channels_supergroups_and_basic_groups() {
            assert_eq!(
                normalize_bot_api_chat_id(UploadDestination::Channel(-1001999888777)).unwrap(),
                (true, 1999888777)
            );
            assert_eq!(
                normalize_bot_api_chat_id(UploadDestination::Group(-1001555444333)).unwrap(),
                (true, 1555444333)
            );
            assert_eq!(
                normalize_bot_api_chat_id(UploadDestination::Group(-555444333)).unwrap(),
                (false, 555444333)
            );
            assert_eq!(
                normalize_bot_api_chat_id(UploadDestination::Channel(777)).unwrap(),
                (true, 777)
            );
            assert_eq!(
                normalize_bot_api_chat_id(UploadDestination::Group(888)).unwrap(),
                (false, 888)
            );
            assert!(normalize_bot_api_chat_id(UploadDestination::SavedMessages).is_err());
            assert!(normalize_bot_api_chat_id(UploadDestination::Channel(-123)).is_err());
        }

        #[test]
        fn check_self_user_enforces_account_and_bot_flag() {
            let make_user = |id: i64, is_self: bool, bot: bool| {
                tl::enums::User::User(tl::types::User {
                    is_self,
                    contact: false,
                    mutual_contact: false,
                    deleted: false,
                    bot,
                    bot_chat_history: false,
                    bot_nochats: false,
                    verified: false,
                    restricted: false,
                    min: false,
                    bot_inline_geo: false,
                    support: false,
                    scam: false,
                    apply_min_photo: false,
                    fake: false,
                    bot_attach_menu: false,
                    premium: false,
                    attach_menu_enabled: false,
                    bot_can_edit: false,
                    close_friend: false,
                    stories_hidden: false,
                    stories_unavailable: true,
                    contact_require_premium: false,
                    bot_business: false,
                    bot_has_main_app: false,
                    bot_forum_view: false,
                    bot_forum_can_manage_topics: false,
                    bot_can_manage_bots: false,
                    bot_guestchat: false,
                    bot_guard: false,
                    bot_forum_sidebar: false,
                    id,
                    access_hash: None,
                    first_name: None,
                    last_name: None,
                    username: None,
                    phone: None,
                    photo: None,
                    status: None,
                    bot_info_version: None,
                    restriction_reason: None,
                    bot_inline_placeholder: None,
                    lang_code: None,
                    emoji_status: None,
                    usernames: None,
                    stories_max_id: None,
                    color: None,
                    profile_color: None,
                    bot_active_users: None,
                    bot_verification_icon: None,
                    send_paid_messages_stars: None,
                    linked_community_id: None,
                })
            };
            assert!(check_self_user(&[make_user(42, true, false)], 42, false).is_ok());
            assert!(check_self_user(&[make_user(42, true, true)], 42, false).is_err());
            assert!(check_self_user(&[make_user(42, true, true)], 42, true).is_ok());
            assert!(check_self_user(&[make_user(42, true, false)], 42, true).is_err());
        }

        #[test]
        fn sent_message_id_must_match_durable_random_id() {
            let response = || {
                tl::enums::Updates::UpdateShort(tl::types::UpdateShort {
                    update: tl::types::UpdateMessageId {
                        id: 123,
                        random_id: 987,
                    }
                    .into(),
                    date: 0,
                })
            };
            assert_eq!(sent_id(response(), 987).unwrap(), 123);
            assert!(sent_id(response(), 988).is_err());
        }

        #[test]
        fn managed_channel_rights_enforce_private_broadcast_service_admin_and_owner_creator() {
            let rights = |post: bool, delete: bool| {
                tl::enums::ChatAdminRights::Rights(tl::types::ChatAdminRights {
                    change_info: false,
                    post_messages: post,
                    edit_messages: false,
                    delete_messages: delete,
                    ban_users: false,
                    invite_users: false,
                    pin_messages: false,
                    add_admins: false,
                    anonymous: false,
                    manage_call: false,
                    other: false,
                    manage_topics: false,
                    post_stories: false,
                    edit_stories: false,
                    delete_stories: false,
                    manage_direct_messages: false,
                    manage_ranks: false,
                    manage_linked_peers: false,
                    manage_welcome_messages: false,
                })
            };
            let base_channel = || tl::types::Channel {
                creator: false,
                left: false,
                broadcast: true,
                verified: false,
                megagroup: false,
                restricted: false,
                signatures: false,
                min: false,
                scam: false,
                has_link: false,
                has_geo: false,
                slowmode_enabled: false,
                call_active: false,
                call_not_empty: false,
                fake: false,
                gigagroup: false,
                noforwards: false,
                join_to_send: false,
                join_request: false,
                forum: false,
                stories_hidden: false,
                stories_hidden_min: false,
                stories_unavailable: true,
                signature_profiles: false,
                autotranslation: false,
                broadcast_messages_allowed: false,
                monoforum: false,
                forum_tabs: false,
                in_news: false,
                forum_sidebar: false,
                id: 555_001,
                access_hash: Some(444),
                title: "Private Vault".to_owned(),
                username: None,
                photo: tl::enums::ChatPhoto::Empty,
                date: 0,
                restriction_reason: None,
                admin_rights: Some(rights(true, true)),
                banned_rights: None,
                default_banned_rights: None,
                participants_count: None,
                usernames: None,
                stories_max_id: None,
                color: None,
                profile_color: None,
                emoji_status: None,
                level: None,
                subscription_until_date: None,
                bot_verification_icon: None,
                send_paid_messages_stars: None,
                linked_monoforum_id: None,
                linked_community_id: None,
                pinned_msg_id: None,
            };
            let creator = |user_id: i64| {
                tl::enums::ChannelParticipant::Creator(tl::types::ChannelParticipantCreator {
                    user_id,
                    admin_rights: rights(true, true),
                    rank: None,
                })
            };
            let admin_only = |user_id: i64| {
                tl::enums::ChannelParticipant::Admin(tl::types::ChannelParticipantAdmin {
                    can_edit: false,
                    is_self: false,
                    user_id,
                    inviter_id: None,
                    promoted_by: 1,
                    date: 0,
                    admin_rights: rights(true, true),
                    rank: None,
                })
            };

            assert_eq!(
                check_managed_channel_rights(&base_channel(), Some(&creator(7001)), 7001),
                Ok(())
            );
            assert_eq!(
                check_managed_channel_rights(&base_channel(), Some(&creator(7002)), 7001),
                Err("owner_not_creator")
            );
            assert_eq!(
                check_managed_channel_rights(&base_channel(), Some(&admin_only(7001)), 7001),
                Err("owner_not_creator")
            );
            assert_eq!(
                check_managed_channel_rights(&base_channel(), None, 7001),
                Err("owner_not_creator")
            );

            let mut left = base_channel();
            left.left = true;
            assert_eq!(
                check_managed_channel_rights(&left, Some(&creator(7001)), 7001),
                Err("service_left")
            );

            let mut public = base_channel();
            public.username = Some("public_chan".to_owned());
            assert_eq!(
                check_managed_channel_rights(&public, Some(&creator(7001)), 7001),
                Err("channel_not_private")
            );

            let mut supergroup = base_channel();
            supergroup.broadcast = false;
            supergroup.megagroup = true;
            assert_eq!(
                check_managed_channel_rights(&supergroup, Some(&creator(7001)), 7001),
                Err("channel_inaccessible")
            );

            let mut no_admin = base_channel();
            no_admin.admin_rights = None;
            assert_eq!(
                check_managed_channel_rights(&no_admin, Some(&creator(7001)), 7001),
                Err("service_not_admin")
            );

            let mut missing_delete = base_channel();
            missing_delete.admin_rights = Some(rights(true, false));
            assert_eq!(
                check_managed_channel_rights(&missing_delete, Some(&creator(7001)), 7001),
                Err("service_missing_post_rights")
            );
        }

        #[test]
        fn managed_group_rights_enforce_private_supergroup_creator_and_service_rights() {
            let rights = |delete_messages: bool| {
                tl::enums::ChatAdminRights::Rights(tl::types::ChatAdminRights {
                    change_info: false,
                    post_messages: false,
                    edit_messages: false,
                    delete_messages,
                    ban_users: false,
                    invite_users: false,
                    pin_messages: false,
                    add_admins: false,
                    anonymous: false,
                    manage_call: false,
                    other: false,
                    manage_topics: false,
                    post_stories: false,
                    edit_stories: false,
                    delete_stories: false,
                    manage_direct_messages: false,
                    manage_ranks: false,
                    manage_linked_peers: false,
                    manage_welcome_messages: false,
                })
            };
            let banned = |send_messages: bool, send_media: bool| {
                tl::enums::ChatBannedRights::Rights(tl::types::ChatBannedRights {
                    view_messages: false,
                    send_messages,
                    send_media,
                    send_stickers: false,
                    send_gifs: false,
                    send_games: false,
                    send_inline: false,
                    embed_links: false,
                    send_polls: false,
                    change_info: false,
                    invite_users: false,
                    pin_messages: false,
                    manage_topics: false,
                    send_photos: false,
                    send_videos: false,
                    send_roundvideos: false,
                    send_audios: false,
                    send_voices: false,
                    send_docs: false,
                    send_plain: false,
                    edit_rank: false,
                    send_reactions: false,
                    manage_linked_peers: false,
                    until_date: 0,
                })
            };
            let base_group = || tl::types::Channel {
                creator: false,
                left: false,
                broadcast: false,
                verified: false,
                megagroup: true,
                restricted: false,
                signatures: false,
                min: false,
                scam: false,
                has_link: false,
                has_geo: false,
                slowmode_enabled: false,
                call_active: false,
                call_not_empty: false,
                fake: false,
                gigagroup: false,
                noforwards: false,
                join_to_send: false,
                join_request: false,
                forum: false,
                stories_hidden: false,
                stories_hidden_min: false,
                stories_unavailable: true,
                signature_profiles: false,
                autotranslation: false,
                broadcast_messages_allowed: false,
                monoforum: false,
                forum_tabs: false,
                in_news: false,
                forum_sidebar: false,
                id: 666_001,
                access_hash: Some(555),
                title: "Family Storage".to_owned(),
                username: None,
                photo: tl::enums::ChatPhoto::Empty,
                date: 0,
                restriction_reason: None,
                admin_rights: Some(rights(true)),
                banned_rights: None,
                default_banned_rights: None,
                participants_count: None,
                usernames: None,
                stories_max_id: None,
                color: None,
                profile_color: None,
                emoji_status: None,
                level: None,
                subscription_until_date: None,
                bot_verification_icon: None,
                send_paid_messages_stars: None,
                linked_monoforum_id: None,
                linked_community_id: None,
                pinned_msg_id: None,
            };
            let creator = |user_id: i64| {
                tl::enums::ChannelParticipant::Creator(tl::types::ChannelParticipantCreator {
                    user_id,
                    admin_rights: rights(true),
                    rank: None,
                })
            };
            let admin_only = |user_id: i64| {
                tl::enums::ChannelParticipant::Admin(tl::types::ChannelParticipantAdmin {
                    can_edit: false,
                    is_self: false,
                    user_id,
                    inviter_id: None,
                    promoted_by: 1,
                    date: 0,
                    admin_rights: rights(true),
                    rank: None,
                })
            };

            assert_eq!(
                check_managed_group_rights(&base_group(), Some(&creator(7001)), 7001),
                Ok(())
            );
            assert_eq!(
                check_managed_group_rights(&base_group(), Some(&creator(7002)), 7001),
                Err("owner_not_creator")
            );
            assert_eq!(
                check_managed_group_rights(&base_group(), Some(&admin_only(7001)), 7001),
                Err("owner_not_creator")
            );

            let mut broadcast = base_group();
            broadcast.broadcast = true;
            broadcast.megagroup = false;
            assert_eq!(
                check_managed_group_rights(&broadcast, Some(&creator(7001)), 7001),
                Err("group_inaccessible")
            );

            let mut public = base_group();
            public.username = Some("public_family".to_owned());
            assert_eq!(
                check_managed_group_rights(&public, Some(&creator(7001)), 7001),
                Err("group_not_private")
            );

            let mut left = base_group();
            left.left = true;
            assert_eq!(
                check_managed_group_rights(&left, Some(&creator(7001)), 7001),
                Err("service_left")
            );

            let mut no_delete = base_group();
            no_delete.admin_rights = Some(rights(false));
            assert_eq!(
                check_managed_group_rights(&no_delete, Some(&creator(7001)), 7001),
                Err("service_missing_delete_rights")
            );

            let mut send_banned = base_group();
            send_banned.banned_rights = Some(banned(true, false));
            assert_eq!(
                check_managed_group_rights(&send_banned, Some(&creator(7001)), 7001),
                Err("service_send_restricted")
            );
        }
    }
}

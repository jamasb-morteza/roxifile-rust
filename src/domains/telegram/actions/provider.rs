//! Telegram-specific routing metadata, kept out of the generic transfer aggregate.
use crate::domains::transfers::durable::UploadId;
use laravel::db;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("Telegram storage connection unavailable")]
    Unavailable,
    #[error("Telegram destination or upload geometry unsupported")]
    Unsupported,
    #[error("Telegram transfer binding does not match the authorized session and DC")]
    ScopeMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadDestination {
    SavedMessages,
    DirectUser(i64),
    PrivateChat(i64),
    BotChat(i64),
    Channel(i64),
    Group(i64),
}

impl UploadDestination {
    pub fn from_db(kind: &str, chat_id: Option<i64>) -> laravel::Result<Self> {
        match (kind, chat_id) {
            ("direct_user", Some(id)) if id > 0 => Ok(Self::DirectUser(id)),
            ("private_chat", Some(id)) if id > 0 => Ok(Self::PrivateChat(id)),
            ("bot_chat", Some(id)) if id > 0 => Ok(Self::BotChat(id)),
            ("saved_messages", None) => Ok(Self::SavedMessages),
            ("channel", Some(id)) if id != 0 => Ok(Self::Channel(id)),
            ("group", Some(id)) if id != 0 => Ok(Self::Group(id)),
            _ => Err(ProviderError::Unsupported.into()),
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::DirectUser(_) => "direct_user",
            Self::PrivateChat(_) => "private_chat",
            Self::BotChat(_) => "bot_chat",
            Self::SavedMessages => "saved_messages",
            Self::Channel(_) => "channel",
            Self::Group(_) => "group",
        }
    }

    pub fn chat_id(self) -> Option<i64> {
        match self {
            Self::SavedMessages => None,
            Self::PrivateChat(id) | Self::BotChat(id) | Self::DirectUser(id) | Self::Channel(id) | Self::Group(id) => {
                Some(id)
            }
        }
    }

    pub fn is_channel_or_group(self) -> bool {
        matches!(self, Self::Channel(_) | Self::Group(_))
    }

    pub fn destination_key(self, account_id: i64) -> String {
        match self {
            Self::DirectUser(peer) | Self::PrivateChat(peer) | Self::BotChat(peer) => {
                format!("telegram:{}:{account_id}/{peer}", self.kind())
            }
            Self::SavedMessages => format!("telegram:saved_messages:{account_id}"),
            Self::Channel(chat_id) => format!("telegram:channel:{account_id}/{chat_id}"),
            Self::Group(chat_id) => format!("telegram:group:{account_id}/{chat_id}"),
        }
    }

    pub fn locator_key(self, account_id: i64, message_id: i32, document_id: i64, dc_id: i32) -> String {
        format!(
            "{}:{message_id}:{document_id}:{dc_id}",
            self.destination_key(account_id)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadBinding {
    pub transfer: UploadId,
    pub user_id: i64,
    pub session_id: i64,
    pub account_id: i64,
    pub dc_id: i32,
    pub destination: UploadDestination,
    pub managed_generation: Option<i64>,
}

impl UploadBinding {
    pub fn scope(self) -> String {
        if self.managed_generation.is_some() || matches!(self.destination, UploadDestination::DirectUser(_)) {
            return match self.destination {
                UploadDestination::DirectUser(peer) => format!(
                    "telegram:{}:{}:{}-direct-{}-{}",
                    self.session_id,
                    self.account_id,
                    self.dc_id,
                    peer,
                    self.transfer.get()
                ),
                UploadDestination::Channel(chat_id) => format!(
                    "telegram:{}:{}:{}-managed-channel-{}-{}",
                    self.session_id,
                    self.account_id,
                    self.dc_id,
                    chat_id,
                    self.transfer.get()
                ),
                _ => format!(
                    "telegram:{}:{}:{}-managed-{}",
                    self.session_id,
                    self.account_id,
                    self.dc_id,
                    self.transfer.get()
                ),
            };
        }
        if let UploadDestination::PrivateChat(peer) | UploadDestination::BotChat(peer) = self.destination {
            return format!(
                "telegram:{}:{}:{}-{}-{}-{}",
                self.session_id,
                self.account_id,
                self.dc_id,
                self.destination.kind(),
                peer,
                self.transfer.get()
            );
        }
        format!("telegram:{}:{}:{}", self.session_id, self.account_id, self.dc_id)
    }

    pub fn destination_key(self) -> String {
        self.destination.destination_key(self.account_id)
    }
}

/// Only a fresh transfer with no forwarding history can be bound. The browser
/// selects a session (and optional Drive), never a peer, account identity or DC.
pub async fn bind(user_id: i64, transfer: UploadId, session_id: i64) -> laravel::Result<UploadBinding> {
    bind_with_mode(user_id, transfer, session_id, None, None, None).await
}

pub async fn bind_drive(
    user_id: i64,
    transfer: UploadId,
    session_id: i64,
    drive_id: Option<i64>,
    recipient_id: Option<i64>,
) -> laravel::Result<UploadBinding> {
    bind_with_mode(user_id, transfer, session_id, drive_id, recipient_id, None).await
}

pub(crate) async fn bind_protected(
    user_id: i64,
    transfer: UploadId,
    session_id: i64,
    mode: super::registry::ProtectedUploadMode,
) -> laravel::Result<UploadBinding> {
    bind_with_mode(user_id, transfer, session_id, None, None, Some(mode.as_str())).await
}

async fn bind_with_mode(
    user_id: i64,
    transfer: UploadId,
    session_id: i64,
    drive_id: Option<i64>,
    recipient_id: Option<i64>,
    mode: Option<&str>,
) -> laravel::Result<UploadBinding> {
    let id = transfer.get();
    db::transaction(async |_| {
        let row=db::query!("SELECT total_bytes,part_size,part_count FROM upload_transfers WHERE id={id} AND user_id={user_id} AND tus_enabled AND tus_terminated_at IS NULL AND tus_expires_at>clock_timestamp() AND state='queued' AND spool_state='retained' AND spool_key IS NOT NULL AND lease_owner IS NULL AND provider_upload_id IS NULL AND generation=1 AND confirmed_bytes=0 AND protected_header IS NULL FOR UPDATE").select_one().await?.ok_or(ProviderError::Unavailable)?;
        if db::query!("SELECT EXISTS(SELECT 1 FROM managed_telegram_uploads WHERE transfer_id={id})").scalar::<bool>().await? != Some(false) {
            return Err(ProviderError::ScopeMismatch.into());
        }
        let size:i64=row.try_get("total_bytes")?;
        let part:i64=row.try_get("part_size")?;
        let count:i64=row.try_get("part_count")?;
        if size<=0 || !(1024..=524288).contains(&part) || part%1024!=0 || 524288%part!=0 || !(1..=4000).contains(&count) {
            return Err(ProviderError::Unsupported.into());
        }
        let session=db::query!("SELECT kind,telegram_account_id,verified_home_dc,protected_upload_mode,destination_kind,destination_chat_id,quota_bytes,max_upload_bytes FROM telegram_sessions WHERE id={session_id} AND user_id={user_id} AND kind IN ('personal','bot') AND state='authorized' AND invalid_session_at IS NULL AND authentication_required_at IS NULL AND dc_migration_required_at IS NULL AND verified_home_dc IS NOT NULL FOR SHARE").select_one().await?.ok_or(ProviderError::Unavailable)?;
        // Recheck after acquiring the session lock so concurrent enrollment is visible.
        if db::query!("SELECT EXISTS (SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id})")
            .scalar::<bool>().await? != Some(false) {
            return Err(ProviderError::Unavailable.into());
        }
        let kind: String = session.try_get("kind")?;
        if mode.is_some() && kind != "personal" {
            return Err(ProviderError::Unavailable.into());
        }
        if session.try_get::<Option<String>>("protected_upload_mode")?.as_deref()!=mode{
            return Err(ProviderError::ScopeMismatch.into());
        }
        let account_id:i64=session.try_get("telegram_account_id")?;
        let session_quota_bytes: Option<i64> = session.try_get("quota_bytes")?;
        let session_max_upload_bytes: Option<i64> = session.try_get("max_upload_bytes")?;

        let (resolved_drive_id, dest_kind, dest_chat_id, drive_quota_bytes, drive_max_upload_bytes) =
            if let Some(did) = drive_id {
                let drive = db::query!(
                    "SELECT destination_kind, destination_chat_id, quota_bytes, max_upload_bytes, confirmed_sender_id
                     FROM telegram_drives
                     WHERE id={did} AND session_id={session_id} AND user_id={user_id} FOR SHARE"
                )
                .select_one()
                .await?
                .ok_or(ProviderError::Unavailable)?;
                if let Some(sender) = drive.try_get::<Option<i64>>("confirmed_sender_id")?
                    && sender != account_id {
                    return Err(ProviderError::ScopeMismatch.into());
                }
                (
                    Some(did),
                    drive.try_get::<String>("destination_kind")?,
                    drive.try_get::<Option<i64>>("destination_chat_id")?,
                    drive.try_get::<Option<i64>>("quota_bytes")?,
                    drive.try_get::<Option<i64>>("max_upload_bytes")?,
                )
            } else {
                let dk: String = session.try_get("destination_kind")?;
                let dc: Option<i64> = session.try_get("destination_chat_id")?;
                let matching_drive = db::query!(
                    "SELECT id FROM telegram_drives
                     WHERE session_id={session_id} AND user_id={user_id}
                       AND destination_kind={dk} AND destination_chat_id IS NOT DISTINCT FROM {dc}
                     LIMIT 1"
                )
                .scalar::<i64>()
                .await?;
                (matching_drive, dk, dc, None, None)
            };

        let destination = UploadDestination::from_db(&dest_kind, dest_chat_id)?;
        // The explicit selection confirms the locked drive's peer. It never supplies a target.
        match destination {
            UploadDestination::DirectUser(_) => return Err(ProviderError::Unsupported.into()),
            UploadDestination::PrivateChat(peer) | UploadDestination::BotChat(peer) => {
                if drive_id.is_none() || recipient_id != Some(peer) || peer == account_id || kind != "personal" {
                    return Err(ProviderError::ScopeMismatch.into());
                }
            }
            _ if recipient_id.is_some() => return Err(ProviderError::ScopeMismatch.into()),
            _ => {}
        }
        if kind == "bot" && !destination.is_channel_or_group() {
            return Err(ProviderError::Unavailable.into());
        }
        let dc_id:i32=session.try_get("verified_home_dc")?;
        // A replay of this exact binding consumes no second reservation.
        if let Some(binding)=read(user_id,transfer).await? {
            if binding.session_id!=session_id || binding.account_id!=account_id || binding.dc_id!=dc_id || binding.destination!=destination {
                return Err(ProviderError::ScopeMismatch.into());
            }
            return Ok(binding);
        }
        if let Some(max_up) = drive_max_upload_bytes.or(session_max_upload_bytes)
            && size > max_up
        {
            return Err(ProviderError::Unsupported.into());
        }
        // Serialize all new reservations for this owner before checking either narrower quota.
        crate::domains::storage::quota::admit(user_id,size).await?;
        if let Some(limit) = drive_quota_bytes
            && let Some(did) = resolved_drive_id
        {
            let used = db::query!(
                "SELECT COALESCE(SUM(t.total_bytes), 0)::bigint
                 FROM telegram_upload_bindings b
                 JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
                 WHERE b.user_id = {user_id}
                   AND b.session_id = {session_id}
                   AND (
                       b.drive_id = {did}
                       OR (
                           b.drive_id IS NULL
                           AND b.destination = {dest_kind}
                           AND b.destination_chat_id IS NOT DISTINCT FROM {dest_chat_id}
                       )
                   )
                   AND t.transfer_id <> {id}"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            if used.saturating_add(size) > limit {
                return Err(ProviderError::Unavailable.into());
            }
        }
        if let Some(limit) = session_quota_bytes {
            let used = db::query!(
                "SELECT COALESCE(SUM(t.total_bytes), 0)::bigint
                 FROM telegram_upload_bindings b
                 JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
                 WHERE b.session_id = {session_id}
                   AND b.user_id = {user_id}
                   AND t.transfer_id <> {id}"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
            if used.saturating_add(size) > limit {
                return Err(ProviderError::Unavailable.into());
            }
        }
        let binding_dest_kind = destination.kind();
        let binding_dest_chat_id = destination.chat_id();
        db::query!("INSERT INTO telegram_upload_bindings (transfer_id,user_id,session_id,account_id,dc_id,destination,destination_chat_id,drive_id) VALUES ({id},{user_id},{session_id},{account_id},{dc_id},{binding_dest_kind},{binding_dest_chat_id},{resolved_drive_id}) ON CONFLICT (transfer_id) DO NOTHING").insert().await?;
        // Never allow rebinding, even if the second requested account is valid.
        let binding=read(user_id,transfer).await?.ok_or(ProviderError::Unavailable)?;
        if binding.session_id!=session_id || binding.account_id!=account_id || binding.dc_id!=dc_id || binding.destination!=destination {
            return Err(ProviderError::ScopeMismatch.into());
        }
        Ok(binding)
    }).await
}

/// Resolve the immutable session owner separately from the file owner.
pub(crate) async fn service_owner(binding: UploadBinding) -> laravel::Result<i64> {
    if binding.managed_generation.is_none() && !matches!(binding.destination, UploadDestination::DirectUser(_)) {
        return Ok(binding.user_id);
    }
    let id = binding.transfer.get();
    let user = binding.user_id;
    let session = binding.session_id;
    let account = binding.account_id;
    let dc = binding.dc_id;
    let dest_kind = binding.destination.kind();
    let dest_chat_id = binding.destination.chat_id();
    db::query!(
        "SELECT service_owner_id FROM telegram_transfer_routes
        WHERE transfer_id={id} AND user_id={user} AND session_id={session} AND account_id={account}
        AND dc_id={dc} AND destination={dest_kind} AND destination_chat_id IS NOT DISTINCT FROM {dest_chat_id}
        AND managed_generation IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| ProviderError::ScopeMismatch.into())
}

pub(crate) async fn ensure_runtime_binding(binding: UploadBinding, owner: i64) -> laravel::Result<()> {
    if binding.managed_generation.is_some() || matches!(binding.destination, UploadDestination::DirectUser(_)) {
        let grant = super::managed_uploads::resolve_for_owner(binding.user_id, binding.transfer).await?;
        let expected_dest = grant.destination()?;
        if (
            owner,
            binding.session_id,
            binding.account_id,
            binding.dc_id,
            binding.destination,
        ) != (
            grant.service_owner,
            grant.session,
            grant.account,
            grant.dc,
            expected_dest,
        ) {
            return Err(ProviderError::ScopeMismatch.into());
        }
    } else if owner != binding.user_id {
        return Err(ProviderError::ScopeMismatch.into());
    }
    Ok(())
}

pub async fn read(user_id: i64, transfer: UploadId) -> laravel::Result<Option<UploadBinding>> {
    let id = transfer.get();
    let row = db::query!(
        "SELECT session_id,account_id,dc_id,destination,destination_chat_id,managed_generation FROM telegram_transfer_routes WHERE transfer_id={id} AND user_id={user_id}"
    )
    .select_one()
    .await?;
    row.map(|r| {
        let dest_kind: String = r.try_get("destination")?;
        let dest_chat_id: Option<i64> = r.try_get("destination_chat_id")?;
        Ok(UploadBinding {
            transfer,
            user_id,
            session_id: r.try_get("session_id")?,
            account_id: r.try_get("account_id")?,
            dc_id: r.try_get("dc_id")?,
            destination: UploadDestination::from_db(&dest_kind, dest_chat_id)?,
            managed_generation: r.try_get("managed_generation")?,
        })
    })
    .transpose()
}

/// A provider tick must match the immutable binding and a currently authorized
/// account. The same check runs under the transfer row lock before dispatch.
pub(crate) async fn check_scope(user_id: i64, transfer: UploadId, scope: &str) -> laravel::Result<()> {
    let Some(binding) = read(user_id, transfer).await? else {
        let id = transfer.get();
        let reserved = db::query!("SELECT EXISTS(SELECT 1 FROM managed_telegram_uploads WHERE transfer_id={id})")
            .scalar::<bool>()
            .await?;
        return if scope.starts_with("telegram:") || reserved != Some(false) {
            Err(ProviderError::ScopeMismatch.into())
        } else {
            Ok(())
        };
    };
    if binding.scope() != scope {
        return Err(ProviderError::ScopeMismatch.into());
    }
    let session_id = binding.session_id;
    let user_id = service_owner(binding).await?;
    ensure_runtime_binding(binding, user_id).await?;
    super::rpc::ensure_valid_session(user_id, session_id).await?;
    let account_id = binding.account_id;
    let dc_id = binding.dc_id;
    let allow_bot = binding.destination.is_channel_or_group();
    let valid=db::query!("SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE id={session_id} AND user_id={user_id} AND telegram_account_id={account_id} AND verified_home_dc={dc_id} AND kind IN ('personal','bot') AND (kind='personal' OR {allow_bot}) AND state='authorized' AND invalid_session_at IS NULL)").scalar::<bool>().await?;
    if valid != Some(true) {
        return Err(ProviderError::Unavailable.into());
    }
    Ok(())
}

/// PostgreSQL is the durable work queue. No notification is needed for correctness.
/// Never automatically steal an expired transfer lease or retry an uncertain part.
/// Weighted selection over the durable, eligibility-filtered account queues.
pub async fn next_scheduled(
    user_id: i64,
    session_id: i64,
    dc_id: i32,
    order: &crate::domains::transfers::qos::DispatchOrder,
    download: bool,
    publish: bool,
    bulk_ready: bool,
) -> laravel::Result<Option<(usize, crate::domains::transfers::qos::WorkClass, UploadBinding)>> {
    use crate::domains::transfers::qos::WorkClass;
    let mut checked = [false; 3];
    for (slot, class) in order.candidates() {
        if std::mem::replace(&mut checked[class as usize], true) {
            continue;
        }
        let binding = match class {
            WorkClass::Download if download && bulk_ready => next_download(user_id, session_id, dc_id).await?,
            WorkClass::Upload if bulk_ready => next_ready(user_id, session_id, dc_id).await?,
            WorkClass::Publish if publish => next_publication(user_id, session_id, dc_id).await?,
            _ => None,
        };
        if let Some(binding) = binding {
            return Ok(Some((slot, class, binding)));
        }
    }
    Ok(None)
}

pub async fn next_ready(user_id: i64, session_id: i64, dc_id: i32) -> laravel::Result<Option<UploadBinding>> {
    next_work(user_id, session_id, dc_id, false).await
}

pub async fn next_publication(user_id: i64, session_id: i64, dc_id: i32) -> laravel::Result<Option<UploadBinding>> {
    next_work(user_id, session_id, dc_id, true).await
}

async fn next_work(
    user_id: i64,
    session_id: i64,
    dc_id: i32,
    publication: bool,
) -> laravel::Result<Option<UploadBinding>> {
    let row=db::query!("SELECT b.user_id,b.transfer_id,b.account_id,b.destination,b.destination_chat_id,b.managed_generation FROM telegram_transfer_routes b
        JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id
        WHERE b.service_owner_id={user_id} AND b.available AND b.session_id={session_id} AND b.dc_id={dc_id}
        AND s.state='authorized' AND s.kind IN ('personal','bot') AND b.destination IN ('saved_messages','channel','group','private_chat','bot_chat','direct_user')
        AND (s.kind='personal' OR b.destination IN ('channel','group'))
        AND s.verified_home_dc=b.dc_id
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL AND (s.flood_until IS NULL OR s.flood_until<=clock_timestamp())
        AND t.protected_header IS NULL AND t.tus_enabled AND t.tus_terminated_at IS NULL AND (t.ingress_bytes=t.total_bytes OR t.tus_expires_at>clock_timestamp())
        AND t.spool_state='retained' AND t.spool_key IS NOT NULL AND t.lease_owner IS NULL
        AND (({publication} AND t.state='ready_to_publish' AND t.publication_key IS NULL)
        OR (NOT {publication} AND (t.state IN ('queued','transferring') OR (t.state='retry_waiting' AND t.retry_at<=clock_timestamp()))
        AND (t.ingress_bytes=t.total_bytes OR t.ingress_bytes-t.confirmed_bytes>=t.part_size)))
        AND NOT EXISTS (SELECT 1 FROM telegram_transfer_routes r JOIN upload_transfers x ON x.id=r.transfer_id
            WHERE r.session_id=b.session_id AND (r.available OR x.retry_class='rate_limited') AND ((x.state='retry_waiting' AND x.retry_class='rate_limited' AND x.retry_at>clock_timestamp())
            OR (x.state='paused' AND x.provider_upload_id IS NOT NULL)
            OR x.state IN ('publishing','verifying','needs_review')
            OR (x.state IN ('transferring','ready_to_publish') AND x.lease_owner IS NOT NULL AND x.lease_expires_at<=clock_timestamp())))
        ORDER BY t.updated_at,t.id LIMIT 1").select_one().await?;
    row.map(|r| {
        let dest_kind: String = r.try_get("destination")?;
        let dest_chat_id: Option<i64> = r.try_get("destination_chat_id")?;
        Ok(UploadBinding {
            transfer: UploadId::from_db(r.try_get("transfer_id")?)?,
            user_id: r.try_get("user_id")?,
            session_id,
            account_id: r.try_get("account_id")?,
            dc_id,
            destination: UploadDestination::from_db(&dest_kind, dest_chat_id)?,
            managed_generation: r.try_get("managed_generation")?,
        })
    })
    .transpose()
}

/// Reconcile a bounded set of expired transfer leases for an already verified
/// account. This is safe even if an old remote result is still outstanding:
/// unresolved claims are quarantined instead of replayed.
pub async fn recover_expired_work(
    user_id: i64,
    session_id: i64,
    dc_id: i32,
) -> laravel::Result<Vec<(UploadId, crate::domains::transfers::durable::recovery::RecoveryOutcome)>> {
    use crate::domains::transfers::durable::recovery;
    let rows = db::query!(
        "SELECT t.id,t.user_id FROM upload_transfers t
        JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id
        WHERE b.service_owner_id={user_id} AND b.available AND b.session_id={session_id} AND b.dc_id={dc_id}
        AND s.state='authorized' AND s.invalid_session_at IS NULL AND s.kind IN ('personal','bot') AND s.verified_home_dc=b.dc_id
        AND t.state IN ('transferring','ready_to_publish','publishing','verifying','needs_review')
        AND t.lease_owner IS NOT NULL AND t.lease_expires_at<=clock_timestamp()
        AND t.spool_state='retained' AND t.spool_key IS NOT NULL
        ORDER BY t.lease_expires_at,t.id LIMIT 32"
    )
    .select()
    .await?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let id = UploadId::from_db(row.try_get("id")?)?;
        let outcome = recovery::recover_expired(row.try_get("user_id")?, id).await?;
        if outcome != recovery::RecoveryOutcome::Unchanged {
            result.push((id, outcome));
        }
    }
    Ok(result)
}

/// Discover durable cache work for the same verified account; no second sender.
/// A cache retry deadline is object-local; the session flood deadline is
/// authoritative for provider-wide waits (including legacy backfilled waits).
pub async fn next_download(user_id: i64, session_id: i64, dc_id: i32) -> laravel::Result<Option<UploadBinding>> {
    let row=db::query!("SELECT b.user_id,b.transfer_id,b.account_id,b.destination,b.destination_chat_id,b.managed_generation FROM download_cache c
        JOIN telegram_transfer_routes b ON b.transfer_id=c.object_id AND b.user_id=c.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id
        JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
        WHERE b.service_owner_id={user_id} AND b.available AND b.session_id={session_id} AND b.dc_id={dc_id}
        AND s.state='authorized' AND s.kind IN ('personal','bot') AND b.destination IN ('saved_messages','channel','group','private_chat','bot_chat','direct_user')
        AND (s.kind='personal' OR b.destination IN ('channel','group'))
        AND s.verified_home_dc=b.dc_id
        AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL AND (s.flood_until IS NULL OR s.flood_until<=clock_timestamp())
        AND t.state='completed' AND t.spool_state='cleaned'
        AND NOT c.removal_requested AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=c.object_id AND r.user_id=c.user_id) AND (c.state='queued' OR (c.state='retry_waiting' AND c.retry_at<=clock_timestamp()))
        AND NOT EXISTS(SELECT 1 FROM telegram_transfer_routes r JOIN upload_transfers x ON x.id=r.transfer_id WHERE r.session_id=b.session_id AND (r.available OR x.retry_class='rate_limited') AND ((x.state='retry_waiting' AND x.retry_class='rate_limited' AND x.retry_at>clock_timestamp()) OR (x.state='paused' AND x.provider_upload_id IS NOT NULL) OR x.state IN ('publishing','verifying','needs_review') OR (x.state IN ('transferring','ready_to_publish') AND x.lease_owner IS NOT NULL AND x.lease_expires_at<=clock_timestamp())))
        ORDER BY c.updated_at,c.object_id LIMIT 1").select_one().await?;
    row.map(|r| {
        let dest_kind: String = r.try_get("destination")?;
        let dest_chat_id: Option<i64> = r.try_get("destination_chat_id")?;
        Ok(UploadBinding {
            transfer: UploadId::from_db(r.try_get("transfer_id")?)?,
            user_id: r.try_get("user_id")?,
            session_id,
            account_id: r.try_get("account_id")?,
            dc_id,
            destination: UploadDestination::from_db(&dest_kind, dest_chat_id)?,
            managed_generation: r.try_get("managed_generation")?,
        })
    })
    .transpose()
}

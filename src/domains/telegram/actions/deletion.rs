//! Explicit single-attempt destruction and independent absence reconciliation.
//! An uncertain destructive RPC is never automatically replayed.
use super::{
    provider::{self, ProviderError, UploadBinding},
    publication::{MessageLocator, PublicationTransport, RemoteDocument},
};
use crate::support::transfers::{FileSize, durable::spool::Spool};
use laravel::db;
use std::{future::Future, time::Duration};

const DEADLINE: Duration = Duration::from_secs(30);

pub trait DeletionTransport: PublicationTransport {
    /// One exact previously inspected message, never a peer-wide deletion.
    fn delete_message(&self, id: i32) -> impl Future<Output = laravel::Result<()>> + Send;
    /// Explicit, matching provider absence evidence only. Errors are not absence.
    fn absent(&self, id: i32) -> impl Future<Output = laravel::Result<bool>> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dispatch,
    Reconcile,
}

struct Evidence {
    locator: MessageLocator,
    size: FileSize,
    random: i64,
}
struct Claim {
    token: String,
    evidence: Evidence,
}

async fn checked_binding(b: UploadBinding, scope: &str) -> laravel::Result<()> {
    if provider::read(b.user_id, b.transfer).await? != Some(b) {
        return Err(ProviderError::ScopeMismatch.into());
    }
    provider::check_scope(b.user_id, b.transfer, scope).await
}

async fn claim(b: UploadBinding, mode: Mode) -> laravel::Result<Claim> {
    let id = b.transfer.get();
    let user = b.user_id;
    let expected = match mode {
        Mode::Dispatch => "pending",
        Mode::Reconcile => "needs_review",
    };
    db::transaction(async |_|{
        // Object row is the reference fence; request state is independently fenced.
        db::query!("SELECT id FROM storage_objects WHERE id={id} AND user_id={user} FOR UPDATE").select_one().await?.ok_or(ProviderError::Unavailable)?;
        let dest=b.destination_key();
        let row=db::query!("SELECT t.telegram_message_id,t.file_identifier,t.publication_key,t.total_bytes,r.dispatched_locator
            FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
            JOIN storage_object_deletion_requests r ON r.object_id=o.id AND r.user_id=o.user_id
            WHERE o.id={id} AND o.user_id={user} AND r.state={expected}
            AND (r.lease_expires_at IS NULL OR r.lease_expires_at<=clock_timestamp())
            AND t.state='completed' AND t.spool_key IS NOT NULL AND t.destination_key={dest}
            AND t.telegram_message_id>0 AND t.total_bytes=o.size_bytes AND t.verified_bytes=o.size_bytes
            AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256 AND t.destination_verified_at=o.verified_at
            AND NOT EXISTS(SELECT 1 FROM files f WHERE f.object_id=o.id AND f.user_id=o.user_id) AND NOT EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=o.id AND v.user_id=o.user_id)
            FOR UPDATE OF r").select_one().await?.ok_or(ProviderError::Unavailable)?;
        let message=row.try_get::<i32>("telegram_message_id")?;
        let key=row.try_get::<String>("file_identifier")?;
        let doc=key.split(':').nth(4).and_then(|v|v.parse::<i64>().ok()).filter(|v|*v!=0).ok_or(ProviderError::ScopeMismatch)?;
        let locator=MessageLocator{account_id:b.account_id,message_id:message,document_id:doc,dc_id:b.dc_id};
        if locator.key()!=key || (mode==Mode::Reconcile && row.try_get::<Option<String>>("dispatched_locator")?.as_deref()!=Some(key.as_str())){return Err(ProviderError::ScopeMismatch.into());}
        let publication=row.try_get::<String>("publication_key")?;
        let random=publication.strip_prefix("telegram:publication:").and_then(|v|v.parse::<i64>().ok()).filter(|v|*v!=0).ok_or(ProviderError::ScopeMismatch)?;
        let size=FileSize::new(u64::try_from(row.try_get::<i64>("total_bytes")?)?)?;
        let token=db::query!("UPDATE storage_object_deletion_requests SET lease_token=gen_random_uuid(),lease_expires_at=clock_timestamp()+interval '180 seconds' WHERE object_id={id} AND user_id={user} RETURNING lease_token::text AS token").update_returning().await?.ok_or(ProviderError::Unavailable)?.try_get("token")?;
        Ok(Claim{token,evidence:Evidence{locator,size,random}})
    }).await
}

fn matches_document<L>(doc: &RemoteDocument<L>, b: UploadBinding, e: &Evidence) -> bool {
    doc.locator == e.locator
        && doc.size == e.size
        && doc.filename == format!("roxifile-{}.bin", b.transfer.get())
        && doc.caption == format!("RoxiFile upload {}", e.random)
}

async fn before_dispatch(b: UploadBinding, c: &Claim) -> laravel::Result<()> {
    let id = b.transfer.get();
    let user = b.user_id;
    let token = c.token.as_str();
    let message = c.evidence.locator.message_id;
    let locator = c.evidence.locator.key();
    let changed=db::query!("UPDATE storage_object_deletion_requests r SET state='needs_review',dispatched_at=clock_timestamp(),dispatched_locator={locator}
        WHERE object_id={id} AND user_id={user} AND state='pending' AND lease_token::text={token}
        AND lease_expires_at>clock_timestamp() AND dispatched_at IS NULL
        AND NOT EXISTS(SELECT 1 FROM files f WHERE f.object_id=r.object_id AND f.user_id=r.user_id) AND NOT EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=r.object_id AND v.user_id=r.user_id)
        AND EXISTS(SELECT 1 FROM upload_transfers t JOIN telegram_upload_bindings b ON b.transfer_id=t.id AND b.user_id=t.user_id
            JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id AND s.telegram_account_id=b.account_id
            WHERE t.id=r.object_id AND t.user_id=r.user_id AND t.state='completed' AND t.telegram_message_id={message} AND t.file_identifier={locator}
            AND s.state='authorized' AND s.invalid_session_at IS NULL AND s.kind='personal' AND s.verified_home_dc=b.dc_id)").update().await?;
    if changed != 1 {
        return Err(ProviderError::Unavailable.into());
    }
    Ok(())
}

async fn acknowledge(b: UploadBinding, c: &Claim) -> laravel::Result<()> {
    let id = b.transfer.get();
    let user = b.user_id;
    let token = c.token.as_str();
    if db::query!("UPDATE storage_object_deletion_requests SET acknowledged_at=clock_timestamp()
        WHERE object_id={id} AND user_id={user} AND state='needs_review' AND lease_token::text={token} AND lease_expires_at>clock_timestamp()").update().await?!=1{return Err(ProviderError::Unavailable.into());}
    Ok(())
}

async fn verified(b: UploadBinding, c: &Claim) -> laravel::Result<()> {
    let id = b.transfer.get();
    let user = b.user_id;
    let token = c.token.as_str();
    let message = c.evidence.locator.message_id;
    let locator = c.evidence.locator.key();
    db::transaction(async |_|{
        db::query!("SELECT id FROM storage_objects WHERE id={id} AND user_id={user} FOR UPDATE").select_one().await?.ok_or(ProviderError::Unavailable)?;
        if db::query!("UPDATE storage_object_deletion_requests r SET state='verified',verified_at=clock_timestamp(),lease_token=NULL,lease_expires_at=NULL
            WHERE object_id={id} AND user_id={user} AND state='needs_review' AND lease_token::text={token} AND lease_expires_at>clock_timestamp()
            AND dispatched_locator={locator}
            AND NOT EXISTS(SELECT 1 FROM files f WHERE f.object_id=r.object_id AND f.user_id=r.user_id) AND NOT EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=r.object_id AND v.user_id=r.user_id)
            AND EXISTS(SELECT 1 FROM upload_transfers t WHERE t.id=r.object_id AND t.user_id=r.user_id AND t.state='completed' AND t.telegram_message_id={message} AND t.file_identifier={locator})").update().await?!=1{
            return Err(ProviderError::Unavailable.into());
        }
        // Physical removal uses existing private-file locking, fsync and quota
        // settlement. Existing provider FloodWait deadlines are not erased.
        db::query!("UPDATE upload_transfers SET spool_state='cleanup_pending',cleanup_requested_at=COALESCE(cleanup_requested_at,clock_timestamp()),updated_at=clock_timestamp()
            WHERE id={id} AND user_id={user} AND state='completed' AND spool_state='retained' AND lease_owner IS NULL").update().await?;
        db::query!("UPDATE download_cache SET removal_requested=true,updated_at=clock_timestamp() WHERE object_id={id} AND user_id={user}").update().await?;
        Ok(())
    }).await
}

/// Runs only inside an exclusively restored account runtime (or a test fixture).
/// Holds the stable spool guard, not a database transaction, across bounded RPCs.
pub async fn settle(
    spool: &Spool,
    transport: &impl DeletionTransport,
    b: UploadBinding,
    mode: Mode,
) -> laravel::Result<()> {
    checked_binding(b, transport.scope()).await?;
    super::rpc::ensure_ready(b.user_id, b.session_id).await?;
    let _guard = spool.deletion_guard(b.user_id, b.transfer.get()).await?;
    let c = claim(b, mode).await?;
    let result = async {
        let message = c.evidence.locator.message_id;
        if mode == Mode::Dispatch {
            let doc = super::rpc::call(b, async {
                tokio::time::timeout(DEADLINE, transport.inspect(message)).await?
            })
            .await?;
            if !matches_document(&doc, b, &c.evidence) {
                return Err(ProviderError::ScopeMismatch.into());
            }
            checked_binding(b, transport.scope()).await?;
            // Persist irreversible intent before sending the only destructive RPC.
            before_dispatch(b, &c).await?;
            super::rpc::call(b, async {
                tokio::time::timeout(DEADLINE, transport.delete_message(message)).await?
            })
            .await?;
            acknowledge(b, &c).await?;
        }
        checked_binding(b, transport.scope()).await?;
        if !super::rpc::call(b, async {
            tokio::time::timeout(DEADLINE, transport.absent(message)).await?
        })
        .await?
        {
            return Err(ProviderError::Unavailable.into());
        }
        checked_binding(b, transport.scope()).await?;
        verified(b, &c).await
    }
    .await;
    if result.is_err() {
        let id = b.transfer.get();
        let user = b.user_id;
        let token = c.token.as_str();
        // Keep the durable dispatch intent even on lost ACK. A crashed worker
        // leaves its lease to expire. Reconcile never sends a deletion.
        let _ = db::query!("UPDATE storage_object_deletion_requests SET lease_token=NULL,lease_expires_at=NULL WHERE object_id={id} AND user_id={user} AND lease_token::text={token}").update().await;
    }
    result
}

/// Final receipt only after existing durable cleanup paths release all quotas.
/// Retain object/transfer metadata and the deletion tombstone as evidence.
pub async fn record_reclaimed() -> laravel::Result<u64> {
    db::query!("WITH ready AS (
        SELECT r.object_id FROM storage_object_deletion_requests r JOIN upload_transfers t ON t.id=r.object_id AND t.user_id=r.user_id
        WHERE r.state='verified' AND t.state='completed' AND t.spool_state='cleaned'
        AND NOT EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=r.object_id) AND NOT EXISTS(SELECT 1 FROM source_repairs q WHERE q.object_id=r.object_id AND q.released_at IS NULL AND q.abandoned_at IS NULL)
        AND NOT EXISTS(SELECT 1 FROM files f WHERE f.object_id=r.object_id) AND NOT EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=r.object_id)
        ORDER BY r.verified_at,r.object_id LIMIT 32 FOR UPDATE OF r SKIP LOCKED
    ) UPDATE storage_object_deletion_requests r SET state='reclaimed',reclaimed_at=clock_timestamp() FROM ready WHERE r.object_id=ready.object_id AND r.state='verified'").update().await
}

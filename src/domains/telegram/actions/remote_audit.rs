//! Bounded, read-only re-verification of existing referenced objects.
//! Never repairs, publishes, deletes, or changes the historical receipt.
use super::{
    deletion::DeletionTransport,
    provider::{self, ProviderError, UploadBinding},
    publication::{MessageLocator, ReferenceRefresh, RemoteReadError, check_document, reference_failure},
};
use crate::domains::transfers::{FileSize, Sha256Digest};
use laravel::db;
use sha2::{Digest, Sha256};
use std::time::Duration;

const CHUNK: u64 = 512 * 1024;
const MAX_HASH: u64 = 64 * 1024 * 1024;
const RPC_TIMEOUT: Duration = Duration::from_secs(30);
const AUDIT_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    MetadataMatches,
    ContentMatches,
    ExplicitlyAbsent,
    MetadataMismatch,
    ContentMismatch,
    SizeLimit,
    Unavailable,
    AuthenticationRequired,
    InvalidSession,
    InvalidFileReference,
    DcMigrationRequired,
    RateLimited(u32),
    TimedOut,
    LocalEvidenceChanged,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Evidence {
    pub(crate) locator: MessageLocator,
    pub(crate) size: FileSize,
    pub(crate) digest: Sha256Digest,
    pub(crate) random_id: i64,
}

pub(crate) async fn evidence(b: UploadBinding) -> laravel::Result<Option<Evidence>> {
    let owner = b.user_id;
    let id = b.transfer.get();
    let session = b.session_id;
    let account = b.account_id;
    let dc = b.dc_id;
    let destination = b.destination_key();
    let row=db::query!("SELECT o.size_bytes,o.sha256,t.telegram_message_id,t.file_identifier,t.publication_key
        FROM storage_objects o JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
        JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id
        WHERE o.id={id} AND o.user_id={owner} AND b.available AND b.session_id={session} AND b.account_id={account} AND b.dc_id={dc}
        AND s.state='authorized' AND s.invalid_session_at IS NULL AND s.kind IN ('personal','bot') AND (s.kind='personal' OR b.destination IN ('channel','group')) AND s.telegram_account_id=b.account_id AND s.verified_home_dc=b.dc_id
        AND t.state='completed' AND t.destination_key={destination} AND t.telegram_message_id>0
        AND t.total_bytes=o.size_bytes AND t.ingress_bytes=o.size_bytes AND t.confirmed_bytes=o.size_bytes
        AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256
        AND t.destination_verified_at=o.verified_at
        AND (EXISTS(SELECT 1 FROM files f WHERE f.object_id=o.id AND f.user_id=o.user_id) OR EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=o.id AND v.user_id=o.user_id))
        AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)")
        .select_one().await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let Some(key) = row.try_get::<Option<String>>("file_identifier")? else {
        return Ok(None);
    };
    let Some(document_id) = key
        .split(':')
        .nth(4)
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v != 0)
    else {
        return Ok(None);
    };
    let locator = MessageLocator {
        destination: b.destination,
        account_id: account,
        message_id: row.try_get("telegram_message_id")?,
        document_id,
        dc_id: dc,
    };
    let Some(publication) = row.try_get::<Option<String>>("publication_key")? else {
        return Ok(None);
    };
    let Some(random_id) = publication
        .strip_prefix("telegram:publication:")
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v != 0)
    else {
        return Ok(None);
    };
    if key != locator.key() || publication != format!("telegram:publication:{random_id}") {
        return Ok(None);
    }
    let size = FileSize::new(u64::try_from(row.try_get::<i64>("size_bytes")?)?)?;
    let digest = Sha256Digest::from_bytes(
        row.try_get::<Vec<u8>>("sha256")?
            .try_into()
            .map_err(|_| ProviderError::ScopeMismatch)?,
    );
    Ok(Some(Evidence {
        locator,
        size,
        digest,
        random_id,
    }))
}

async fn registry_invalid(b: UploadBinding) -> laravel::Result<bool> {
    Ok(super::registry::info(provider::service_owner(b).await?, b.session_id)
        .await?
        .invalid_session)
}

/// An exclusively restored runtime supplies the live transport. The absence
/// operation is reused from deletion settlement, but no destructive method is
/// ever invoked here. A full audit reads at most 64 MiB, one chunk at a time.
pub async fn audit(transport: &impl DeletionTransport, b: UploadBinding, full: bool) -> laravel::Result<Outcome> {
    if transport.scope() != b.scope() || provider::read(b.user_id, b.transfer).await? != Some(b) {
        return Err(ProviderError::ScopeMismatch.into());
    }
    if registry_invalid(b).await? {
        return Ok(Outcome::InvalidSession);
    }
    let expected = evidence(b).await?.ok_or(ProviderError::Unavailable)?;
    if full && expected.size.get() > MAX_HASH {
        return Ok(Outcome::SizeLimit);
    }
    let result = tokio::time::timeout(AUDIT_TIMEOUT, inspect(transport, b, &expected, full)).await;
    let outcome = match result {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error))
            if error.downcast_ref::<super::rpc::ProviderEvidenceUnstored>().is_some()
                || crate::domains::transfers::durable::database_failure(&error) =>
        {
            return Err(error);
        }
        Ok(Err(error)) => match error.downcast_ref::<RemoteReadError>() {
            Some(RemoteReadError::RateLimited(seconds)) => Outcome::RateLimited(*seconds),
            None if error.downcast_ref::<super::rpc::DcMigrationRequired>().is_some() => Outcome::DcMigrationRequired,
            None if reference_failure(&error) => Outcome::InvalidFileReference,
            None if error.downcast_ref::<super::rpc::InvalidSession>().is_some() => Outcome::InvalidSession,
            None if error.downcast_ref::<super::rpc::AuthenticationRequired>().is_some() => {
                Outcome::AuthenticationRequired
            }
            None if error.downcast_ref::<tokio::time::error::Elapsed>().is_some() => Outcome::TimedOut,
            None => Outcome::Unavailable,
        },
        Err(_) => Outcome::TimedOut,
    };
    // A concurrent purge, registry invalidation or receipt change makes the
    // observation stale. Do not retain a misleading positive/absence result.
    if outcome == Outcome::InvalidSession {
        return Ok(outcome);
    }
    if evidence(b).await?.as_ref() != Some(&expected) {
        return Ok(Outcome::LocalEvidenceChanged);
    }
    Ok(outcome)
}

async fn inspect(
    transport: &impl DeletionTransport,
    b: UploadBinding,
    e: &Evidence,
    full: bool,
) -> laravel::Result<Outcome> {
    let message = e.locator.message_id;
    // Explicit, exact provider absence response only. No absence inference
    // from failed inspect, missing bytes, timeout, auth or FloodWait.
    if super::rpc::call(b, async {
        tokio::time::timeout(RPC_TIMEOUT, transport.absent(message)).await?
    })
    .await?
    {
        return Ok(Outcome::ExplicitlyAbsent);
    }
    let mut remote = super::rpc::call(b, async {
        tokio::time::timeout(RPC_TIMEOUT, transport.inspect(message)).await?
    })
    .await?;
    if check_document(&remote, b, message, e.size, e.random_id, Some(e.locator)).is_err() {
        return Ok(Outcome::MetadataMismatch);
    }
    if !full {
        return Ok(Outcome::MetadataMatches);
    }
    let mut refresh = ReferenceRefresh::new(b, &remote, e.random_id);
    let mut hash = Sha256::new();
    let mut offset = 0;
    while offset < e.size.get() {
        let reply = super::rpc::call(b, async {
            tokio::time::timeout(RPC_TIMEOUT, transport.read_chunk(&remote.location, offset as i64)).await?
        })
        .await;
        let bytes = refresh
            .retry_expired(transport, &mut remote, offset as i64, reply, || async {
                if evidence(b).await?.as_ref() != Some(e) {
                    return Err(ProviderError::Unavailable.into());
                }
                Ok(())
            })
            .await?;
        if bytes.len() as u64 != (e.size.get() - offset).min(CHUNK) {
            return Ok(Outcome::ContentMismatch);
        }
        hash.update(&bytes);
        offset += bytes.len() as u64;
    }
    if Sha256Digest::from_bytes(hash.finalize().into()) != e.digest {
        return Ok(Outcome::ContentMismatch);
    }
    let last = super::rpc::call(b, async {
        tokio::time::timeout(RPC_TIMEOUT, transport.inspect(message)).await?
    })
    .await?;
    if check_document(&last, b, message, e.size, e.random_id, Some(e.locator)).is_err() {
        return Ok(Outcome::MetadataMismatch);
    }
    Ok(Outcome::ContentMatches)
}

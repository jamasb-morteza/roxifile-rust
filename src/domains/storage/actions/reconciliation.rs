//! Read-only, bounded inspection of catalog/provider evidence.
//! A database discrepancy is never a license to delete or republish bytes.
use crate::domains::telegram::{provider::UploadDestination, publication::MessageLocator};
use laravel::db;

const PAGE: usize = 100;

pub use crate::domains::storage::dto::audit::{AuditEntry, AuditPage};

/// One PostgreSQL statement gives a coherent evidence snapshot per page.
/// No locks, remote calls, filesystem reads, or mutations. All references,
/// including trashed and hidden entries, protect the object from deletion.
pub async fn audit(owner: i64, after: i64) -> laravel::Result<AuditPage> {
    inspect_page(owner, after, None).await
}

pub async fn audit_one(owner: i64, id: i64) -> laravel::Result<AuditEntry> {
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid transfer."));
    }
    inspect_page(owner, id - 1, Some(id))
        .await?
        .entries
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))
}

async fn inspect_page(owner: i64, after: i64, exact: Option<i64>) -> laravel::Result<AuditPage> {
    if owner <= 0 || after < 0 {
        return Err(laravel::abort_with(422, "Invalid owner or audit cursor."));
    }
    let limit = (PAGE + 1) as i64;
    let rows = db::query!("WITH page AS MATERIALIZED (
        SELECT * FROM upload_transfers WHERE user_id={owner} AND id>{after} AND (CAST({exact} AS bigint) IS NULL OR id={exact})
        ORDER BY id LIMIT {limit}
    )
    SELECT t.id,t.state AS transfer_state,t.file_identifier,t.destination_key,t.publication_key,t.telegram_message_id,
        o.id IS NOT NULL AS object_present,
        (EXISTS(SELECT 1 FROM files f WHERE f.object_id=t.id AND f.user_id=t.user_id) OR EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=t.id AND v.user_id=t.user_id)) AS referenced,
        COALESCE(t.state='completed' AND t.total_bytes=o.size_bytes
          AND t.ingress_bytes=o.size_bytes AND t.confirmed_bytes=o.size_bytes
          AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256
          AND t.destination_verified_at=o.verified_at,false) AS verification_matches,
        b.account_id,b.dc_id,b.destination AS binding_destination,b.destination_chat_id AS binding_destination_chat_id,
        COALESCE(s.state='authorized' AND s.kind IN ('personal','bot') AND (s.kind='personal' OR b.destination IN ('channel','group')) AND s.telegram_account_id=b.account_id
          AND s.verified_home_dc=b.dc_id,false) AS connection_available,
        r.state AS deletion_state,r.dispatched_locator,
        t.spool_key IS NOT NULL AS managed_spool,t.spool_state,
        CASE WHEN t.spool_key IS NOT NULL AND t.spool_state<>'cleaned' THEN t.total_bytes ELSE 0 END AS spool_reserved_bytes,
        COALESCE(c.total_bytes,0) AS cache_reserved_bytes,
        c.object_id IS NOT NULL AS cache_present,
        COALESCE(c.total_bytes<>o.size_bytes,false) AS cache_size_mismatch,
        COALESCE(c.removal_requested,false) AS cache_removal_requested
    FROM page t
    LEFT JOIN storage_objects o ON o.id=t.id AND o.user_id=t.user_id
    LEFT JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
    LEFT JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available
    LEFT JOIN storage_object_deletion_requests r ON r.object_id=t.id AND r.user_id=t.user_id
    LEFT JOIN download_cache c ON c.object_id=t.id AND c.user_id=t.user_id
    ORDER BY t.id").select().await?;
    let more = rows.len() > PAGE;
    let mut entries = Vec::with_capacity(rows.len().min(PAGE));
    for row in rows.into_iter().take(PAGE) {
        let transfer_state = row.try_get::<String>("transfer_state")?;
        let object_present = row.try_get::<bool>("object_present")?;
        let referenced = row.try_get::<bool>("referenced")?;
        let deletion_state = row.try_get::<Option<String>>("deletion_state")?;
        let account = row.try_get::<Option<i64>>("account_id")?;
        let dc = row.try_get::<Option<i32>>("dc_id")?;
        let binding_destination = row.try_get::<Option<String>>("binding_destination")?;
        let binding_destination_chat_id = row.try_get::<Option<i64>>("binding_destination_chat_id")?;
        let message = row.try_get::<Option<i32>>("telegram_message_id")?;
        let locator = row.try_get::<Option<String>>("file_identifier")?;
        let destination = row.try_get::<Option<String>>("destination_key")?;
        let publication = row.try_get::<Option<String>>("publication_key")?;
        let spool_state = row.try_get::<String>("spool_state")?;
        let managed_spool = row.try_get::<bool>("managed_spool")?;
        let cache_present = row.try_get::<bool>("cache_present")?;
        let connection_available = row.try_get::<bool>("connection_available")?;
        let mut findings = Vec::new();
        if transfer_state == "completed" && account.is_some() && !object_present {
            findings.push("completed_binding_without_object");
        }
        if object_present {
            if !row.try_get::<bool>("verification_matches")? {
                findings.push("verification_evidence_mismatch");
            }
            if account.is_none() {
                findings.push("missing_provider_binding");
            } else {
                if !valid_receipt(
                    account,
                    dc,
                    binding_destination.as_deref(),
                    binding_destination_chat_id,
                    message,
                    locator.as_deref(),
                    destination.as_deref(),
                    publication.as_deref(),
                ) {
                    findings.push("provider_receipt_mismatch");
                }
                if !managed_spool {
                    findings.push("missing_managed_spool_identity");
                }
            }
            if !referenced && deletion_state.is_none() {
                findings.push("unreferenced_without_deletion_intent");
            }
            if referenced && deletion_state.is_some() {
                findings.push("deletion_intent_with_live_reference");
            }
            if !connection_available && deletion_state.as_deref() != Some("reclaimed") {
                findings.push("connection_not_currently_authorized");
            }
        }
        if matches!(
            deletion_state.as_deref(),
            Some("needs_review" | "verified" | "reclaimed")
        ) && row.try_get::<Option<String>>("dispatched_locator")? != locator
        {
            findings.push("deletion_locator_mismatch");
        }
        if row.try_get::<bool>("cache_size_mismatch")? {
            findings.push("cache_size_mismatch");
        }
        if matches!(deletion_state.as_deref(), Some("verified" | "reclaimed")) {
            if spool_state == "retained" {
                findings.push("verified_deletion_spool_retained");
            }
            if cache_present && !row.try_get::<bool>("cache_removal_requested")? {
                findings.push("verified_deletion_cache_not_marked");
            }
        }
        if deletion_state.as_deref() == Some("reclaimed") && (spool_state != "cleaned" || cache_present) {
            findings.push("reclaimed_with_local_reservation");
        }
        entries.push(AuditEntry {
            transfer_id: row.try_get("id")?,
            transfer_state,
            object_present,
            referenced,
            deletion_state,
            connection_available,
            spool_reserved_bytes: row.try_get("spool_reserved_bytes")?,
            cache_reserved_bytes: row.try_get("cache_reserved_bytes")?,
            findings,
        });
    }
    let next_after = if more {
        entries.last().map(|entry| entry.transfer_id)
    } else {
        None
    };
    Ok(AuditPage { entries, next_after })
}

#[allow(clippy::too_many_arguments)]
fn valid_receipt(
    account: Option<i64>,
    dc: Option<i32>,
    binding_destination: Option<&str>,
    binding_destination_chat_id: Option<i64>,
    message: Option<i32>,
    locator: Option<&str>,
    destination: Option<&str>,
    publication: Option<&str>,
) -> bool {
    let (
        Some(account),
        Some(dc),
        Some(binding_destination),
        Some(message),
        Some(locator),
        Some(destination),
        Some(publication),
    ) = (
        account,
        dc,
        binding_destination,
        message,
        locator,
        destination,
        publication,
    )
    else {
        return false;
    };
    let Ok(target) = UploadDestination::from_db(binding_destination, binding_destination_chat_id) else {
        return false;
    };
    let Some(document) = locator
        .split(':')
        .nth(4)
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v != 0)
    else {
        return false;
    };
    let Some(random) = publication
        .strip_prefix("telegram:publication:")
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v != 0)
    else {
        return false;
    };
    account > 0
        && (1..=5).contains(&dc)
        && message > 0
        && destination == target.destination_key(account)
        && locator
            == (MessageLocator {
                destination: target,
                account_id: account,
                message_id: message,
                document_id: document,
                dc_id: dc,
            })
            .key()
        && publication == format!("telegram:publication:{random}")
}

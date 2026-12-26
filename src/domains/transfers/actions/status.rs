use super::super::dto::status::{DownloadStatus, TransferDriveOption, TransferStatus, UploadStatus};
use crate::{
    domains::catalog,
    models::{TelegramDestinationKind, TelegramSession, User},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::db;

fn metadata_value(metadata: &str, key: &str, encoded_len: usize) -> Option<String> {
    let encoded = metadata.split(',').find_map(|part| {
        let (candidate, value) = part.trim().split_once(' ')?;
        (candidate == key).then_some(value)
    })?;
    if encoded.len() != encoded_len {
        return None;
    }
    String::from_utf8(STANDARD.decode(encoded).ok()?).ok()
}

fn fingerprint(metadata: &str) -> Option<String> {
    let value = metadata_value(metadata, "roxifile-fingerprint", 88)?;
    (value.len() == 64 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then_some(value)
}
fn client_id(metadata: &str) -> Option<String> {
    let value = metadata_value(metadata, "roxifile-client-id", 48)?;
    (value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        }))
    .then_some(value)
}

pub(crate) async fn get_transfer_status(user: &User) -> laravel::Result<TransferStatus> {
    let owner = catalog::owner(user)?;
    let sessions = TelegramSession::query()
        .filter(
            TelegramSession::user_id.eq(user.id)
                & TelegramSession::authorized()
                & (TelegramSession::personal()
                    | (TelegramSession::bot()
                        & TelegramSession::destination_kind
                            .is_in([TelegramDestinationKind::Channel, TelegramDestinationKind::Group])
                        & TelegramSession::destination_chat_id.is_not_null()))
                & TelegramSession::invalid_session_at.is_null()
                & TelegramSession::authentication_required_at.is_null()
                & TelegramSession::dc_migration_required_at.is_null()
                & TelegramSession::verified_home_dc.is_not_null()
                & TelegramSession::protected_upload_mode.is_null(),
        )
        .doesnt_have(TelegramSession::managed_account)
        .order_by(TelegramSession::id.asc())
        .limit(100)
        .get()
        .await?;
    let connections = sessions.into_iter().map(|s| s.id.to_string()).collect::<Vec<_>>();
    let drive_rows = db::query!(
        "SELECT d.id, d.session_id, d.label, s.label AS account_label, d.destination_kind, d.destination_title, d.is_default,
                CASE WHEN d.confirmed_sender_id IS NOT NULL THEN d.destination_chat_id END AS recipient_id
         FROM telegram_drives d
         JOIN telegram_sessions s ON s.id = d.session_id AND s.user_id = d.user_id
         WHERE d.user_id = {owner}
           AND (d.confirmed_sender_id IS NULL OR d.confirmed_sender_id=s.telegram_account_id)
           AND s.state = 'authorized'
           AND (s.kind = 'personal' OR (s.kind = 'bot' AND d.destination_kind IN ('channel','group') AND d.destination_chat_id IS NOT NULL))
           AND s.invalid_session_at IS NULL
           AND s.authentication_required_at IS NULL
           AND s.dc_migration_required_at IS NULL
           AND s.verified_home_dc IS NOT NULL
           AND s.protected_upload_mode IS NULL
           AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id)
         ORDER BY d.is_default DESC, d.session_id ASC, d.id ASC
         LIMIT 200"
    )
    .select()
    .await?;
    let drives = drive_rows
        .into_iter()
        .map(|row| {
            Ok(TransferDriveOption {
                id: row.try_get::<i64>("id")?.to_string(),
                session_id: row.try_get::<i64>("session_id")?.to_string(),
                label: row.try_get("label")?,
                account_label: row.try_get("account_label")?,
                destination_kind: row.try_get("destination_kind")?,
                destination_title: row.try_get("destination_title")?,
                recipient_id: row.try_get::<Option<i64>>("recipient_id")?.map(|v| v.to_string()),
                is_default: row.try_get("is_default")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let rows = db::query!(
        "SELECT id,tus_id::text AS public_id,tus_metadata,protected_header IS NOT NULL AS protected,protected_metadata IS NOT NULL AS metadata_protected,state,total_bytes,ingress_bytes,confirmed_bytes,window_width,
        destination_verified_at IS NOT NULL AS verified,tus_terminated_at IS NOT NULL AS terminated,
        tus_expires_at<=clock_timestamp() AND (ingress_bytes<total_bytes OR protected_header IS NOT NULL) AS expired,
        CASE WHEN retry_at IS NOT NULL THEN GREATEST(0,CEIL(EXTRACT(EPOCH FROM (retry_at-statement_timestamp()))))::bigint END AS retry_seconds,
        CASE WHEN retry_at IS NOT NULL THEN GREATEST(0,CEIL(EXTRACT(EPOCH FROM (retry_at-statement_timestamp()))*1000))::bigint END AS retry_remaining_ms,
        (SELECT GREATEST(0,CEIL(EXTRACT(EPOCH FROM (s.flood_until-statement_timestamp()))*1000))::bigint
            FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available
            WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.flood_until IS NOT NULL) AS flood_remaining_ms,
        retry_class,target_directory_id,
        CASE WHEN state='paused' AND manual_retry_fence=fence AND retry_class IN ('network','proxy','temporary_provider','rate_limited')
            AND (ingress_bytes=total_bytes OR (ingress_bytes>0 AND ingress_bytes<total_bytes
                AND ingress_bytes%part_size=0 AND tus_expires_at>statement_timestamp()
                AND EXISTS(SELECT 1 FROM storage_provider_transfers c
                    WHERE c.telegram_upload_id=upload_transfers.id AND c.user_id=upload_transfers.user_id
                    AND c.status='in_progress' AND c.destination_kind='telegram'
                    AND (c.source_kind,c.operation) IN (('mesh','copy'),('telegram','migrate'))
                    AND c.bytes_total=upload_transfers.total_bytes
                    AND c.bytes_transferred=upload_transfers.ingress_bytes)))
            AND total_bytes>0 AND ingress_integrity='verified' AND spool_key IS NOT NULL AND provider_upload_id IS NOT NULL
            AND spool_state='retained' AND publication_key IS NULL AND lease_owner IS NULL AND ingress_lease_owner IS NULL
            AND tus_terminated_at IS NULL AND (retry_at IS NULL OR retry_at<=statement_timestamp())
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=upload_transfers.id AND p.generation=upload_transfers.generation AND p.acknowledged_at IS NULL AND p.retry_evidence IS NULL)
            AND EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available AND s.telegram_account_id=b.account_id AND s.verified_home_dc=b.dc_id
                WHERE EXISTS(SELECT 1 FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id)
                AND b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.state='authorized' AND s.kind IN ('personal','bot') AND (s.kind='personal' OR b.destination IN ('channel','group')) AND s.owner_token IS NULL
                AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
                AND (s.flood_until IS NULL OR s.flood_until<=statement_timestamp()))
            THEN fence::text END AS manual_retry_token,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.authentication_required_at IS NOT NULL) AS authentication_required,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.dc_migration_required_at IS NOT NULL) AS dc_migration_required,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND (s.invalid_session_at IS NOT NULL OR s.state='invalidated')) AS invalid_session,
        CASE WHEN state='transferring' AND lease_owner IS NOT NULL AND lease_expires_at>clock_timestamp() THEN
            (SELECT count(*) FROM upload_transfer_parts p WHERE p.transfer_id=upload_transfers.id
                AND p.generation=upload_transfers.generation AND p.claim_fence=upload_transfers.fence
                AND p.acknowledged_at IS NULL)
        ELSE 0 END AS active_part_claims,
        CASE WHEN concurrency_generation=generation AND concurrency_observed_at>statement_timestamp()-interval '60 seconds'
            AND state IN ('queued','transferring','retry_waiting') AND tus_terminated_at IS NULL
            AND (ingress_bytes=total_bytes OR tus_expires_at>statement_timestamp())
            AND ((lease_owner IS NULL AND (concurrency_fence=fence OR concurrency_fence=fence-1))
              OR (lease_owner IS NOT NULL AND lease_expires_at>statement_timestamp() AND concurrency_fence=fence))
            THEN concurrency_observation::text END AS concurrency_observation,
        GREATEST(0,FLOOR(EXTRACT(EPOCH FROM (statement_timestamp()-concurrency_observed_at))))::bigint AS concurrency_age_seconds
        FROM upload_transfers WHERE user_id={owner} AND tus_enabled
        ORDER BY (state IN ('completed','cancelled','failed')),id DESC LIMIT 101"
    )
    .select()
    .await?;
    let truncated = rows.len() > 100;
    let mut uploads = Vec::new();
    for row in rows.into_iter().take(100) {
        let id: i64 = row.try_get("id")?;
        let metadata: String = row.try_get("tus_metadata")?;
        let protected = row.try_get::<bool>("protected")?;
        let concurrency = row
            .try_get::<Option<String>>("concurrency_observation")?
            .and_then(|value| serde_json::from_str(&value).ok());
        let concurrency_age_seconds = if concurrency.is_some() {
            row.try_get::<Option<i64>>("concurrency_age_seconds")?
        } else {
            None
        };
        uploads.push(UploadStatus {
            id: row.try_get::<String>("public_id")?,
            name: if protected {
                format!("protected-upload-{id}.bin")
            } else {
                catalog::display_name(id, &metadata)
            },
            protected,
            metadata_protected: row.try_get::<bool>("metadata_protected")?,
            fingerprint: if protected { None } else { fingerprint(&metadata) },
            client_id: if protected { None } else { client_id(&metadata) },
            state: row.try_get::<String>("state")?,
            total_bytes: row.try_get::<i64>("total_bytes")?.to_string(),
            ingress_bytes: row.try_get::<i64>("ingress_bytes")?.to_string(),
            confirmed_bytes: row.try_get::<i64>("confirmed_bytes")?.to_string(),
            verified: row.try_get::<bool>("verified")?,
            terminated: row.try_get::<bool>("terminated")?,
            expired: row.try_get::<bool>("expired")?,
            configured_concurrency: row.try_get::<i32>("window_width")?,
            concurrency,
            concurrency_age_seconds,
            retry_seconds: row.try_get::<Option<i64>>("retry_seconds")?,
            retry_remaining_ms: row.try_get::<Option<i64>>("retry_remaining_ms")?,
            flood_remaining_ms: row.try_get::<Option<i64>>("flood_remaining_ms")?,
            retry_class: row.try_get::<Option<String>>("retry_class")?,
            manual_retry_token: row.try_get::<Option<String>>("manual_retry_token")?,
            authentication_required: row.try_get::<bool>("authentication_required")?,
            dc_migration_required: row.try_get::<bool>("dc_migration_required")?,
            invalid_session: row.try_get::<bool>("invalid_session")?,
            active_part_claims: row.try_get::<i64>("active_part_claims")?,
            directory: row
                .try_get::<Option<i64>>("target_directory_id")?
                .map(|id| id.to_string()),
        });
    }
    let rows = db::query!("SELECT c.object_id,c.total_bytes,c.confirmed_bytes,c.state,c.removal_requested,o.original_name,
        CASE WHEN c.retry_at IS NOT NULL THEN GREATEST(0,CEIL(EXTRACT(EPOCH FROM (c.retry_at-statement_timestamp()))))::bigint END AS retry_seconds,
        CASE WHEN c.retry_at IS NOT NULL THEN GREATEST(0,CEIL(EXTRACT(EPOCH FROM (c.retry_at-statement_timestamp()))*1000))::bigint END AS retry_remaining_ms,
        (SELECT GREATEST(0,CEIL(EXTRACT(EPOCH FROM (s.flood_until-statement_timestamp()))*1000))::bigint
            FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available
            WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND s.flood_until IS NOT NULL) AS flood_remaining_ms,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND s.authentication_required_at IS NOT NULL) AS authentication_required,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND s.dc_migration_required_at IS NOT NULL) AS dc_migration_required,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND (s.invalid_session_at IS NOT NULL OR s.state='invalidated')) AS invalid_session,
        (SELECT min(f.id) FROM files f WHERE f.object_id=c.object_id AND f.user_id=c.user_id AND f.deleted_at IS NULL) AS file_id,
        CASE WHEN c.concurrency_fence=c.fence AND c.concurrency_observed_at>statement_timestamp()-interval '60 seconds'
            AND c.state IN ('queued','ready') AND NOT c.removal_requested
            THEN c.concurrency_observation::text END AS concurrency_observation,
        GREATEST(0,FLOOR(EXTRACT(EPOCH FROM (statement_timestamp()-c.concurrency_observed_at))))::bigint AS concurrency_age_seconds
        FROM download_cache c JOIN storage_objects o ON o.id=c.object_id AND o.user_id=c.user_id
        WHERE c.user_id={owner} AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=c.object_id AND r.user_id=c.user_id)
        ORDER BY (c.state IN ('ready','failed')),c.updated_at DESC,c.object_id DESC LIMIT 101").select().await?;
    let downloads_truncated = rows.len() > 100;
    let mut downloads = Vec::new();
    for row in rows.into_iter().take(100) {
        let state: String = row.try_get("state")?;
        let concurrency = row
            .try_get::<Option<String>>("concurrency_observation")?
            .and_then(|value| serde_json::from_str(&value).ok());
        let concurrency_age_seconds = if concurrency.is_some() {
            row.try_get::<Option<i64>>("concurrency_age_seconds")?
        } else {
            None
        };
        downloads.push(DownloadStatus {
            concurrency,
            concurrency_age_seconds,
            object_id: row.try_get::<i64>("object_id")?.to_string(),
            file_id: row.try_get::<Option<i64>>("file_id")?.map(|id| id.to_string()),
            name: row.try_get::<String>("original_name")?,
            total_bytes: row.try_get::<i64>("total_bytes")?.to_string(),
            confirmed_bytes: row.try_get::<i64>("confirmed_bytes")?.to_string(),
            retry_seconds: row.try_get::<Option<i64>>("retry_seconds")?,
            retry_remaining_ms: row.try_get::<Option<i64>>("retry_remaining_ms")?,
            flood_remaining_ms: row.try_get::<Option<i64>>("flood_remaining_ms")?,
            authentication_required: row.try_get::<bool>("authentication_required")?,
            dc_migration_required: row.try_get::<bool>("dc_migration_required")?,
            invalid_session: row.try_get::<bool>("invalid_session")?,
            state: if row.try_get::<bool>("removal_requested")? {
                "removing".to_owned()
            } else {
                state
            },
        });
    }
    let managed_drives = crate::domains::telegram::actions::managed_uploads::available_drives(owner).await?;
    Ok(TransferStatus {
        owner: owner.to_string(),
        managed_drive: managed_drives.first().cloned(),
        managed_drives,
        connections,
        drives,
        uploads,
        downloads,
        truncated: truncated || downloads_truncated,
    })
}

use crate::{models::User, support::catalog};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{db, prelude::*};
use serde_json::json;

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

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let owner = catalog::owner(&user)?;
    let sessions = db::query!("SELECT id FROM telegram_sessions WHERE user_id={owner} AND kind='personal' AND state='authorized' AND invalid_session_at IS NULL AND authentication_required_at IS NULL AND dc_migration_required_at IS NULL AND verified_home_dc IS NOT NULL ORDER BY id LIMIT 100").select().await?;
    let connections = sessions
        .into_iter()
        .map(|row| row.try_get::<i64>("id").map(|id| id.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let rows = db::query!(
        "SELECT id,tus_id::text AS public_id,tus_metadata,state,total_bytes,ingress_bytes,confirmed_bytes,window_width,
        destination_verified_at IS NOT NULL AS verified,tus_terminated_at IS NOT NULL AS terminated,
        tus_expires_at<=clock_timestamp() AND ingress_bytes<total_bytes AS expired,
        CASE WHEN retry_at IS NOT NULL THEN GREATEST(0,CEIL(EXTRACT(EPOCH FROM (retry_at-clock_timestamp()))))::bigint END AS retry_seconds,
        retry_class,target_directory_id,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.authentication_required_at IS NOT NULL) AS authentication_required,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND s.dc_migration_required_at IS NOT NULL) AS dc_migration_required,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id WHERE b.transfer_id=upload_transfers.id AND b.user_id=upload_transfers.user_id AND (s.invalid_session_at IS NOT NULL OR s.state='invalidated')) AS invalid_session,
        CASE WHEN state='transferring' AND lease_owner IS NOT NULL AND lease_expires_at>clock_timestamp() THEN
            (SELECT count(*) FROM upload_transfer_parts p WHERE p.transfer_id=upload_transfers.id
                AND p.generation=upload_transfers.generation AND p.claim_fence=upload_transfers.fence
                AND p.acknowledged_at IS NULL)
        ELSE 0 END AS active_part_claims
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
        uploads.push(json!({
            "id":row.try_get::<String>("public_id")?,
            "name":catalog::display_name(id,&metadata),
            "fingerprint":fingerprint(&metadata),
            "client_id":client_id(&metadata),
            "state":row.try_get::<String>("state")?,
            "total_bytes":row.try_get::<i64>("total_bytes")?.to_string(),
            "ingress_bytes":row.try_get::<i64>("ingress_bytes")?.to_string(),
            "confirmed_bytes":row.try_get::<i64>("confirmed_bytes")?.to_string(),
            "verified":row.try_get::<bool>("verified")?,
            "terminated":row.try_get::<bool>("terminated")?,
            "expired":row.try_get::<bool>("expired")?,
            "configured_concurrency":row.try_get::<i32>("window_width")?,
            "retry_seconds":row.try_get::<Option<i64>>("retry_seconds")?,
            "retry_class":row.try_get::<Option<String>>("retry_class")?,
            "authentication_required":row.try_get::<bool>("authentication_required")?,
            "dc_migration_required":row.try_get::<bool>("dc_migration_required")?,
            "invalid_session":row.try_get::<bool>("invalid_session")?,
            "active_part_claims":row.try_get::<i64>("active_part_claims")?,
            "directory":row.try_get::<Option<i64>>("target_directory_id")?.map(|id|id.to_string())
        }));
    }
    let rows = db::query!("SELECT c.object_id,c.total_bytes,c.confirmed_bytes,c.state,c.removal_requested,o.original_name,
        CASE WHEN c.retry_at IS NOT NULL THEN GREATEST(0,CEIL(EXTRACT(EPOCH FROM (c.retry_at-clock_timestamp()))))::bigint END AS retry_seconds,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND s.authentication_required_at IS NOT NULL) AS authentication_required,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND s.dc_migration_required_at IS NOT NULL) AS dc_migration_required,
        EXISTS(SELECT 1 FROM telegram_upload_bindings b JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.user_id WHERE b.transfer_id=c.object_id AND b.user_id=c.user_id AND (s.invalid_session_at IS NOT NULL OR s.state='invalidated')) AS invalid_session,
        (SELECT min(f.id) FROM files f WHERE f.object_id=c.object_id AND f.user_id=c.user_id AND f.deleted_at IS NULL) AS file_id
        FROM download_cache c JOIN storage_objects o ON o.id=c.object_id AND o.user_id=c.user_id
        WHERE c.user_id={owner} AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=c.object_id AND r.user_id=c.user_id)
        ORDER BY (c.state IN ('ready','failed')),c.updated_at DESC,c.object_id DESC LIMIT 101").select().await?;
    let downloads_truncated = rows.len() > 100;
    let mut downloads = Vec::new();
    for row in rows.into_iter().take(100) {
        let state: String = row.try_get("state")?;
        downloads.push(json!({
            "object_id":row.try_get::<i64>("object_id")?.to_string(),
            "file_id":row.try_get::<Option<i64>>("file_id")?.map(|id|id.to_string()),
            "name":row.try_get::<String>("original_name")?,
            "total_bytes":row.try_get::<i64>("total_bytes")?.to_string(),
            "confirmed_bytes":row.try_get::<i64>("confirmed_bytes")?.to_string(),
            "retry_seconds":row.try_get::<Option<i64>>("retry_seconds")?,
            "authentication_required":row.try_get::<bool>("authentication_required")?,
            "dc_migration_required":row.try_get::<bool>("dc_migration_required")?,
            "invalid_session":row.try_get::<bool>("invalid_session")?,
            "state":if row.try_get::<bool>("removal_requested")? {"removing"} else {state.as_str()}
        }));
    }
    Ok(Response::new(serde_json::to_string(&json!({
        "owner":owner.to_string(),"connections":connections,"uploads":uploads,"downloads":downloads,
        "truncated":truncated || downloads_truncated
    }))?)
    .with_header("Content-Type", "application/json")
    .with_header("Cache-Control", "private, no-store"))
}

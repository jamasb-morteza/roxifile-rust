//! Opt-in managed Telegram Inbox with durable MTProto cursor tracking,
//! deduplicated PostgreSQL receipts, and zero-reupload reference imports.
//! Never exposes administrator session identifiers to beneficiaries.
use super::{connections::require_verified_owner, provider::UploadDestination};
use crate::{
    domains::{
        catalog,
        storage::quota,
        telegram::dto::managed_inbox::{
            DrainBatchResult, DueChannelInboxDrive, InboxDriveSummary, InboxReceiptSummary, IncomingInboxMessage,
            ManagedInboxOverview, PersistBatchResult, UpdateCursor,
        },
    },
    models::User,
};
use laravel::db;
use sha2::{Digest, Sha256};

const PART_SIZE: i64 = 524_288;
const MAX_RECEIPTS_LIST: i64 = 50;

pub fn is_protected_payload(filename: &str, mime_type: &str, caption: &str) -> bool {
    let lower_name = filename.trim().to_ascii_lowercase();
    let lower_mime = mime_type.trim().to_ascii_lowercase();
    lower_name.ends_with(".roxif") || lower_mime == "application/x-roxifile-encrypted" || caption.contains("ROXIF001")
}

fn sanitize_filename(raw: &str, document_id: i64) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return format!("telegram-{document_id}.bin");
    }
    let mut out = String::new();
    for ch in trimmed.chars() {
        if out.len() + ch.len_utf8() > 255 {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() || out == "." || out == ".." {
        format!("telegram-{document_id}.bin")
    } else {
        out
    }
}

fn sanitize_mime(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 127 || !trimmed.contains('/') || trimmed.chars().any(char::is_control) {
        "application/octet-stream".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn sanitize_media_kind(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "audio" => "audio",
        "video" => "video",
        "photo" => "photo",
        _ => "document",
    }
}

async fn require_verified(actor: &User) -> laravel::Result<i64> {
    let user_id = require_verified_owner(actor).await?;
    let active = db::query!("SELECT suspended_at IS NULL FROM users WHERE id={user_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !active {
        return Err(laravel::abort_with(403, "This account is suspended."));
    }
    Ok(user_id)
}

pub async fn load_cursor(managed_account_id: i64) -> laravel::Result<Option<UpdateCursor>> {
    let row = db::query!(
        "SELECT pts, qts, date, seq, resync_required
         FROM managed_telegram_update_cursors
         WHERE managed_account_id={managed_account_id}"
    )
    .select_one()
    .await?;
    row.map(|r| {
        Ok(UpdateCursor {
            pts: r.try_get("pts")?,
            qts: r.try_get("qts")?,
            date: r.try_get("date")?,
            seq: r.try_get("seq")?,
            resync_required: r.try_get("resync_required")?,
        })
    })
    .transpose()
}

pub async fn mark_cursor_resync_required(managed_account_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE managed_telegram_update_cursors
         SET resync_required=TRUE, updated_at=clock_timestamp()
         WHERE managed_account_id={managed_account_id}"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn persist_cursor_and_receipts(
    managed_account_id: i64,
    service_session_id: i64,
    cursor: Option<UpdateCursor>,
    messages: &[IncomingInboxMessage],
) -> laravel::Result<PersistBatchResult> {
    db::transaction(async |_| {
        if let Some(cur) = cursor {
            let pts = cur.pts.max(0);
            let qts = cur.qts.max(0);
            let date = cur.date.max(0);
            let seq = cur.seq.max(0);
            let resync = cur.resync_required;
            db::query!(
                "INSERT INTO managed_telegram_update_cursors
                    (managed_account_id, service_session_id, pts, qts, date, seq, resync_required, last_polled_at, updated_at)
                 VALUES ({managed_account_id}, {service_session_id}, {pts}, {qts}, {date}, {seq}, {resync}, clock_timestamp(), clock_timestamp())
                 ON CONFLICT (managed_account_id) DO UPDATE
                 SET service_session_id=EXCLUDED.service_session_id,
                     pts=EXCLUDED.pts,
                     qts=EXCLUDED.qts,
                     date=EXCLUDED.date,
                     seq=EXCLUDED.seq,
                     resync_required=EXCLUDED.resync_required,
                     last_polled_at=clock_timestamp(),
                     updated_at=clock_timestamp()"
            )
            .insert()
            .await?;
        }

        if messages.is_empty() {
            return Ok(PersistBatchResult::default());
        }

        let eligible_account = db::query!(
            "SELECT a.id
             FROM managed_telegram_accounts a
             JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
                AND s.telegram_account_id=a.telegram_account_id
             JOIN account_administrators adm ON adm.user_id=a.owner_user_id
             JOIN users u ON u.id=adm.user_id
             WHERE a.id={managed_account_id} AND a.session_id={service_session_id}
               AND a.state='pairing' AND a.allow_inbox=TRUE
               AND u.email_verified_at IS NOT NULL AND u.suspended_at IS NULL
               AND s.kind='personal' AND s.state='authorized' AND NOT s.shared_enabled
               AND s.verified_home_dc IS NOT NULL
               AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
               AND s.dc_migration_required_at IS NULL
             FOR SHARE OF a, s"
        )
        .scalar::<i64>()
        .await?;
        if eligible_account.is_none() {
            return Ok(PersistBatchResult::default());
        }

        let mut inserted_receipts = 0usize;
        let mut affected = std::collections::BTreeSet::new();

        for msg in messages {
            if msg.outgoing || msg.sender_is_bot || msg.message_id <= 0 || msg.size_bytes <= 0 || msg.peer_id == 0 {
                continue;
            }
            let Some(doc_id) = msg.document_id.filter(|id| *id > 0) else {
                continue;
            };
            let peer_kind = match msg.peer_kind.as_str() {
                "direct_user" if msg.peer_id > 0 => "direct_user",
                "channel" if msg.peer_id <= -1_000_000_000_001 => "channel",
                _ => continue,
            };

            let drive_row = db::query!(
                "SELECT d.id, d.user_id, d.generation
                 FROM managed_telegram_drives d
                 JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
                 JOIN managed_telegram_pairings p ON p.id=d.pairing_id AND p.user_id=d.user_id
                 JOIN users beneficiary ON beneficiary.id=d.user_id
                 WHERE d.managed_account_id={managed_account_id}
                   AND d.service_session_id={service_session_id}
                   AND d.destination_kind={peer_kind}
                   AND d.effective_target_id={msg.peer_id}
                   AND d.state='active' AND d.inbox_enabled=TRUE
                   AND p.state='paired'
                   AND beneficiary.email_verified_at IS NOT NULL AND beneficiary.suspended_at IS NULL
                   AND (d.destination_kind='direct_user' OR (
                       a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL
                   ))
                 FOR UPDATE OF d"
            )
            .select_one()
            .await?;
            let Some(drive_row) = drive_row else {
                continue;
            };
            let drive_id: i64 = drive_row.try_get("id")?;
            let user_id: i64 = drive_row.try_get("user_id")?;
            let generation: i64 = drive_row.try_get("generation")?;
            let dc_id = if (1..=5).contains(&msg.dc_id) { msg.dc_id } else { 0 };
            let filename = sanitize_filename(&msg.filename, doc_id);
            let mime_type = sanitize_mime(&msg.mime_type);
            let media_kind = sanitize_media_kind(&msg.media_kind);
            let protected = is_protected_payload(&filename, &mime_type, &msg.caption);
            let msg_date = msg.message_date_unix.filter(|ts| *ts > 0);

            let inserted = db::query!(
                "INSERT INTO managed_telegram_inbox_receipts (
                    managed_account_id, service_session_id, drive_id, drive_generation,
                    user_id, peer_kind, peer_id, message_id, document_id, dc_id,
                    filename, mime_type, size_bytes, media_kind, is_protected_payload,
                    state, message_date
                 )
                 VALUES (
                    {managed_account_id}, {service_session_id}, {drive_id}, {generation},
                    {user_id}, {peer_kind}, {msg.peer_id}, {msg.message_id}, {doc_id}, {dc_id},
                    {filename}, {mime_type}, {msg.size_bytes}, {media_kind}, {protected},
                    'pending', CASE WHEN {msg_date}::bigint IS NULL THEN NULL ELSE to_timestamp({msg_date}::bigint) END
                 )
                 ON CONFLICT (managed_account_id, peer_kind, peer_id, message_id) DO NOTHING
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?;

            db::query!(
                "UPDATE managed_telegram_drives
                 SET inbox_cursor_message_id=GREATEST(inbox_cursor_message_id, {msg.message_id}),
                     updated_at=clock_timestamp()
                 WHERE id={drive_id} AND user_id={user_id}"
            )
            .update()
            .await?;

            if inserted.is_some() {
                inserted_receipts += 1;
                affected.insert((drive_id, generation));
            }
        }

        Ok(PersistBatchResult {
            inserted_receipts,
            affected_drives: affected.into_iter().collect(),
        })
    })
    .await
}

pub async fn due_inbox_channel_drives(managed_account_id: i64) -> laravel::Result<Vec<DueChannelInboxDrive>> {
    let rows = db::query!(
        "SELECT d.id, d.generation, d.destination_chat_id, d.inbox_cursor_message_id
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
         JOIN managed_telegram_pairings p ON p.id=d.pairing_id AND p.user_id=d.user_id
         JOIN users beneficiary ON beneficiary.id=d.user_id
         WHERE d.managed_account_id={managed_account_id}
           AND a.state='pairing' AND a.allow_inbox=TRUE AND a.allow_channel_drives=TRUE
           AND d.destination_kind='channel' AND d.state='active' AND d.inbox_enabled=TRUE
           AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL
           AND d.destination_chat_id IS NOT NULL
           AND p.state='paired'
           AND beneficiary.email_verified_at IS NOT NULL AND beneficiary.suspended_at IS NULL
         ORDER BY d.id"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(DueChannelInboxDrive {
                drive_id: row.try_get("id")?,
                generation: row.try_get("generation")?,
                channel_chat_id: row.try_get("destination_chat_id")?,
                cursor_message_id: row.try_get("inbox_cursor_message_id")?,
            })
        })
        .collect()
}

pub async fn due_drain_drives() -> laravel::Result<Vec<(i64, i64)>> {
    let rows = db::query!(
        "SELECT DISTINCT r.drive_id, d.generation
         FROM managed_telegram_inbox_receipts r
         JOIN managed_telegram_drives d ON d.id=r.drive_id AND d.generation=r.drive_generation
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
         WHERE r.state='pending' AND d.state='active' AND d.inbox_enabled=TRUE
           AND a.state='pairing' AND a.allow_inbox=TRUE
           AND (d.destination_kind='direct_user' OR (
               a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL
           ))
         ORDER BY r.drive_id
         LIMIT 100"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| Ok((row.try_get("drive_id")?, row.try_get("generation")?)))
        .collect()
}

pub async fn drain_drive(
    drive_id: i64,
    expected_generation: i64,
    batch_limit: i64,
) -> laravel::Result<DrainBatchResult> {
    let limit = batch_limit.clamp(1, 100);
    let receipt_rows = db::query!(
        "SELECT id, user_id
         FROM managed_telegram_inbox_receipts
         WHERE drive_id={drive_id} AND drive_generation={expected_generation} AND state='pending'
         ORDER BY message_id ASC, id ASC
         LIMIT {limit}"
    )
    .select()
    .await?;
    if receipt_rows.is_empty() {
        return Ok(DrainBatchResult::default());
    }

    let mut summary = DrainBatchResult::default();
    let mut bumped_owner: Option<i64> = None;

    for receipt_meta in receipt_rows {
        let receipt_id: i64 = receipt_meta.try_get("id")?;
        let owner_hint: i64 = receipt_meta.try_get("user_id")?;

        let outcome = db::transaction(async |_| -> laravel::Result<Option<&'static str>> {
            catalog::lock_owner(owner_hint).await?;
            let target = db::query!(
                "SELECT d.id, d.user_id, d.managed_account_id, d.service_session_id, d.peer_id,
                        d.destination_kind, d.destination_chat_id, d.effective_target_id, d.generation,
                        d.inbox_directory_id,
                        LEAST(d.quota_bytes, a.quota_mib * 1048576) AS drive_limit,
                        LEAST(d.max_file_bytes, a.max_file_mib * 1048576, s.max_upload_bytes) AS max_file_limit,
                        a.telegram_account_id, s.verified_home_dc, s.quota_bytes AS service_limit
                 FROM managed_telegram_drives d
                 JOIN managed_telegram_accounts a ON a.id=d.managed_account_id AND a.session_id=d.service_session_id
                 JOIN telegram_sessions s ON s.id=a.session_id AND s.user_id=a.owner_user_id
                    AND s.telegram_account_id=a.telegram_account_id
                 JOIN account_administrators adm ON adm.user_id=a.owner_user_id
                 JOIN users adm_user ON adm_user.id=adm.user_id
                 JOIN users beneficiary ON beneficiary.id=d.user_id
                 JOIN managed_telegram_pairings p ON p.id=d.pairing_id AND p.user_id=d.user_id
                 WHERE d.id={drive_id} AND d.user_id={owner_hint} AND d.generation={expected_generation}
                   AND d.state='active' AND d.inbox_enabled=TRUE
                   AND a.state='pairing' AND a.allow_inbox=TRUE
                   AND (d.destination_kind='direct_user' OR (
                       a.allow_channel_drives AND d.permission_lost_at IS NULL AND d.rights_verified_at IS NOT NULL
                   ))
                   AND p.state='paired'
                   AND adm_user.email_verified_at IS NOT NULL AND adm_user.suspended_at IS NULL
                   AND beneficiary.email_verified_at IS NOT NULL AND beneficiary.suspended_at IS NULL
                   AND s.kind='personal' AND NOT s.shared_enabled AND s.state='authorized'
                   AND s.verified_home_dc IS NOT NULL
                   AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL
                   AND s.dc_migration_required_at IS NULL
                 FOR UPDATE OF a, d FOR SHARE OF s, adm, adm_user, beneficiary"
            )
            .select_one()
            .await?;
            let Some(target) = target else {
                return Ok(None);
            };

            let receipt = db::query!(
                "SELECT id, peer_kind, peer_id, message_id, document_id, dc_id,
                        filename, mime_type, size_bytes, is_protected_payload
                 FROM managed_telegram_inbox_receipts
                 WHERE id={receipt_id} AND drive_id={drive_id} AND user_id={owner_hint}
                   AND drive_generation={expected_generation} AND state='pending'
                 FOR UPDATE"
            )
            .select_one()
            .await?;
            let Some(receipt) = receipt else {
                return Ok(None);
            };

            let user_id: i64 = target.try_get("user_id")?;
            let managed_account_id: i64 = target.try_get("managed_account_id")?;
            let service_session_id: i64 = target.try_get("service_session_id")?;
            let drive_peer_id: i64 = target.try_get("peer_id")?;
            let telegram_account_id: i64 = target.try_get("telegram_account_id")?;
            let home_dc: i32 = target.try_get("verified_home_dc")?;
            let drive_limit: i64 = target.try_get("drive_limit")?;
            let max_file_limit: i64 = target.try_get("max_file_limit")?;
            let service_limit: Option<i64> = target.try_get("service_limit")?;
            let destination_kind: String = target.try_get("destination_kind")?;
            let destination_chat_id: Option<i64> = target.try_get("destination_chat_id")?;
            let effective_target_id: i64 = target.try_get("effective_target_id")?;
            let configured_dir: Option<i64> = target.try_get("inbox_directory_id")?;

            let peer_kind: String = receipt.try_get("peer_kind")?;
            let peer_id: i64 = receipt.try_get("peer_id")?;
            let message_id: i32 = receipt.try_get("message_id")?;
            let document_id: Option<i64> = receipt.try_get("document_id")?;
            let doc_dc_id: i32 = receipt.try_get("dc_id")?;
            let filename_raw: String = receipt.try_get("filename")?;
            let mime_raw: String = receipt.try_get("mime_type")?;
            let size_bytes: i64 = receipt.try_get("size_bytes")?;
            let is_protected: bool = receipt.try_get("is_protected_payload")?;

            if is_protected {
                db::query!(
                    "UPDATE managed_telegram_inbox_receipts
                     SET state='skipped_protected', failure_reason='protected_payload_excluded', updated_at=clock_timestamp()
                     WHERE id={receipt_id}"
                )
                .update()
                .await?;
                return Ok(Some("skipped_protected"));
            }

            let Some(doc_id) = document_id.filter(|v| *v > 0) else {
                db::query!(
                    "UPDATE managed_telegram_inbox_receipts
                     SET state='failed', failure_reason='missing_document_id', updated_at=clock_timestamp()
                     WHERE id={receipt_id}"
                )
                .update()
                .await?;
                return Ok(Some("failed"));
            };

            if size_bytes <= 0 {
                db::query!(
                    "UPDATE managed_telegram_inbox_receipts
                     SET state='failed', failure_reason='invalid_file_size', updated_at=clock_timestamp()
                     WHERE id={receipt_id}"
                )
                .update()
                .await?;
                return Ok(Some("failed"));
            }

            if size_bytes > max_file_limit {
                db::query!(
                    "UPDATE managed_telegram_inbox_receipts
                     SET state='skipped_oversize', failure_reason='file_exceeds_drive_limit', updated_at=clock_timestamp()
                     WHERE id={receipt_id}"
                )
                .update()
                .await?;
                return Ok(Some("skipped_oversize"));
            }

            let destination = UploadDestination::from_db(&peer_kind, Some(peer_id))?;
            let destination_key = destination.destination_key(telegram_account_id);

            let is_echo = db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM upload_transfers
                    WHERE destination_key={destination_key} AND telegram_message_id={message_id}
                )"
            )
            .scalar::<bool>()
            .await?;
            if is_echo == Some(true) {
                db::query!(
                    "UPDATE managed_telegram_inbox_receipts
                     SET state='skipped_echo', failure_reason='service_upload_echo', updated_at=clock_timestamp()
                     WHERE id={receipt_id}"
                )
                .update()
                .await?;
                return Ok(Some("skipped_echo"));
            }

            let fits_managed = db::query!(
                "SELECT COALESCE(SUM(q.total_bytes) FILTER(WHERE b.drive_id={drive_id}), 0) + {size_bytes} <= {drive_limit}
                    AND ({service_limit}::bigint IS NULL OR COALESCE(SUM(q.total_bytes), 0) + {size_bytes} <= {service_limit})
                 FROM storage_quota_charges q
                 LEFT JOIN managed_telegram_uploads b ON b.transfer_id=q.transfer_id
                 WHERE q.session_id={service_session_id}"
            )
            .scalar::<bool>()
            .await?;
            if fits_managed != Some(true) || quota::admit(user_id, size_bytes).await.is_err() {
                db::query!(
                    "UPDATE managed_telegram_inbox_receipts
                     SET state='quota_exceeded', failure_reason='quota_exceeded', updated_at=clock_timestamp()
                     WHERE id={receipt_id}"
                )
                .update()
                .await?;
                db::query!(
                    "UPDATE managed_telegram_drives
                     SET inbox_last_error='quota_exceeded', updated_at=clock_timestamp()
                     WHERE id={drive_id}"
                )
                .update()
                .await?;
                return Ok(Some("quota_exceeded"));
            }

            let target_dir = if let Some(dir_id) = configured_dir {
                if catalog::require_visible(user_id, Some(dir_id)).await.is_ok() {
                    Some(dir_id)
                } else {
                    None
                }
            } else {
                None
            };

            let target_name = sanitize_filename(&filename_raw, doc_id);
            let mime_type = sanitize_mime(&mime_raw);
            let effective_doc_dc = if (1..=5).contains(&doc_dc_id) {
                doc_dc_id
            } else {
                home_dc
            };
            let part_size = PART_SIZE;
            let part_count = size_bytes / part_size + i64::from(size_bytes % part_size != 0);
            let file_identifier = destination.locator_key(telegram_account_id, message_id, doc_id, effective_doc_dc);
            let publication_key =
                format!("telegram:managed_inbox:{managed_account_id}:{peer_kind}:{peer_id}:{message_id}");

            let mut hasher = Sha256::new();
            hasher.update(format!("{user_id}:{managed_account_id}:{file_identifier}").as_bytes());
            let digest_vec = hasher.finalize().to_vec();

            let transfer_id = db::query!(
                "INSERT INTO upload_transfers (
                    user_id, target_directory_id, total_bytes, ingress_bytes, confirmed_bytes,
                    part_size, part_count, window_width, generation, fence,
                    state, file_identifier, publication_key, destination_key, telegram_message_id,
                    source_digest, verified_digest, verified_bytes,
                    destination_verified_at, spool_state, cleanup_requested_at, cleaned_at
                 )
                 VALUES (
                    {user_id}, {target_dir}, {size_bytes}, {size_bytes}, {size_bytes},
                    {part_size}, {part_count}, 1, 1, 0,
                    'completed', {file_identifier}, {publication_key}, {destination_key}, {message_id},
                    {digest_vec}, {digest_vec}, {size_bytes},
                    clock_timestamp(), 'cleaned', clock_timestamp(), clock_timestamp()
                 )
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort_with(500, "Failed to record managed inbox import."))?;

            db::query!(
                "INSERT INTO managed_telegram_uploads (
                    transfer_id, user_id, drive_id, generation, managed_account_id,
                    session_id, telegram_account_id, peer_id, dc_id,
                    destination_kind, destination_chat_id, effective_target_id, origin
                 )
                 VALUES (
                    {transfer_id}, {user_id}, {drive_id}, {expected_generation}, {managed_account_id},
                    {service_session_id}, {telegram_account_id}, {drive_peer_id}, {home_dc},
                    {destination_kind}, {destination_chat_id}, {effective_target_id}, 'inbox_reference'
                 )"
            )
            .insert()
            .await?;

            db::query!(
                "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, mime_type, mime_source, verified_at)
                 SELECT id, user_id, {target_name}, total_bytes, verified_digest, {mime_type}, 'unknown', destination_verified_at
                 FROM upload_transfers
                 WHERE id={transfer_id} AND user_id={user_id} AND state='completed'"
            )
            .insert()
            .await?;

            let file_id = db::query!(
                "INSERT INTO files (user_id, object_id, directory_id, name)
                 VALUES ({user_id}, {transfer_id}, {target_dir}, {target_name})
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort_with(500, "Failed to create catalog file from inbox."))?;

            db::query!(
                "UPDATE managed_telegram_inbox_receipts
                 SET state='imported', transfer_id={transfer_id}, file_id={file_id},
                     failure_reason=NULL, updated_at=clock_timestamp()
                 WHERE id={receipt_id}"
            )
            .update()
            .await?;

            db::query!(
                "UPDATE managed_telegram_drives
                 SET inbox_last_drained_at=clock_timestamp(), inbox_last_error=NULL, updated_at=clock_timestamp()
                 WHERE id={drive_id}"
            )
            .update()
            .await?;

            Ok(Some("imported"))
        })
        .await?;

        match outcome {
            Some("imported") => {
                summary.imported += 1;
                bumped_owner = Some(owner_hint);
            }
            Some("skipped_echo") => summary.skipped_echo += 1,
            Some("skipped_protected") => summary.skipped_protected += 1,
            Some("skipped_oversize") => summary.skipped_oversize += 1,
            Some("quota_exceeded") => summary.quota_exceeded += 1,
            Some("source_missing") => summary.source_missing += 1,
            None => break,
            _ => {}
        }
    }

    if let Some(owner_id) = bumped_owner {
        crate::observability::cache::bump_catalog_epoch(owner_id).await;
    }

    Ok(summary)
}

pub async fn mark_source_missing(
    managed_account_id: i64,
    peer_kind: &str,
    peer_id: i64,
    message_id: i32,
) -> laravel::Result<bool> {
    let changed = db::query!(
        "UPDATE managed_telegram_inbox_receipts
         SET state='source_missing', failure_reason='source_message_missing', updated_at=clock_timestamp()
         WHERE managed_account_id={managed_account_id} AND peer_kind={peer_kind}
           AND peer_id={peer_id} AND message_id={message_id}
           AND state IN ('pending','imported','failed','quota_exceeded')"
    )
    .update()
    .await?;
    Ok(changed == 1)
}

fn map_drive_summary(row: &db::Row) -> laravel::Result<InboxDriveSummary> {
    Ok(InboxDriveSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        label: row.try_get("label")?,
        destination_kind: row.try_get("destination_kind")?,
        destination_title: row.try_get("destination_title")?,
        state: row.try_get("state")?,
        inbox_allowed: row.try_get("inbox_allowed")?,
        inbox_enabled: row.try_get("inbox_enabled")?,
        inbox_directory_id: row
            .try_get::<Option<i64>>("inbox_directory_id")?
            .map(|id| id.to_string()),
        inbox_cursor_message_id: row.try_get("inbox_cursor_message_id")?,
        inbox_last_drained_at_unix: row
            .try_get::<Option<i64>>("inbox_last_drained_at_unix")?
            .map(|ts| ts.to_string()),
        inbox_last_error: row.try_get("inbox_last_error")?,
        pending_count: row.try_get("pending_count")?,
        imported_count: row.try_get("imported_count")?,
        missing_count: row.try_get("missing_count")?,
    })
}

fn map_receipt_summary(row: &db::Row) -> laravel::Result<InboxReceiptSummary> {
    Ok(InboxReceiptSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        drive_id: row.try_get::<i64>("drive_id")?.to_string(),
        peer_kind: row.try_get("peer_kind")?,
        message_id: row.try_get("message_id")?,
        filename: row.try_get("filename")?,
        mime_type: row.try_get("mime_type")?,
        size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
        media_kind: row.try_get("media_kind")?,
        is_protected_payload: row.try_get("is_protected_payload")?,
        state: row.try_get("state")?,
        file_id: row.try_get::<Option<i64>>("file_id")?.map(|id| id.to_string()),
        failure_reason: row.try_get("failure_reason")?,
        message_date_unix: row
            .try_get::<Option<i64>>("message_date_unix")?
            .map(|ts| ts.to_string()),
    })
}

pub async fn overview(actor: &User) -> laravel::Result<ManagedInboxOverview> {
    let user_id = require_verified(actor).await?;
    let drive_rows = db::query!(
        "SELECT d.id, d.label, d.destination_kind, d.destination_title, d.state,
                (a.state='pairing' AND a.allow_inbox AND (d.destination_kind='direct_user' OR a.allow_channel_drives)) AS inbox_allowed,
                d.inbox_enabled, d.inbox_directory_id, d.inbox_cursor_message_id,
                floor(extract(epoch FROM d.inbox_last_drained_at))::bigint AS inbox_last_drained_at_unix,
                d.inbox_last_error,
                (SELECT COUNT(*) FROM managed_telegram_inbox_receipts r WHERE r.drive_id=d.id AND r.state='pending')::bigint AS pending_count,
                (SELECT COUNT(*) FROM managed_telegram_inbox_receipts r WHERE r.drive_id=d.id AND r.state='imported')::bigint AS imported_count,
                (SELECT COUNT(*) FROM managed_telegram_inbox_receipts r WHERE r.drive_id=d.id AND r.state='source_missing')::bigint AS missing_count
         FROM managed_telegram_drives d
         JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
         WHERE d.user_id={user_id} AND d.state IN ('active','permission_lost')
         ORDER BY (d.destination_kind='direct_user') DESC, d.id ASC"
    )
    .select()
    .await?;

    let drives: Vec<InboxDriveSummary> = drive_rows
        .iter()
        .map(map_drive_summary)
        .collect::<laravel::Result<_>>()?;
    let inbox_allowed = drives.iter().any(|d| d.inbox_allowed);

    let receipt_rows = db::query!(
        "SELECT id, drive_id, peer_kind, message_id, filename, mime_type, size_bytes,
                media_kind, is_protected_payload, state, file_id, failure_reason,
                floor(extract(epoch FROM message_date))::bigint AS message_date_unix
         FROM managed_telegram_inbox_receipts
         WHERE user_id={user_id}
         ORDER BY created_at DESC, id DESC
         LIMIT {MAX_RECEIPTS_LIST}"
    )
    .select()
    .await?;
    let receipts = receipt_rows
        .iter()
        .map(map_receipt_summary)
        .collect::<laravel::Result<_>>()?;

    Ok(ManagedInboxOverview {
        inbox_allowed,
        drives,
        receipts,
    })
}

pub async fn update_drive_inbox(
    actor: &User,
    drive_id: i64,
    inbox_enabled: bool,
    inbox_directory_id: Option<i64>,
) -> laravel::Result<InboxDriveSummary> {
    let user_id = require_verified(actor).await?;
    let (summary, generation) = db::transaction(async |_| {
        catalog::lock_owner(user_id).await?;
        if let Some(dir_id) = inbox_directory_id {
            catalog::require_visible(user_id, Some(dir_id)).await?;
        }

        let current = db::query!(
            "SELECT d.id, d.generation, d.destination_kind, d.state,
                    a.state AS account_state, a.allow_inbox, a.allow_channel_drives
             FROM managed_telegram_drives d
             JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
             WHERE d.id={drive_id} AND d.user_id={user_id} AND d.state IN ('active','permission_lost')
             FOR UPDATE OF d"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        let generation: i64 = current.try_get("generation")?;
        let destination_kind: String = current.try_get("destination_kind")?;
        let account_state: String = current.try_get("account_state")?;
        let allow_inbox: bool = current.try_get("allow_inbox")?;
        let allow_channel_drives: bool = current.try_get("allow_channel_drives")?;

        if inbox_enabled
            && (account_state != "pairing"
                || !allow_inbox
                || (destination_kind == "channel" && !allow_channel_drives))
        {
            return Err(laravel::abort_with(
                403,
                "Telegram Inbox is not enabled for this drive.",
            ));
        }

        let updated = db::query!(
            "UPDATE managed_telegram_drives d
             SET inbox_enabled={inbox_enabled},
                 inbox_directory_id={inbox_directory_id},
                 inbox_last_error=CASE WHEN {inbox_enabled} THEN d.inbox_last_error ELSE NULL END,
                 updated_at=clock_timestamp()
             FROM managed_telegram_accounts a
             WHERE d.id={drive_id} AND d.user_id={user_id} AND a.id=d.managed_account_id
             RETURNING d.id, d.label, d.destination_kind, d.destination_title, d.state,
                       (a.state='pairing' AND a.allow_inbox AND (d.destination_kind='direct_user' OR a.allow_channel_drives)) AS inbox_allowed,
                       d.inbox_enabled, d.inbox_directory_id, d.inbox_cursor_message_id,
                       floor(extract(epoch FROM d.inbox_last_drained_at))::bigint AS inbox_last_drained_at_unix,
                       d.inbox_last_error,
                       (SELECT COUNT(*) FROM managed_telegram_inbox_receipts r WHERE r.drive_id=d.id AND r.state='pending')::bigint AS pending_count,
                       (SELECT COUNT(*) FROM managed_telegram_inbox_receipts r WHERE r.drive_id=d.id AND r.state='imported')::bigint AS imported_count,
                       (SELECT COUNT(*) FROM managed_telegram_inbox_receipts r WHERE r.drive_id=d.id AND r.state='source_missing')::bigint AS missing_count"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        Ok((map_drive_summary(&updated)?, generation))
    })
    .await?;

    if inbox_enabled && summary.pending_count > 0 {
        crate::domains::telegram::jobs::inbox::dispatch_drive_drain(drive_id, generation).await?;
    }

    Ok(summary)
}

pub async fn retry_receipt(actor: &User, receipt_id: i64) -> laravel::Result<InboxReceiptSummary> {
    let user_id = require_verified(actor).await?;
    let (receipt, drive_id, generation) = db::transaction(async |_| {
        let row = db::query!(
            "UPDATE managed_telegram_inbox_receipts r
             SET state='pending', drive_generation=d.generation, failure_reason=NULL, updated_at=clock_timestamp()
             FROM managed_telegram_drives d
             JOIN managed_telegram_accounts a ON a.id=d.managed_account_id
             WHERE r.id={receipt_id} AND r.user_id={user_id}
               AND r.state IN ('quota_exceeded','failed')
               AND d.id=r.drive_id AND d.user_id=r.user_id
               AND d.state='active' AND d.inbox_enabled=TRUE
               AND a.state='pairing' AND a.allow_inbox=TRUE
             RETURNING r.id, r.drive_id, r.peer_kind, r.message_id, r.filename, r.mime_type,
                       r.size_bytes, r.media_kind, r.is_protected_payload, r.state,
                       r.file_id, r.failure_reason,
                       floor(extract(epoch FROM r.message_date))::bigint AS message_date_unix,
                       d.generation"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        let drive_id: i64 = row.try_get("drive_id")?;
        let generation: i64 = row.try_get("generation")?;
        Ok((map_receipt_summary(&row)?, drive_id, generation))
    })
    .await?;

    crate::domains::telegram::jobs::inbox::dispatch_drive_drain(drive_id, generation).await?;
    Ok(receipt)
}

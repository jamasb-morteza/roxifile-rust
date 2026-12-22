use crate::domains::{
    catalog, identity,
    telegram::{
        actions::{connection_details, connections::require_verified_owner, events},
        dto::connection_details::{
            ConsolidationPreview, ConsolidationResult, ConsolidationSessionRef, ConsolidationTransferCounts,
            TransferDependenciesDto,
        },
    },
};
use crate::models::User;
use laravel::db;
use serde_json::json;

struct SessionSnapshot {
    id: i64,
    kind: String,
    label: String,
    state: String,
    account_id: Option<i64>,
    home_dc: Option<i32>,
    in_use: bool,
    shared_enabled: bool,
    ready: bool,
}

impl SessionSnapshot {
    fn to_ref(&self) -> ConsolidationSessionRef {
        ConsolidationSessionRef {
            id: self.id.to_string(),
            label: self.label.clone(),
            state: self.state.clone(),
            home_dc: self.home_dc,
        }
    }
}

fn map_snapshot(row: &laravel::db::Row) -> laravel::Result<SessionSnapshot> {
    let state: String = row.try_get("state")?;
    let invalid: bool = row.try_get("invalid")?;
    let auth_req: bool = row.try_get("auth_req")?;
    let migrating: bool = row.try_get("migrating")?;
    let home_dc: Option<i32> = row.try_get("verified_home_dc")?;
    Ok(SessionSnapshot {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        label: row.try_get("label")?,
        ready: state == "authorized" && !invalid && !auth_req && !migrating && home_dc.is_some(),
        state: if invalid && state != "invalidated" {
            "invalid_session".to_owned()
        } else {
            state
        },
        account_id: row.try_get("telegram_account_id")?,
        home_dc,
        in_use: row.try_get("in_use")?,
        shared_enabled: row.try_get("shared_enabled")?,
    })
}

async fn load_pair(
    owner: i64,
    source_id: i64,
    target_id: i64,
    lock: bool,
) -> laravel::Result<(SessionSnapshot, SessionSnapshot)> {
    let rows = if lock {
        db::query!(
            "SELECT id, kind, label, state, telegram_account_id, verified_home_dc,
                    (owner_token IS NOT NULL) AS in_use, shared_enabled,
                    (invalid_session_at IS NOT NULL) AS invalid,
                    (authentication_required_at IS NOT NULL) AS auth_req,
                    (dc_migration_required_at IS NOT NULL) AS migrating
             FROM telegram_sessions
             WHERE user_id = {owner} AND id IN ({source_id}, {target_id})
             ORDER BY id ASC
             FOR UPDATE"
        )
        .select()
        .await?
    } else {
        db::query!(
            "SELECT id, kind, label, state, telegram_account_id, verified_home_dc,
                    (owner_token IS NOT NULL) AS in_use, shared_enabled,
                    (invalid_session_at IS NOT NULL) AS invalid,
                    (authentication_required_at IS NOT NULL) AS auth_req,
                    (dc_migration_required_at IS NOT NULL) AS migrating
             FROM telegram_sessions
             WHERE user_id = {owner} AND id IN ({source_id}, {target_id})
             ORDER BY id ASC"
        )
        .select()
        .await?
    };

    let mut source = None;
    let mut target = None;
    for row in &rows {
        let snap = map_snapshot(row)?;
        if snap.id == source_id {
            source = Some(snap);
        } else if snap.id == target_id {
            target = Some(snap);
        }
    }
    match (source, target) {
        (Some(s), Some(t)) => Ok((s, t)),
        _ => Err(laravel::abort(404)),
    }
}

async fn evaluate_consolidation(
    owner: i64,
    source: &SessionSnapshot,
    target: &SessionSnapshot,
) -> laravel::Result<(Vec<String>, ConsolidationTransferCounts, i64)> {
    let source_id = source.id;
    let target_id = target.id;
    let mut blockers = Vec::new();

    if source.kind != "personal" || target.kind != "personal" {
        blockers.push("different_kind".to_owned());
    }
    let shared_account = match (source.account_id, target.account_id) {
        (Some(a), Some(b)) if a == b => Some(a),
        _ => {
            blockers.push("missing_or_mismatched_account_id".to_owned());
            None
        }
    };
    if !target.ready {
        blockers.push("target_not_authorized".to_owned());
    }
    if source.in_use {
        blockers.push("source_in_use".to_owned());
    }

    let deps = connection_details::load_dependencies(owner, source_id).await?;
    if deps.is_managed_service || deps.is_system_messaging {
        blockers.push("source_managed_or_system".to_owned());
    }
    if deps.active_uploads_count > 0 {
        blockers.push("source_has_active_uploads".to_owned());
    }
    if source.shared_enabled || deps.active_grants_count > 0 || deps.pending_invites_count > 0 {
        blockers.push("source_has_active_sharing".to_owned());
    }

    if let Some(target_dc) = target.home_dc {
        let dc_mismatch = db::query!(
            "SELECT EXISTS(
                SELECT 1 FROM telegram_upload_bindings
                WHERE user_id={owner} AND session_id={source_id} AND dc_id <> {target_dc}
            )"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if dc_mismatch {
            blockers.push("upload_binding_dc_mismatch".to_owned());
        }
    }

    let target_vault = db::query!(
        "SELECT EXISTS(SELECT 1 FROM protection_vault_envelopes WHERE user_id={owner} AND connection_id={target_id})"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if deps.vault_envelopes_count > 0 && target_vault {
        blockers.push("vault_envelope_conflict".to_owned());
    }

    if let Some(acct) = shared_account {
        let wrong_acct = db::query!(
            "SELECT EXISTS(
                SELECT 1 FROM telegram_upload_bindings
                WHERE user_id={owner} AND session_id={source_id} AND account_id <> {acct}
            )"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if wrong_acct {
            blockers.push("missing_or_mismatched_account_id".to_owned());
        }
    }

    let merged_drives = db::query!(
        "SELECT count(*)::bigint
         FROM telegram_drives src
         WHERE src.user_id = {owner} AND src.session_id = {source_id}
           AND EXISTS (
               SELECT 1 FROM telegram_drives dst
               WHERE dst.user_id = {owner} AND dst.session_id = {target_id}
                 AND (
                     (src.destination_kind = 'saved_messages' AND dst.destination_kind = 'saved_messages')
                     OR (src.destination_chat_id IS NOT NULL AND dst.destination_kind = src.destination_kind AND dst.destination_chat_id = src.destination_chat_id)
                     OR (src.confirmed_sender_id IS NOT NULL AND dst.confirmed_sender_id IS NOT NULL AND dst.destination_chat_id = src.destination_chat_id)
                 )
           )"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let deduplicated_documents = db::query!(
        "SELECT count(*)::bigint
         FROM telegram_chat_documents src
         JOIN telegram_chat_documents dst
           ON dst.user_id = src.user_id
          AND dst.session_id = {target_id}
          AND dst.peer_kind = src.peer_kind
          AND dst.external_chat_id = src.external_chat_id
          AND dst.message_id = src.message_id
         WHERE src.user_id = {owner} AND src.session_id = {source_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let counts = ConsolidationTransferCounts {
        drives: (deps.drives_count - merged_drives).max(0),
        merged_drives,
        upload_bindings: deps.uploaded_files_count,
        indexed_documents: (deps.indexed_documents_count - deduplicated_documents).max(0),
        deduplicated_documents,
        media_chats: deps.media_chats_count,
        storage_preferences: i64::from(deps.is_default_provider_preference),
        backup_policies: deps.backup_policies_count,
        pool_memberships: deps.pool_memberships_count,
        vault_envelopes: deps.vault_envelopes_count,
    };

    Ok((blockers, counts, deps.recovery_receipts_count))
}

fn blocker_message(code: &str) -> &'static str {
    match code {
        "different_kind" => "Both connections must be personal Telegram connections.",
        "missing_or_mismatched_account_id" => "Both connections must belong to the same verified Telegram account ID.",
        "target_not_authorized" => "The destination connection must be authorized and healthy before consolidating.",
        "source_in_use" => "The source connection is currently in use. Release its lock or wait before transferring.",
        "source_managed_or_system" => "Managed service or system messaging connections cannot be consolidated.",
        "source_has_active_uploads" => "Wait for active uploads on the source connection to finish first.",
        "upload_binding_dc_mismatch" => {
            "Uploaded files on the source connection belong to a different Telegram data center than the destination."
        }
        "source_has_active_sharing" => {
            "Disable sharing and revoke active grants or pending invites on the source connection first."
        }
        "vault_envelope_conflict" => "Both connections already have encrypted vault envelopes.",
        _ => "This connection cannot be consolidated right now.",
    }
}

pub async fn preview_consolidation(
    actor: &User,
    source_id: i64,
    target_id: i64,
) -> laravel::Result<ConsolidationPreview> {
    let owner = require_verified_owner(actor).await?;
    if source_id <= 0 || target_id <= 0 || source_id == target_id {
        return Err(laravel::abort_with(422, "Choose two distinct Telegram connections."));
    }
    let (source, target) = load_pair(owner, source_id, target_id, false).await?;
    let (blockers, will_transfer, remaining_recovery_receipts) =
        evaluate_consolidation(owner, &source, &target).await?;
    let shared_account_id = match (source.account_id, target.account_id) {
        (Some(a), Some(b)) if a == b => Some(a.to_string()),
        _ => None,
    };

    Ok(ConsolidationPreview {
        eligible: blockers.is_empty(),
        blockers,
        source: source.to_ref(),
        target: target.to_ref(),
        shared_account_id,
        will_transfer,
        remaining_recovery_receipts,
    })
}

pub async fn transfer_dependencies(
    actor: &User,
    source_id: i64,
    dto: TransferDependenciesDto,
) -> laravel::Result<ConsolidationResult> {
    let owner = require_verified_owner(actor).await?;
    if !dto.confirm {
        return Err(laravel::abort_with(
            422,
            "Explicit owner confirmation is required to transfer dependencies.",
        ));
    }
    let target_id = dto.target_session_id;
    let expected_account_id = dto.expected_account_id;
    if source_id <= 0 || target_id <= 0 || expected_account_id <= 0 || source_id == target_id {
        return Err(laravel::abort_with(
            422,
            "Invalid source connection, destination connection, or Telegram account ID.",
        ));
    }

    let (transferred, remaining_recovery_receipts, source_safe_delete) = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let (source, target) = load_pair(owner, source_id, target_id, true).await?;
        let (blockers, _preview_counts, remaining_receipts) = evaluate_consolidation(owner, &source, &target).await?;
        if let Some(first_blocker) = blockers.first() {
            return Err(laravel::abort_with(409, blocker_message(first_blocker)));
        }
        if source.account_id != Some(expected_account_id) || target.account_id != Some(expected_account_id) {
            return Err(laravel::abort_with(
                409,
                "The confirmed Telegram account ID does not match both connections.",
            ));
        }

        let src_drives = db::query!(
            "SELECT id, destination_kind, destination_chat_id, confirmed_sender_id
             FROM telegram_drives
             WHERE user_id={owner} AND session_id={source_id}
             ORDER BY id ASC
             FOR UPDATE"
        )
        .select()
        .await?;
        let mut drives_moved = 0_i64;
        let mut drives_merged = 0_i64;
        for drow in src_drives {
            let src_drive_id: i64 = drow.try_get("id")?;
            let dest_kind: String = drow.try_get("destination_kind")?;
            let dest_chat_id: Option<i64> = drow.try_get("destination_chat_id")?;
            let confirmed_sender_id: Option<i64> = drow.try_get("confirmed_sender_id")?;
            let matching_dst = if dest_kind == "saved_messages" {
                db::query!(
                    "SELECT id FROM telegram_drives
                     WHERE user_id={owner} AND session_id={target_id} AND destination_kind='saved_messages'
                     LIMIT 1 FOR UPDATE"
                )
                .scalar::<i64>()
                .await?
            } else if confirmed_sender_id.is_some() {
                db::query!(
                    "SELECT id FROM telegram_drives
                     WHERE user_id={owner} AND session_id={target_id}
                       AND confirmed_sender_id IS NOT NULL AND destination_chat_id={dest_chat_id}
                     LIMIT 1 FOR UPDATE"
                )
                .scalar::<i64>()
                .await?
            } else {
                db::query!(
                    "SELECT id FROM telegram_drives
                     WHERE user_id={owner} AND session_id={target_id}
                       AND destination_kind={dest_kind} AND destination_chat_id={dest_chat_id}
                     LIMIT 1 FOR UPDATE"
                )
                .scalar::<i64>()
                .await?
            };

            if let Some(dst_drive_id) = matching_dst {
                db::query!(
                    "UPDATE telegram_upload_bindings
                     SET drive_id={dst_drive_id}
                     WHERE user_id={owner} AND drive_id={src_drive_id}"
                )
                .update()
                .await?;
                db::query!("DELETE FROM telegram_drives WHERE user_id={owner} AND id={src_drive_id}")
                    .delete()
                    .await?;
                drives_merged += 1;
            } else {
                db::query!(
                    "UPDATE telegram_drives
                     SET session_id={target_id}, is_default=FALSE, updated_at=clock_timestamp()
                     WHERE user_id={owner} AND id={src_drive_id}"
                )
                .update()
                .await?;
                drives_moved += 1;
            }
        }

        let upload_bindings = i64::try_from(
            db::query!(
                "UPDATE telegram_upload_bindings
                 SET session_id={target_id}
                 WHERE user_id={owner} AND session_id={source_id} AND account_id={expected_account_id}"
            )
            .update()
            .await?,
        )?;

        let overlaps = db::query!(
            "SELECT src.id AS src_id, dst.id AS dst_id, src.imported_file_id AS src_imported
             FROM telegram_chat_documents src
             JOIN telegram_chat_documents dst
               ON dst.user_id = src.user_id
              AND dst.session_id = {target_id}
              AND dst.peer_kind = src.peer_kind
              AND dst.external_chat_id = src.external_chat_id
              AND dst.message_id = src.message_id
             WHERE src.user_id = {owner} AND src.session_id = {source_id}
             FOR UPDATE OF src, dst"
        )
        .select()
        .await?;

        let mut deduped_docs = 0_i64;
        for row in overlaps {
            let src_doc_id: i64 = row.try_get("src_id")?;
            let dst_doc_id: i64 = row.try_get("dst_id")?;
            let src_imported: Option<i64> = row.try_get("src_imported")?;
            db::query!(
                "UPDATE media_tracks
                 SET telegram_document_id={dst_doc_id}
                 WHERE user_id={owner} AND telegram_document_id={src_doc_id}"
            )
            .update()
            .await?;
            if let Some(imported_id) = src_imported {
                db::query!(
                    "UPDATE telegram_chat_documents
                     SET imported_file_id=COALESCE(imported_file_id, {imported_id}),
                         updated_at=clock_timestamp()
                     WHERE user_id={owner} AND id={dst_doc_id}"
                )
                .update()
                .await?;
            }
            db::query!("DELETE FROM telegram_chat_documents WHERE user_id={owner} AND id={src_doc_id}")
                .delete()
                .await?;
            deduped_docs += 1;
        }

        let moved_docs = i64::try_from(
            db::query!(
                "UPDATE telegram_chat_documents
                 SET session_id={target_id}, updated_at=clock_timestamp()
                 WHERE user_id={owner} AND session_id={source_id}"
            )
            .update()
            .await?,
        )?;

        let media_chats = i64::try_from(
            db::query!(
                "UPDATE media_chats
                 SET session_id={target_id}, updated_at=clock_timestamp()
                 WHERE user_id={owner} AND session_id={source_id}"
            )
            .update()
            .await?,
        )?;

        let storage_preferences = i64::try_from(
            db::query!(
                "UPDATE storage_provider_preferences
                 SET default_telegram_session_id={target_id}, updated_at=clock_timestamp()
                 WHERE user_id={owner} AND default_telegram_session_id={source_id}"
            )
            .update()
            .await?,
        )?;

        let backup_policies = i64::try_from(
            db::query!(
                "UPDATE mesh_mobile_backup_policies
                 SET destination_telegram_session_id={target_id}, updated_at=clock_timestamp()
                 WHERE user_id={owner} AND destination_telegram_session_id={source_id}"
            )
            .update()
            .await?,
        )?;

        db::query!(
            "DELETE FROM storage_pool_members src
             WHERE src.user_id={owner} AND src.telegram_session_id={source_id}
               AND EXISTS (
                   SELECT 1 FROM storage_pool_members dst
                   WHERE dst.pool_id=src.pool_id AND dst.user_id={owner} AND dst.telegram_session_id={target_id}
               )"
        )
        .delete()
        .await?;
        let pool_memberships = i64::try_from(
            db::query!(
                "UPDATE storage_pool_members
                 SET telegram_session_id={target_id}
                 WHERE user_id={owner} AND telegram_session_id={source_id}"
            )
            .update()
            .await?,
        )?;

        let vault_envelopes = i64::try_from(
            db::query!(
                "UPDATE protection_vault_envelopes
                 SET connection_id={target_id}, updated_at=clock_timestamp()
                 WHERE user_id={owner} AND connection_id={source_id}"
            )
            .update()
            .await?,
        )?;

        let transferred = ConsolidationTransferCounts {
            drives: drives_moved,
            merged_drives: drives_merged,
            upload_bindings,
            indexed_documents: moved_docs,
            deduplicated_documents: deduped_docs,
            media_chats,
            storage_preferences,
            backup_policies,
            pool_memberships,
            vault_envelopes,
        };

        let meta = json!({
            "source_session_id": source_id,
            "target_session_id": target_id,
            "account_id": expected_account_id,
            "drives": drives_moved,
            "merged_drives": drives_merged,
            "upload_bindings": upload_bindings,
            "indexed_documents": moved_docs,
            "deduplicated_documents": deduped_docs,
            "media_chats": media_chats,
        });
        events::record(
            owner,
            source_id,
            "dependencies_transferred_out",
            "info",
            Some("consolidated"),
            &format!("Transferred account data to connection #{target_id}."),
            meta.clone(),
        )
        .await;
        events::record(
            owner,
            target_id,
            "dependencies_transferred_in",
            "info",
            Some("consolidated"),
            &format!("Received account data from connection #{source_id}."),
            meta.clone(),
        )
        .await;
        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_connection_dependencies_transferred",
            "Transferred Telegram connection dependencies to active sibling connection",
            meta,
        )
        .await?;

        let post_deps = connection_details::load_dependencies(owner, source_id).await?;
        let source_safe_delete = connection_details::evaluate_safe_delete(&source.state, source.in_use, &post_deps);

        Ok((transferred, remaining_receipts, source_safe_delete))
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;

    Ok(ConsolidationResult {
        source_session_id: source_id.to_string(),
        target_session_id: target_id.to_string(),
        shared_account_id: expected_account_id.to_string(),
        transferred,
        remaining_recovery_receipts,
        source_safe_delete,
    })
}

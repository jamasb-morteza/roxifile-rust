#[cfg(feature = "grammers-client")]
use super::super::services::session_broker::{self, Command};
use super::super::{
    dto::discovery::{
        DialogListPage, DiscoveredMessage, DiscoveryConnection, ImportTelegramDocumentInput,
        ImportTelegramDocumentResult, IndexTelegramDocumentInput, IndexedTelegramDocument, ListDialogsQuery,
        ListIndexedDocumentsQuery, ListMessagesQuery, MessageHistoryPage, RawDocumentLocator, RefreshReferenceResult,
        StreamRangeOutput,
    },
    services::discovery::{
        DiscoveryError, LiveDiscoveryBackend, ScannedMessagesPage, TelegramDiscoveryBackend,
        read_chunk_with_reference_recovery,
    },
};
use crate::domains::{catalog, identity, transfers::services::range::range};
use crate::models::User;
use laravel::db;
use sha2::{Digest, Sha256};

const PART_SIZE: i64 = 512 * 1024;
const STREAM_CHUNK: i64 = 512 * 1024;
const MAX_PARTIAL_WINDOW: u64 = 2 * 1024 * 1024;
const MAX_FULL_STREAM_BYTES: u64 = 32 * 1024 * 1024;

fn validate_peer_kind(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "user" | "chat" | "channel" | "saved_messages") {
        return Err(laravel::abort_with(422, "Invalid Telegram peer kind."));
    }
    Ok(normalized)
}

fn validate_media_kind(raw: &str) -> laravel::Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "document" | "audio" | "video" | "photo") {
        return Err(laravel::abort_with(422, "Invalid Telegram media kind."));
    }
    Ok(normalized)
}

fn sanitize_catalog_filename(raw: &str, doc_id: i64) -> String {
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
    let base = cleaned.trim();
    if base.is_empty() || base == "." || base == ".." {
        return format!("telegram-{doc_id}.bin");
    }
    let mut out = String::new();
    for ch in base.chars() {
        if out.len() + ch.len_utf8() > 255 {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() || out == "." || out == ".." {
        format!("telegram-{doc_id}.bin")
    } else {
        out
    }
}

fn sanitize_mime_type(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 127 || !trimmed.contains('/') || trimmed.chars().any(char::is_control) {
        "application/octet-stream".to_string()
    } else {
        trimmed.to_string()
    }
}

fn map_indexed_document(row: &laravel::db::Row) -> laravel::Result<IndexedTelegramDocument> {
    let doc_id: i64 = row.try_get("document_id")?;
    Ok(IndexedTelegramDocument {
        id: row.try_get::<i64>("id")?.to_string(),
        session_id: row.try_get::<i64>("session_id")?.to_string(),
        peer_kind: row.try_get("peer_kind")?,
        external_chat_id: row.try_get("external_chat_id")?,
        chat_title: row.try_get("chat_title")?,
        message_id: row.try_get("message_id")?,
        document_id: doc_id.to_string(),
        dc_id: row.try_get("dc_id")?,
        filename: row.try_get("filename")?,
        mime_type: row.try_get("mime_type")?,
        size_bytes: row.try_get("size_bytes")?,
        media_kind: row.try_get("media_kind")?,
        title: row.try_get("title")?,
        artist: row.try_get("artist")?,
        album: row.try_get("album")?,
        duration_seconds: row.try_get("duration_seconds")?,
        width: row.try_get("width")?,
        height: row.try_get("height")?,
        caption: row.try_get("caption")?,
        has_file_reference: row.try_get("has_file_reference")?,
        file_reference_refreshed_at_unix: row.try_get("file_reference_refreshed_at_unix")?,
        message_date_unix: row.try_get("message_date_unix")?,
        imported_file_id: row.try_get::<Option<i64>>("imported_file_id")?.map(|v| v.to_string()),
    })
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn broker_actor(owner: i64) -> laravel::Result<User> {
    if db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE id={owner} AND suspended_at IS NULL)")
        .scalar::<bool>()
        .await?
        != Some(true)
    {
        return Err(laravel::abort(403));
    }
    User::find_or_fail(u64::try_from(owner)?).await
}

pub async fn list_discovery_connections(user: &User) -> laravel::Result<Vec<DiscoveryConnection>> {
    let owner = identity::owner(user)?;
    db::query!(
        "SELECT s.id, s.label, s.telegram_account_id, s.is_default
         FROM telegram_sessions s
         WHERE s.user_id={owner} AND s.kind='personal' AND s.state='authorized'
           AND s.telegram_account_id IS NOT NULL AND s.invalid_session_at IS NULL
           AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id)
         ORDER BY s.is_default DESC, s.id DESC"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok(DiscoveryConnection {
            id: row.try_get::<i64>("id")?.to_string(),
            account_id: row.try_get::<i64>("telegram_account_id")?.to_string(),
            label: row.try_get("label")?,
            is_default: row.try_get("is_default")?,
        })
    })
    .collect()
}

pub(crate) async fn ensure_authorized_session(owner: i64, session_id: i64) -> laravel::Result<()> {
    authorized_session_in_use(owner, session_id).await.map(|_| ())
}

async fn authorized_session_in_use(owner: i64, session_id: i64) -> laravel::Result<bool> {
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram connection identifier."));
    }
    let row = db::query!(
        "SELECT owner_token IS NOT NULL AS in_use,
        CASE WHEN invalid_session_at IS NOT NULL OR authentication_required_at IS NOT NULL THEN 'authentication'
        WHEN state='pending' AND kind='personal' AND telegram_account_id IS NOT NULL
            AND verified_home_dc IS NULL AND encrypted_snapshot IS NOT NULL
            AND dc_migration_required_at IS NOT NULL AND migration_target_dc BETWEEN 1 AND 5
            AND (flood_until IS NULL OR flood_until<=clock_timestamp()) THEN 'pending'
        WHEN dc_migration_required_at IS NOT NULL THEN 'migration'
        ELSE state END AS state FROM telegram_sessions WHERE id = {session_id} AND user_id = {owner}
        AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id={session_id})"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let state: String = row.try_get("state")?;
    if state != "authorized" {
        let message = match state.as_str() {
            "migration" => "Telegram data center change requires review.",
            "authentication" => "Telegram authentication requires attention.",
            _ => "Authorize this Telegram connection before browsing chats, syncing media or playing tracks.",
        };
        let error = laravel::abort_with(409, message)
            .with_header("Cache-Control", "private, no-store")
            .with_header("X-Roxi-Telegram-Connection", session_id.to_string());
        return Err(match state.as_str() {
            "pending" | "invalidated" => error
                .with_header("X-Roxi-Telegram-Sign-In", session_id.to_string())
                .with_header("X-Roxi-Telegram-State", "sign-in"),
            "authentication" => error.with_header("X-Roxi-Telegram-State", "authentication"),
            "migration" => error.with_header("X-Roxi-Telegram-State", "migration"),
            _ => error,
        });
    }
    row.try_get("in_use")
}

async fn ensure_owned_session_exists(owner: i64, session_id: i64) -> laravel::Result<()> {
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram connection identifier."));
    }
    let exists =
        db::query!("SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE id = {session_id} AND user_id = {owner} AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id={session_id}))")
            .scalar::<bool>()
            .await?;
    if exists != Some(true) {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub async fn index_documents(
    user: &User,
    session_id: i64,
    items: Vec<IndexTelegramDocumentInput>,
) -> laravel::Result<Vec<IndexedTelegramDocument>> {
    let owner = identity::owner(user)?;
    ensure_owned_session_exists(owner, session_id).await?;
    if items.len() > 250 {
        return Err(laravel::abort_with(
            422,
            "Too many Telegram documents to index in one batch.",
        ));
    }

    index_documents_for_owner(owner, session_id, items).await
}

async fn index_documents_for_owner(
    owner: i64,
    session_id: i64,
    items: Vec<IndexTelegramDocumentInput>,
) -> laravel::Result<Vec<IndexedTelegramDocument>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let mut indexed = Vec::with_capacity(items.len());
        for item in items {
            let peer_kind = validate_peer_kind(&item.peer_kind)?;
            let external_chat_id = item.external_chat_id.trim();
            if external_chat_id.is_empty() || external_chat_id.chars().count() > 128 {
                return Err(laravel::abort_with(422, "Invalid external chat identifier."));
            }
            if item.message_id <= 0 || item.document_id <= 0 || item.size_bytes < 0 {
                return Err(laravel::abort_with(422, "Invalid Telegram document locator."));
            }
            if !(0..=5).contains(&item.dc_id) {
                return Err(laravel::abort_with(422, "Invalid Telegram DC identifier."));
            }
            let chat_title: String = item.chat_title.trim().chars().take(255).collect();
            let filename = sanitize_catalog_filename(&item.filename, item.document_id);
            let mime_type = sanitize_mime_type(&item.mime_type);
            let media_kind = validate_media_kind(&item.media_kind)?;
            let title: String = item.title.trim().chars().take(255).collect();
            let artist: String = item.artist.trim().chars().take(255).collect();
            let album: String = item.album.trim().chars().take(255).collect();
            let caption: String = item.caption.chars().take(4096).collect();
            let message_id = item.message_id;
            let document_id = item.document_id;
            let access_hash = item.access_hash;
            let dc_id = item.dc_id;
            let file_ref = item.file_reference;
            let has_ref = !file_ref.is_empty();
            let size_bytes = item.size_bytes;
            let duration_seconds = item.duration_seconds.max(0);
            let width = item.width;
            let height = item.height;
            let message_date_unix = item.message_date_unix;

            let row = db::query!(
                "INSERT INTO telegram_chat_documents (
                    user_id, session_id, peer_kind, external_chat_id, chat_title,
                    message_id, document_id, access_hash, dc_id, file_reference,
                    file_reference_refreshed_at, filename, mime_type, size_bytes, media_kind,
                    title, artist, album, duration_seconds, width, height, message_date, caption
                 )
                 VALUES (
                    {owner}, {session_id}, {peer_kind}, {external_chat_id}, {chat_title},
                    {message_id}, {document_id}, {access_hash}, {dc_id}, {file_ref},
                    CASE WHEN {has_ref} THEN clock_timestamp() ELSE NULL END,
                    {filename}, {mime_type}, {size_bytes}, {media_kind},
                    {title}, {artist}, {album}, {duration_seconds}, {width}, {height},
                    CASE WHEN {message_date_unix}::bigint IS NOT NULL
                         THEN to_timestamp({message_date_unix}::bigint) ELSE NULL END,
                    {caption}
                 )
                 ON CONFLICT (user_id, session_id, peer_kind, external_chat_id, message_id) DO UPDATE
                   SET chat_title = CASE WHEN EXCLUDED.chat_title <> '' THEN EXCLUDED.chat_title ELSE telegram_chat_documents.chat_title END,
                       document_id = EXCLUDED.document_id,
                       access_hash = EXCLUDED.access_hash,
                       dc_id = CASE WHEN EXCLUDED.dc_id > 0 THEN EXCLUDED.dc_id ELSE telegram_chat_documents.dc_id END,
                       file_reference = CASE WHEN octet_length(EXCLUDED.file_reference) > 0 THEN EXCLUDED.file_reference ELSE telegram_chat_documents.file_reference END,
                       file_reference_refreshed_at = CASE WHEN octet_length(EXCLUDED.file_reference) > 0 THEN clock_timestamp() ELSE telegram_chat_documents.file_reference_refreshed_at END,
                       filename = EXCLUDED.filename,
                       mime_type = EXCLUDED.mime_type,
                       size_bytes = EXCLUDED.size_bytes,
                       media_kind = EXCLUDED.media_kind,
                       title = CASE WHEN EXCLUDED.title <> '' THEN EXCLUDED.title ELSE telegram_chat_documents.title END,
                       artist = CASE WHEN EXCLUDED.artist <> '' THEN EXCLUDED.artist ELSE telegram_chat_documents.artist END,
                       album = CASE WHEN EXCLUDED.album <> '' THEN EXCLUDED.album ELSE telegram_chat_documents.album END,
                       duration_seconds = GREATEST(EXCLUDED.duration_seconds, telegram_chat_documents.duration_seconds),
                       width = COALESCE(EXCLUDED.width, telegram_chat_documents.width),
                       height = COALESCE(EXCLUDED.height, telegram_chat_documents.height),
                       caption = EXCLUDED.caption,
                       updated_at = clock_timestamp()
                 RETURNING id, session_id, peer_kind, external_chat_id, chat_title, message_id,
                     document_id, dc_id, filename, mime_type, size_bytes, media_kind,
                     title, artist, album, duration_seconds, width, height, caption,
                     octet_length(file_reference) > 0 AS has_file_reference,
                     extract(epoch from file_reference_refreshed_at)::bigint::text AS file_reference_refreshed_at_unix,
                     extract(epoch from message_date)::bigint::text AS message_date_unix,
                     imported_file_id"
            )
            .insert_returning()
            .await?
            .ok_or_else(|| laravel::abort_with(500, "Failed to store Telegram document metadata."))?;

            indexed.push(map_indexed_document(&row)?);
        }
        Ok(indexed)
    })
    .await
}

pub async fn list_session_dialogs(
    user: &User,
    session_id: i64,
    query: ListDialogsQuery,
) -> laravel::Result<DialogListPage> {
    let owner = identity::owner(user)?;
    ensure_authorized_session(owner, session_id).await?;
    #[cfg(feature = "grammers-client")]
    if let Some(result) = session_broker::request(
        owner,
        Command::Dialogs {
            session: session_id,
            query: query.clone(),
        },
    )
    .await?
    {
        return Ok(result);
    }
    let backend = LiveDiscoveryBackend::connect(owner, session_id).await?;
    let result = list_session_dialogs_with_backend(user, session_id, query, &backend).await;
    let _ = backend.shutdown().await;
    result
}

pub async fn list_session_dialogs_with_backend<B: TelegramDiscoveryBackend>(
    user: &User,
    session_id: i64,
    query: ListDialogsQuery,
    backend: &B,
) -> laravel::Result<DialogListPage> {
    let owner = identity::owner(user)?;
    ensure_authorized_session(owner, session_id).await?;
    let limit = query.limit.unwrap_or(40).clamp(1, 200);
    let offset = query.offset.unwrap_or(0);
    let kind = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(validate_peer_kind)
        .transpose()?;
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.chars().take(128).collect::<String>());
    backend
        .list_dialogs(limit, offset, kind.as_deref(), search.as_deref(), query.exact)
        .await
        .map_err(DiscoveryError::into_laravel_error)
}

pub async fn list_session_messages(
    user: &User,
    session_id: i64,
    query: ListMessagesQuery,
) -> laravel::Result<MessageHistoryPage> {
    let owner = identity::owner(user)?;
    ensure_authorized_session(owner, session_id).await?;
    #[cfg(feature = "grammers-client")]
    if let Some(result) = session_broker::request(
        owner,
        Command::History {
            session: session_id,
            query: query.clone(),
        },
    )
    .await?
    {
        return Ok(result);
    }
    let backend = LiveDiscoveryBackend::connect(owner, session_id).await?;
    let result = list_session_messages_with_backend(user, session_id, query, &backend).await;
    let _ = backend.shutdown().await;
    result
}

pub async fn list_session_messages_with_backend<B: TelegramDiscoveryBackend>(
    user: &User,
    session_id: i64,
    query: ListMessagesQuery,
    backend: &B,
) -> laravel::Result<MessageHistoryPage> {
    let owner = identity::owner(user)?;
    ensure_authorized_session(owner, session_id).await?;
    let peer_kind = validate_peer_kind(&query.peer_kind)?;
    let external_chat_id = query.external_chat_id.trim().to_string();
    if external_chat_id.is_empty() || external_chat_id.chars().count() > 128 {
        return Err(laravel::abort_with(422, "Invalid chat identifier."));
    }
    let limit = query.limit.unwrap_or(30).clamp(1, 100);
    let filter = query
        .filter
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(validate_media_kind)
        .transpose()?;

    let scanned = backend
        .list_messages(&peer_kind, &external_chat_id, limit, query.offset_id, filter.as_deref())
        .await
        .map_err(DiscoveryError::into_laravel_error)?;

    index_message_page(owner, session_id, peer_kind, external_chat_id, scanned).await
}

pub(crate) async fn index_message_page(
    owner: i64,
    session_id: i64,
    peer_kind: String,
    external_chat_id: String,
    scanned: ScannedMessagesPage,
) -> laravel::Result<MessageHistoryPage> {
    let mut to_index = Vec::new();
    for msg in &scanned.messages {
        if let (Some(doc), Some(raw)) = (&msg.document, &msg.raw_locator) {
            to_index.push(IndexTelegramDocumentInput {
                peer_kind: raw.peer_kind.clone(),
                external_chat_id: raw.external_chat_id.clone(),
                chat_title: msg.chat_title.clone(),
                message_id: msg.message_id,
                document_id: raw.document_id,
                access_hash: raw.access_hash,
                dc_id: raw.dc_id,
                file_reference: raw.file_reference.clone(),
                filename: doc.filename.clone(),
                mime_type: doc.mime_type.clone(),
                size_bytes: doc.size_bytes,
                media_kind: doc.media_kind.clone(),
                title: doc.title.clone(),
                artist: doc.artist.clone(),
                album: doc.album.clone(),
                duration_seconds: doc.duration_seconds,
                width: doc.width,
                height: doc.height,
                message_date_unix: msg.message_date_unix,
                caption: msg.caption.clone(),
            });
        }
    }

    let indexed_rows = index_documents_for_owner(owner, session_id, to_index).await?;
    let by_msg: std::collections::HashMap<i32, &IndexedTelegramDocument> =
        indexed_rows.iter().map(|row| (row.message_id, row)).collect();

    let data = scanned
        .messages
        .into_iter()
        .map(|msg| {
            let indexed = by_msg.get(&msg.message_id).copied();
            DiscoveredMessage {
                message_id: msg.message_id,
                chat_title: msg.chat_title,
                message_date_unix: msg.message_date_unix,
                caption: msg.caption,
                document: msg.document,
                indexed_document_id: indexed.map(|i| i.id.clone()),
                imported_file_id: indexed.and_then(|i| i.imported_file_id.clone()),
            }
        })
        .collect();

    Ok(MessageHistoryPage {
        peer_kind,
        external_chat_id,
        chat_title: scanned.chat_title,
        data,
        next_offset_id: scanned.next_offset_id,
        has_more: scanned.has_more,
    })
}

pub async fn list_indexed_documents(
    user: &User,
    query: ListIndexedDocumentsQuery,
) -> laravel::Result<Vec<IndexedTelegramDocument>> {
    let owner = identity::owner(user)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);
    let session_id = query.session_id;
    let external_chat_id = query
        .external_chat_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    let media_kind = query
        .media_kind
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(validate_media_kind)
        .transpose()?;

    let rows = db::query!(
        "SELECT id, session_id, peer_kind, external_chat_id, chat_title, message_id,
            document_id, dc_id, filename, mime_type, size_bytes, media_kind,
            title, artist, album, duration_seconds, width, height, caption,
            octet_length(file_reference) > 0 AS has_file_reference,
            extract(epoch from file_reference_refreshed_at)::bigint::text AS file_reference_refreshed_at_unix,
            extract(epoch from message_date)::bigint::text AS message_date_unix,
            imported_file_id
         FROM telegram_chat_documents
         WHERE user_id = {owner}
           AND ({session_id}::bigint IS NULL OR session_id = {session_id}::bigint)
           AND ({external_chat_id}::text IS NULL OR external_chat_id = {external_chat_id}::text)
           AND ({media_kind}::text IS NULL OR media_kind = {media_kind}::text)
         ORDER BY updated_at DESC, id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select()
    .await?;

    rows.iter().map(map_indexed_document).collect()
}

pub async fn import_document_to_catalog(
    user: &User,
    document_row_id: i64,
    input: ImportTelegramDocumentInput,
) -> laravel::Result<ImportTelegramDocumentResult> {
    let owner = identity::owner(user)?;
    if document_row_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram document identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let doc_row = db::query!(
            "SELECT d.id, d.session_id, d.peer_kind, d.external_chat_id, d.chat_title,
                d.message_id, d.document_id, d.dc_id, d.filename, d.mime_type, d.size_bytes,
                d.media_kind, d.title, d.artist, d.album, d.duration_seconds, d.width, d.height, d.caption,
                octet_length(d.file_reference) > 0 AS has_file_reference,
                extract(epoch from d.file_reference_refreshed_at)::bigint::text AS file_reference_refreshed_at_unix,
                extract(epoch from d.message_date)::bigint::text AS message_date_unix,
                d.imported_file_id,
                s.telegram_account_id,
                s.verified_home_dc
             FROM telegram_chat_documents d
             JOIN telegram_sessions s ON s.id = d.session_id AND s.user_id = d.user_id
             WHERE d.id = {document_row_id} AND d.user_id = {owner}
             FOR UPDATE OF d"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        let existing_imported_id: Option<i64> = doc_row.try_get("imported_file_id")?;
        if let Some(fid) = existing_imported_id {
            let active = db::query!(
                "SELECT EXISTS(SELECT 1 FROM files WHERE id = {fid} AND user_id = {owner} AND deleted_at IS NULL)"
            )
            .scalar::<bool>()
            .await?;
            if active == Some(true) {
                let track_id = db::query!(
                    "SELECT id FROM media_tracks WHERE user_id = {owner} AND (file_id = {fid} OR telegram_document_id = {document_row_id}) ORDER BY id DESC LIMIT 1"
                )
                .scalar::<i64>()
                .await?
                .map(|v| v.to_string());
                return Ok(ImportTelegramDocumentResult {
                    document: map_indexed_document(&doc_row)?,
                    file_id: fid.to_string(),
                    already_imported: true,
                    track_id,
                });
            }
        }

        if let Some(dir_id) = input.directory_id {
            catalog::require_visible(owner, Some(dir_id)).await?;
        }

        let session_id: i64 = doc_row.try_get("session_id")?;
        let account_id: Option<i64> = doc_row.try_get("telegram_account_id")?;
        let home_dc: Option<i32> = doc_row.try_get("verified_home_dc")?;
        let (Some(account_id), Some(home_dc)) = (account_id.filter(|v| *v > 0), home_dc.filter(|d| (1..=5).contains(d))) else {
            return Err(laravel::abort_with(
                409,
                "Telegram connection must have a verified account and DC before importing into Files.",
            ));
        };

        let peer_kind: String = doc_row.try_get("peer_kind")?;
        let external_chat_id: String = doc_row.try_get("external_chat_id")?;
        let message_id: i32 = doc_row.try_get("message_id")?;
        let telegram_doc_id: i64 = doc_row.try_get("document_id")?;
        let size_bytes: i64 = doc_row.try_get("size_bytes")?;
        let filename_raw: String = doc_row.try_get("filename")?;
        let target_name = sanitize_catalog_filename(
            input.name.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&filename_raw),
            telegram_doc_id,
        );
        let mime_type: String = sanitize_mime_type(&doc_row.try_get::<String>("mime_type")?);
        let media_kind: String = doc_row.try_get("media_kind")?;
        let title_raw: String = doc_row.try_get("title")?;
        let artist: String = doc_row.try_get("artist")?;
        let album: String = doc_row.try_get("album")?;
        let duration_seconds: i32 = doc_row.try_get("duration_seconds")?;
        let dir_id = input.directory_id;

        let part_size = PART_SIZE;
        let part_count = size_bytes / part_size + i64::from(size_bytes % part_size != 0);
        let file_identifier = format!("telegram:{peer_kind}:{external_chat_id}:{message_id}:{telegram_doc_id}");
        let destination_key = format!("telegram:chat_import:{peer_kind}:{external_chat_id}");
        let mut pub_hasher = Sha256::new();
        pub_hasher.update(format!("{owner}:{session_id}:{file_identifier}").as_bytes());
        let digest_bytes: [u8; 32] = pub_hasher.finalize().into();
        let pub_hex: String = digest_bytes.iter().take(16).map(|b| format!("{b:02x}")).collect();
        let publication_key = format!("telegram:chat_import:{pub_hex}:{message_id}");
        let digest_vec = digest_bytes.to_vec();

        let transfer_id = db::query!(
            "INSERT INTO upload_transfers (
                user_id, target_directory_id, total_bytes, ingress_bytes, confirmed_bytes,
                part_size, part_count, window_width, generation, fence,
                state, file_identifier, publication_key, destination_key,
                source_digest, verified_digest, verified_bytes,
                destination_verified_at, spool_state, cleanup_requested_at, cleaned_at
             )
             VALUES (
                {owner}, {dir_id}, {size_bytes}, {size_bytes}, {size_bytes},
                {part_size}, {part_count}, 1, 1, 0,
                'completed', {file_identifier}, {publication_key}, {destination_key},
                {digest_vec}, {digest_vec}, {size_bytes},
                clock_timestamp(), 'cleaned', clock_timestamp(), clock_timestamp()
             )
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to materialize import transfer."))?;

        db::query!(
            "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id, destination)
             VALUES ({transfer_id}, {owner}, {session_id}, {account_id}, {home_dc}, 'chat_import')"
        )
        .insert()
        .await?;

        db::query!(
            "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, mime_type, mime_source, verified_at)
             SELECT id, user_id, {target_name}, total_bytes, verified_digest, {mime_type}, 'unknown', destination_verified_at
             FROM upload_transfers
             WHERE id = {transfer_id} AND user_id = {owner} AND state = 'completed'"
        )
        .insert()
        .await?;

        let file_id = db::query!(
            "INSERT INTO files (user_id, object_id, directory_id, name)
             VALUES ({owner}, {transfer_id}, {dir_id}, {target_name})
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to insert catalog file."))?;

        let updated_doc = db::query!(
            "UPDATE telegram_chat_documents
             SET imported_file_id = {file_id}, updated_at = clock_timestamp()
             WHERE id = {document_row_id} AND user_id = {owner}
             RETURNING id, session_id, peer_kind, external_chat_id, chat_title, message_id,
                 document_id, dc_id, filename, mime_type, size_bytes, media_kind,
                 title, artist, album, duration_seconds, width, height, caption,
                 octet_length(file_reference) > 0 AS has_file_reference,
                 extract(epoch from file_reference_refreshed_at)::bigint::text AS file_reference_refreshed_at_unix,
                 extract(epoch from message_date)::bigint::text AS message_date_unix,
                 imported_file_id"
        )
        .update_returning()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        let mut registered_track_id: Option<String> = None;
        if input.register_music_track.unwrap_or(false)
            && (media_kind == "audio" || mime_type.starts_with("audio/"))
        {
            let track_title = if title_raw.trim().is_empty() {
                target_name.clone()
            } else {
                title_raw
            };
            let track_identity = format!("storage:{file_id}");
            let track_row_id = db::query!(
                "INSERT INTO media_tracks (
                    user_id, source_kind, file_id, telegram_document_id, track_identity,
                    title, artist, album, genre, duration_seconds, size_bytes, mime_type
                 )
                 VALUES (
                    {owner}, 'storage', {file_id}, {document_row_id}, {track_identity},
                    {track_title}, {artist}, {album}, '', {duration_seconds}, {size_bytes}, {mime_type}
                 )
                 ON CONFLICT (user_id, track_identity) DO UPDATE
                   SET telegram_document_id = EXCLUDED.telegram_document_id,
                       title = EXCLUDED.title,
                       updated_at = clock_timestamp()
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?;
            registered_track_id = track_row_id.map(|id| id.to_string());
        }

        Ok(ImportTelegramDocumentResult {
            document: map_indexed_document(&updated_doc)?,
            file_id: file_id.to_string(),
            already_imported: false,
            track_id: registered_track_id,
        })
    })
    .await
}

pub async fn refresh_document_reference(user: &User, document_row_id: i64) -> laravel::Result<RefreshReferenceResult> {
    let owner = identity::owner(user)?;
    let session_id = load_session_id_for_document(owner, document_row_id).await?;
    ensure_authorized_session(owner, session_id).await?;
    #[cfg(feature = "grammers-client")]
    if let Some(result) = session_broker::request(
        owner,
        Command::Refresh {
            document: document_row_id,
        },
    )
    .await?
    {
        return Ok(result);
    }
    let backend = LiveDiscoveryBackend::connect(owner, session_id).await?;
    let result = refresh_document_reference_with_backend(user, document_row_id, &backend).await;
    let _ = backend.shutdown().await;
    result
}

pub async fn refresh_document_reference_with_backend<B: TelegramDiscoveryBackend>(
    user: &User,
    document_row_id: i64,
    backend: &B,
) -> laravel::Result<RefreshReferenceResult> {
    let owner = identity::owner(user)?;
    let (session_id, mut locator, _, _, _) = load_document_locator(owner, document_row_id).await?;
    ensure_authorized_session(owner, session_id).await?;

    let refreshed = backend
        .refresh_document_reference(
            &locator.peer_kind,
            &locator.external_chat_id,
            locator.message_id,
            locator.document_id,
        )
        .await
        .map_err(DiscoveryError::into_laravel_error)?;
    if refreshed.document_id != locator.document_id || refreshed.file_reference.is_empty() {
        return Err(DiscoveryError::InvalidFileReference.into_laravel_error());
    }
    locator.access_hash = refreshed.access_hash;
    locator.dc_id = refreshed.dc_id;
    locator.file_reference = refreshed.file_reference.clone();

    let access_hash = refreshed.access_hash;
    let dc_id = refreshed.dc_id;
    let file_ref = refreshed.file_reference;
    let row = db::query!(
        "UPDATE telegram_chat_documents
         SET access_hash = {access_hash},
             dc_id = CASE WHEN {dc_id} > 0 THEN {dc_id} ELSE dc_id END,
             file_reference = {file_ref},
             file_reference_refreshed_at = clock_timestamp(),
             updated_at = clock_timestamp()
         WHERE id = {document_row_id} AND user_id = {owner}
         RETURNING id, session_id, peer_kind, external_chat_id, chat_title, message_id,
             document_id, dc_id, filename, mime_type, size_bytes, media_kind,
             title, artist, album, duration_seconds, width, height, caption,
             octet_length(file_reference) > 0 AS has_file_reference,
             extract(epoch from file_reference_refreshed_at)::bigint::text AS file_reference_refreshed_at_unix,
             extract(epoch from message_date)::bigint::text AS message_date_unix,
             imported_file_id"
    )
    .update_returning()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    Ok(RefreshReferenceResult {
        document: map_indexed_document(&row)?,
        refreshed: true,
    })
}

pub struct DocumentRange {
    pub output: StreamRangeOutput,
    owner: i64,
    session_id: i64,
    document_row_id: i64,
    locator: RawDocumentLocator,
    cursor: u64,
    end: u64,
}

impl DocumentRange {
    pub async fn prepare(
        user: &User,
        document_row_id: i64,
        range_header: Option<&str>,
        head_only: bool,
    ) -> laravel::Result<Self> {
        let owner = identity::owner(user)?;
        let (session_id, locator, filename, mime_type, size_bytes) =
            load_document_locator(owner, document_row_id).await?;
        ensure_authorized_session(owner, session_id).await?;
        if size_bytes <= 0 {
            return Err(laravel::abort_with(404, "Telegram document has no readable payload."));
        }
        let total_size = u64::try_from(size_bytes)?;
        let (start, end, status_code) = match range(range_header, total_size) {
            Some((start, end, true)) => (start, end.min(start.saturating_add(MAX_PARTIAL_WINDOW)), 206),
            Some((_, end, false)) if head_only || end <= MAX_FULL_STREAM_BYTES => (0, end, 200),
            _ => (0, 0, 416),
        };
        Ok(Self {
            owner,
            session_id,
            document_row_id,
            locator,
            cursor: start,
            end: if head_only { start } else { end },
            output: StreamRangeOutput {
                status_code,
                filename,
                mime_type,
                total_size,
                start,
                end_inclusive: end.saturating_sub(1),
                bytes: Vec::new(),
                refreshed_reference: false,
            },
        })
    }

    /// Only an explicit failed-playback diagnostic checks the supervisor.
    /// Ordinary HEAD requests remain metadata-only even while a lease is held.
    #[cfg(feature = "grammers-client")]
    pub(crate) async fn check_playback(&self) -> laravel::Result<()> {
        let in_use = authorized_session_in_use(self.owner, self.session_id).await?;
        if in_use
            && matches!(
                tokio::time::timeout(
                    std::time::Duration::from_millis(400),
                    super::super::services::session_manager::is_shared(self.owner, self.session_id)
                )
                .await,
                Ok(Ok(false))
            )
        {
            return Err(
                laravel::abort_with(409, "Telegram connection is currently busy in another process.")
                    .with_header("Cache-Control", "private, no-store")
                    .with_header("X-Roxi-Telegram-Connection", self.session_id.to_string())
                    .with_header("X-Roxi-Telegram-State", "busy"),
            );
        }
        Ok(())
    }

    pub fn has_bytes(&self) -> bool {
        self.cursor < self.end
    }

    pub async fn read_next<B: TelegramDiscoveryBackend>(&mut self, backend: &B) -> laravel::Result<Vec<u8>> {
        if !self.has_bytes() {
            return Ok(Vec::new());
        }
        let chunk_size = STREAM_CHUNK as u64;
        let chunk_offset = (self.cursor / chunk_size) * chunk_size;
        let owner = self.owner;
        let document_row_id = self.document_row_id;
        let document_id = self.locator.document_id;
        let session_id = self.session_id;
        let (chunk_bytes, did_refresh) = read_chunk_with_reference_recovery(
            backend,
            &mut self.locator,
            chunk_offset as i64,
            STREAM_CHUNK as i32,
            |refreshed| async move {
                let access_hash = refreshed.access_hash;
                let dc_id = refreshed.dc_id;
                let file_ref = refreshed.file_reference;
                let changed = db::query!(
                    "UPDATE telegram_chat_documents
                     SET access_hash = {access_hash},
                         dc_id = CASE WHEN {dc_id} > 0 THEN {dc_id} ELSE dc_id END,
                         file_reference = {file_ref},
                         file_reference_refreshed_at = clock_timestamp(),
                         updated_at = clock_timestamp()
                     WHERE id = {document_row_id} AND user_id = {owner} AND document_id = {document_id} AND session_id = {session_id}"
                )
                .update()
                .await?;
                if changed != 1 {
                    return Err(laravel::abort(404));
                }
                Ok(())
            },
        )
        .await
        .map_err(DiscoveryError::into_laravel_error)?;

        self.output.refreshed_reference |= did_refresh;
        let start = (self.cursor - chunk_offset) as usize;
        let end = (self.end - chunk_offset).min(chunk_size) as usize;
        let bytes = chunk_bytes
            .get(start..end)
            .ok_or_else(|| laravel::abort_with(502, "Unexpected EOF while streaming from Telegram."))?;
        self.cursor += bytes.len() as u64;
        Ok(bytes.to_vec())
    }
}

pub async fn stream_document_range(
    user: &User,
    document_row_id: i64,
    range_header: Option<&str>,
    head_only: bool,
) -> laravel::Result<(
    StreamRangeOutput,
    Option<tokio::sync::mpsc::Receiver<laravel::Result<Vec<u8>>>>,
)> {
    let mut reader = DocumentRange::prepare(user, document_row_id, range_header, head_only).await?;
    if !reader.has_bytes() {
        return Ok((reader.output, None));
    }
    #[cfg(feature = "grammers-client")]
    if let Some(result) = session_broker::stream(reader.owner, document_row_id, range_header).await? {
        return Ok(result);
    }
    #[cfg(feature = "grammers-client")]
    let backend = LiveDiscoveryBackend::connect_for(
        reader.owner,
        reader.session_id,
        super::super::services::session_manager::Work::Playback,
    )
    .await?;
    #[cfg(not(feature = "grammers-client"))]
    let backend = LiveDiscoveryBackend::connect(reader.owner, reader.session_id).await?;
    // Resolve failures and expired references before committing HTTP headers.
    let first = reader.read_next(&backend).await?;
    if !reader.has_bytes() {
        reader.output.bytes = first;
        backend.shutdown().await?;
        return Ok((reader.output, None));
    }

    let mut output = reader.output.clone();
    output.bytes = first;
    // One range window at most. A suspended browser must not pin the Telegram lease.
    let (tx, rx) = tokio::sync::mpsc::channel((MAX_PARTIAL_WINDOW / STREAM_CHUNK as u64) as usize);
    #[cfg(feature = "grammers-client")]
    let backend = backend.for_stream(tx.clone());
    laravel::task::spawn(async move {
        while reader.has_bytes() && !tx.is_closed() {
            let result = reader.read_next(&backend).await;
            let failed = result.is_err();
            if !matches!(
                tokio::time::timeout(std::time::Duration::from_secs(10), tx.send(result)).await,
                Ok(Ok(()))
            ) || failed
            {
                break;
            }
        }
        drop(tx);
        if backend.shutdown().await.is_err() {
            tracing::warn!("Telegram stream shutdown failed");
        }
    });
    Ok((output, Some(rx)))
}

pub async fn stream_document_range_with_backend<B: TelegramDiscoveryBackend>(
    user: &User,
    document_row_id: i64,
    range_header: Option<&str>,
    head_only: bool,
    backend: &B,
) -> laravel::Result<StreamRangeOutput> {
    let mut reader = DocumentRange::prepare(user, document_row_id, range_header, head_only).await?;
    while reader.has_bytes() {
        let chunk = reader.read_next(backend).await?;
        reader.output.bytes.extend(chunk);
    }
    Ok(reader.output)
}

async fn load_session_id_for_document(owner: i64, document_row_id: i64) -> laravel::Result<i64> {
    if document_row_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram document identifier."));
    }
    db::query!("SELECT session_id FROM telegram_chat_documents WHERE id = {document_row_id} AND user_id = {owner}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn load_document_locator(
    owner: i64,
    document_row_id: i64,
) -> laravel::Result<(i64, RawDocumentLocator, String, String, i64)> {
    if document_row_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Telegram document identifier."));
    }
    let row = db::query!(
        "SELECT session_id, peer_kind, external_chat_id, message_id, document_id,
            access_hash, dc_id, file_reference, filename, mime_type, size_bytes
         FROM telegram_chat_documents
         WHERE id = {document_row_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let session_id: i64 = row.try_get("session_id")?;
    let locator = RawDocumentLocator {
        peer_kind: row.try_get("peer_kind")?,
        external_chat_id: row.try_get("external_chat_id")?,
        message_id: row.try_get("message_id")?,
        document_id: row.try_get("document_id")?,
        access_hash: row.try_get("access_hash")?,
        dc_id: row.try_get("dc_id")?,
        file_reference: row.try_get("file_reference")?,
    };
    let filename: String = row.try_get("filename")?;
    let mime_type: String = row.try_get("mime_type")?;
    let size_bytes: i64 = row.try_get("size_bytes")?;
    Ok((session_id, locator, filename, mime_type, size_bytes))
}

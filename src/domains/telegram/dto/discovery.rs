use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct DiscoveryConnection {
    pub id: String,
    pub label: String,
    pub account_id: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveredDialog {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_bot: Option<bool>,
    pub peer_kind: String,
    pub external_chat_id: String,
    pub title: String,
    pub username: Option<String>,
    pub unread_count: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogListPage {
    pub data: Vec<DiscoveredDialog>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
}

/// Public message document metadata. Secret/ephemeral MTProto `access_hash`
/// and `file_reference` bytes live only in internal locator structs.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveredDocument {
    pub message_id: i32,
    pub document_id: String,
    pub dc_id: i32,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub media_kind: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_seconds: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub has_file_reference: bool,
}

/// Internal locator fields retained in memory/PostgreSQL and never serialized to HTTP responses.
#[derive(Clone, Debug)]
pub struct RawDocumentLocator {
    pub peer_kind: String,
    pub external_chat_id: String,
    pub message_id: i32,
    pub document_id: i64,
    pub access_hash: i64,
    pub dc_id: i32,
    pub file_reference: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct RawDiscoveredMessage {
    pub message_id: i32,
    pub chat_title: String,
    pub message_date_unix: Option<i64>,
    pub caption: String,
    pub document: Option<DiscoveredDocument>,
    pub raw_locator: Option<RawDocumentLocator>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveredMessage {
    pub message_id: i32,
    pub chat_title: String,
    pub message_date_unix: Option<i64>,
    pub caption: String,
    pub document: Option<DiscoveredDocument>,
    pub indexed_document_id: Option<String>,
    pub imported_file_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MessageHistoryPage {
    pub peer_kind: String,
    pub external_chat_id: String,
    pub chat_title: String,
    pub data: Vec<DiscoveredMessage>,
    pub next_offset_id: Option<i32>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexedTelegramDocument {
    pub id: String,
    pub session_id: String,
    pub peer_kind: String,
    pub external_chat_id: String,
    pub chat_title: String,
    pub message_id: i32,
    pub document_id: String,
    pub dc_id: i32,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub media_kind: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_seconds: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub caption: String,
    pub has_file_reference: bool,
    pub file_reference_refreshed_at_unix: Option<String>,
    pub message_date_unix: Option<String>,
    pub imported_file_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct IndexTelegramDocumentInput {
    pub peer_kind: String,
    pub external_chat_id: String,
    pub chat_title: String,
    pub message_id: i32,
    pub document_id: i64,
    pub access_hash: i64,
    pub dc_id: i32,
    pub file_reference: Vec<u8>,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub media_kind: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_seconds: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub message_date_unix: Option<i64>,
    pub caption: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ImportTelegramDocumentInput {
    pub directory_id: Option<i64>,
    pub name: Option<String>,
    pub register_music_track: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportTelegramDocumentResult {
    pub document: IndexedTelegramDocument,
    pub file_id: String,
    pub already_imported: bool,
    pub track_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RefreshReferenceResult {
    pub document: IndexedTelegramDocument,
    pub refreshed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreamRangeOutput {
    pub status_code: u16,
    pub filename: String,
    pub mime_type: String,
    pub total_size: u64,
    pub start: u64,
    pub end_inclusive: u64,
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub refreshed_reference: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ListDialogsQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub kind: Option<String>,
    pub q: Option<String>,
    pub exact: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ListMessagesQuery {
    pub peer_kind: String,
    pub external_chat_id: String,
    pub limit: Option<usize>,
    pub offset_id: Option<i32>,
    pub filter: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ListIndexedDocumentsQuery {
    pub session_id: Option<i64>,
    pub external_chat_id: Option<String>,
    pub media_kind: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

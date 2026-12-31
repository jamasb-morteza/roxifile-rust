use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::{MobileCoreError, MobileResult};

const SCHEMA_VERSION: i64 = 1;

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_drives (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('personal_account','bot_token','private_channel','mesh_peer','local_folder')),
    label TEXT NOT NULL,
    session_label TEXT NOT NULL DEFAULT 'RoxiFile Mobile',
    keystore_alias TEXT NOT NULL,
    telegram_peer_id TEXT,
    proxy_url TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_folders (
    id TEXT PRIMARY KEY,
    drive_id TEXT NOT NULL REFERENCES local_drives(id) ON DELETE CASCADE,
    parent_id TEXT REFERENCES local_folders(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_items (
    id TEXT PRIMARY KEY,
    drive_id TEXT NOT NULL REFERENCES local_drives(id) ON DELETE CASCADE,
    folder_id TEXT REFERENCES local_folders(id) ON DELETE SET NULL,
    kind TEXT NOT NULL CHECK(kind IN ('file','audio','image','video')),
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    sha256_hex TEXT NOT NULL,
    is_protected INTEGER NOT NULL DEFAULT 0,
    protected_header_b64 TEXT,
    protected_metadata_json TEXT,
    remote_locator_json TEXT,
    favorite INTEGER NOT NULL DEFAULT 0,
    rating INTEGER CHECK(rating IS NULL OR (rating >= 1 AND rating <= 5)),
    play_count INTEGER NOT NULL DEFAULT 0,
    duration_secs INTEGER,
    artist TEXT,
    album TEXT,
    captured_at_unix INTEGER,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL,
    trashed_at_unix INTEGER
);

CREATE INDEX IF NOT EXISTS local_items_drive_folder_idx
    ON local_items(drive_id, folder_id, trashed_at_unix);
CREATE INDEX IF NOT EXISTS local_items_search_idx
    ON local_items(is_protected, trashed_at_unix, kind, name);

CREATE TABLE IF NOT EXISTS local_item_tags (
    item_id TEXT NOT NULL REFERENCES local_items(id) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    PRIMARY KEY (item_id, tag)
);

CREATE TABLE IF NOT EXISTS local_playlists (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_playlist_items (
    playlist_id TEXT NOT NULL REFERENCES local_playlists(id) ON DELETE CASCADE,
    item_id TEXT NOT NULL REFERENCES local_items(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, item_id)
);

CREATE TABLE IF NOT EXISTS playback_state (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    current_item_id TEXT,
    position_ms INTEGER NOT NULL DEFAULT 0 CHECK(position_ms >= 0),
    queue_json TEXT NOT NULL DEFAULT '[]',
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS server_link_state (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    server_url TEXT NOT NULL,
    user_id TEXT NOT NULL,
    token_keystore_alias TEXT NOT NULL,
    connected_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS offline_cache_entries (
    cache_key TEXT NOT NULL,
    owner_scope TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('file','music_track','gallery_media')),
    blob_name TEXT NOT NULL UNIQUE,
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    sha256_hex TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at_unix INTEGER NOT NULL,
    last_accessed_at_unix INTEGER NOT NULL,
    PRIMARY KEY (owner_scope, cache_key)
);

CREATE INDEX IF NOT EXISTS offline_cache_eviction_idx
    ON offline_cache_entries(pinned, last_accessed_at_unix ASC);

CREATE TABLE IF NOT EXISTS sync_cursor_state (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    catalog_cursor_unix INTEGER NOT NULL DEFAULT 0,
    playback_revision INTEGER NOT NULL DEFAULT 0,
    last_synced_at_unix INTEGER NOT NULL DEFAULT 0,
    last_device_label TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS remote_catalog_mirror (
    remote_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('file','directory')),
    parent_remote_id TEXT,
    name TEXT NOT NULL,
    size_bytes INTEGER,
    sha256_hex TEXT,
    metadata_revision TEXT,
    trashed INTEGER NOT NULL DEFAULT 0,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_listening_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id TEXT NOT NULL REFERENCES local_items(id) ON DELETE CASCADE,
    listened_secs INTEGER NOT NULL CHECK(listened_secs >= 0),
    duration_secs INTEGER,
    completed INTEGER NOT NULL DEFAULT 0,
    skipped_early INTEGER NOT NULL DEFAULT 0,
    hour_of_day INTEGER NOT NULL CHECK(hour_of_day BETWEEN 0 AND 23),
    played_at_unix INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS local_listening_events_item_idx
    ON local_listening_events(item_id, played_at_unix DESC);

CREATE TABLE IF NOT EXISTS billing_entitlement_cache (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    plan_tier TEXT NOT NULL,
    subscription_status TEXT,
    s3_edge_storage_bytes INTEGER NOT NULL DEFAULT 0 CHECK(s3_edge_storage_bytes >= 0),
    ai_credits_balance INTEGER NOT NULL DEFAULT 0 CHECK(ai_credits_balance >= 0),
    music_pro_features INTEGER NOT NULL DEFAULT 0,
    always_on_cloud_share_bridge INTEGER NOT NULL DEFAULT 0,
    cross_device_sync INTEGER NOT NULL DEFAULT 0,
    managed_wan_mesh_relay INTEGER NOT NULL DEFAULT 0,
    workspaces_rbac_and_encrypted INTEGER NOT NULL DEFAULT 0,
    hosted_ai_and_mcp INTEGER NOT NULL DEFAULT 0,
    gates_enforced INTEGER NOT NULL DEFAULT 0,
    zero_privacy_penalty_guaranteed INTEGER NOT NULL DEFAULT 1,
    updated_at_unix INTEGER NOT NULL
);
"#;

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn validate_keystore_alias(alias: &str) -> MobileResult<()> {
    let valid = !alias.is_empty()
        && alias.len() <= 128
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
    if !valid {
        return Err(MobileCoreError::InvalidInput(
            "keystore_alias must be a short OS keystore identifier, never a raw secret or auth_key".to_owned(),
        ));
    }
    Ok(())
}

fn validate_id(id: &str, field: &str) -> MobileResult<()> {
    if id.trim().is_empty() || id.len() > 128 {
        return Err(MobileCoreError::InvalidInput(format!(
            "{field} must be between 1 and 128 bytes"
        )));
    }
    Ok(())
}

fn to_sql_i64(value: u64, field: &str) -> MobileResult<i64> {
    i64::try_from(value).map_err(|_| MobileCoreError::InvalidInput(format!("{field} exceeds SQLite INTEGER range")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalDriveKind {
    PersonalAccount,
    BotToken,
    PrivateChannel,
    MeshPeer,
    LocalFolder,
}

impl LocalDriveKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::PersonalAccount => "personal_account",
            Self::BotToken => "bot_token",
            Self::PrivateChannel => "private_channel",
            Self::MeshPeer => "mesh_peer",
            Self::LocalFolder => "local_folder",
        }
    }

    fn from_sql(raw: &str) -> rusqlite::Result<Self> {
        match raw {
            "personal_account" => Ok(Self::PersonalAccount),
            "bot_token" => Ok(Self::BotToken),
            "private_channel" => Ok(Self::PrivateChannel),
            "mesh_peer" => Ok(Self::MeshPeer),
            "local_folder" => Ok(Self::LocalFolder),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown local drive kind: {other}").into(),
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDriveRecord {
    pub id: String,
    pub kind: LocalDriveKind,
    pub label: String,
    pub session_label: String,
    pub keystore_alias: String,
    pub telegram_peer_id: Option<String>,
    pub proxy_url: Option<String>,
    pub enabled: bool,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFolderRecord {
    pub id: String,
    pub drive_id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalItemKind {
    File,
    Audio,
    Image,
    Video,
}

impl LocalItemKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Audio => "audio",
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    fn from_sql(raw: &str) -> rusqlite::Result<Self> {
        match raw {
            "file" => Ok(Self::File),
            "audio" => Ok(Self::Audio),
            "image" => Ok(Self::Image),
            "video" => Ok(Self::Video),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown local item kind: {other}").into(),
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalItemRecord {
    pub id: String,
    pub drive_id: String,
    pub folder_id: Option<String>,
    pub kind: LocalItemKind,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
    pub is_protected: bool,
    pub protected_header_b64: Option<String>,
    pub protected_metadata_json: Option<String>,
    pub remote_locator_json: Option<String>,
    pub favorite: bool,
    pub rating: Option<u8>,
    pub play_count: u64,
    pub duration_secs: Option<u64>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub captured_at_unix: Option<i64>,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
    pub trashed_at_unix: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalPlaylistRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackStateRecord {
    pub current_item_id: Option<String>,
    pub position_ms: u64,
    pub queue: Vec<String>,
    pub updated_at_unix: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerLinkRecord {
    pub server_url: String,
    pub user_id: String,
    pub token_keystore_alias: String,
    pub connected_at_unix: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCursorRecord {
    pub catalog_cursor_unix: i64,
    pub playback_revision: i64,
    pub last_synced_at_unix: i64,
    pub last_device_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSyncChange {
    pub remote_id: String,
    pub kind: String,
    pub parent_remote_id: Option<String>,
    pub name: String,
    pub size_bytes: Option<String>,
    pub sha256_hex: Option<String>,
    pub metadata_revision: Option<String>,
    pub trashed: bool,
    pub updated_at_unix: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncApplySummary {
    pub applied_count: usize,
    pub next_cursor_unix: i64,
    pub mirror_total_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackSyncAction {
    AdoptedRemote,
    PushLocal,
    UpToDate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackSyncDecision {
    pub action: PlaybackSyncAction,
    pub current_item_id: Option<String>,
    pub position_ms: u64,
    pub queue: Vec<String>,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListeningEventResult {
    pub item_id: String,
    pub completed: bool,
    pub skipped_early: bool,
    pub total_plays: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ItemListeningStats {
    pub completed_count: u64,
    pub early_skip_count: u64,
    pub last_played_at_unix: Option<i64>,
    pub hour_completed_counts: [u64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineAssetKind {
    File,
    MusicTrack,
    GalleryMedia,
}

impl OfflineAssetKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::MusicTrack => "music_track",
            Self::GalleryMedia => "gallery_media",
        }
    }

    pub(crate) fn from_sql(raw: &str) -> rusqlite::Result<Self> {
        match raw {
            "file" => Ok(Self::File),
            "music_track" => Ok(Self::MusicTrack),
            "gallery_media" => Ok(Self::GalleryMedia),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown offline asset kind: {other}").into(),
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineCacheEntry {
    pub cache_key: String,
    pub owner_scope: String,
    pub kind: OfflineAssetKind,
    pub blob_name: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
    pub pinned: bool,
    pub created_at_unix: i64,
    pub last_accessed_at_unix: i64,
}

fn map_item(row: &Row<'_>) -> rusqlite::Result<LocalItemRecord> {
    let kind_raw: String = row.get(3)?;
    let size_raw: i64 = row.get(6)?;
    let rating_raw: Option<i64> = row.get(13)?;
    let play_count_raw: i64 = row.get(14)?;
    let duration_raw: Option<i64> = row.get(15)?;
    Ok(LocalItemRecord {
        id: row.get(0)?,
        drive_id: row.get(1)?,
        folder_id: row.get(2)?,
        kind: LocalItemKind::from_sql(&kind_raw)?,
        name: row.get(4)?,
        mime_type: row.get(5)?,
        size_bytes: u64::try_from(size_raw).unwrap_or(0),
        sha256_hex: row.get(7)?,
        is_protected: row.get::<_, i64>(8)? != 0,
        protected_header_b64: row.get(9)?,
        protected_metadata_json: row.get(10)?,
        remote_locator_json: row.get(11)?,
        favorite: row.get::<_, i64>(12)? != 0,
        rating: rating_raw.and_then(|v| u8::try_from(v).ok()),
        play_count: u64::try_from(play_count_raw).unwrap_or(0),
        duration_secs: duration_raw.and_then(|v| u64::try_from(v).ok()),
        artist: row.get(16)?,
        album: row.get(17)?,
        captured_at_unix: row.get(18)?,
        created_at_unix: row.get(19)?,
        updated_at_unix: row.get(20)?,
        trashed_at_unix: row.get(21)?,
    })
}

fn map_cache_entry(row: &Row<'_>) -> rusqlite::Result<OfflineCacheEntry> {
    let kind_raw: String = row.get(2)?;
    let size_raw: i64 = row.get(4)?;
    Ok(OfflineCacheEntry {
        cache_key: row.get(0)?,
        owner_scope: row.get(1)?,
        kind: OfflineAssetKind::from_sql(&kind_raw)?,
        blob_name: row.get(3)?,
        size_bytes: u64::try_from(size_raw).unwrap_or(0),
        sha256_hex: row.get(5)?,
        pinned: row.get::<_, i64>(6)? != 0,
        created_at_unix: row.get(7)?,
        last_accessed_at_unix: row.get(8)?,
    })
}

const ITEM_COLUMNS: &str = "id, drive_id, folder_id, kind, name, mime_type, size_bytes, sha256_hex, \
    is_protected, protected_header_b64, protected_metadata_json, remote_locator_json, \
    favorite, rating, play_count, duration_secs, artist, album, captured_at_unix, \
    created_at_unix, updated_at_unix, trashed_at_unix";

const RECOMMENDABLE_AUDIO: &str = "kind = 'audio' AND is_protected = 0 AND trashed_at_unix IS NULL
    AND protected_header_b64 IS NULL AND protected_metadata_json IS NULL
    AND lower(trim(mime_type)) NOT LIKE 'application/x-roxifile-encrypted%'
    AND lower(trim(name)) NOT LIKE '%.roxif'";

pub struct MobileCatalog {
    conn: Connection,
}

impl MobileCatalog {
    pub fn open(path: impl AsRef<Path>) -> MobileResult<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> MobileResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> MobileResult<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        // Additive upgrade guards for pre-ROXI-MOBILE.16 SQLite caches.
        for ddl in [
            "ALTER TABLE billing_entitlement_cache ADD COLUMN hosted_ai_and_mcp INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE billing_entitlement_cache ADD COLUMN gates_enforced INTEGER NOT NULL DEFAULT 0",
        ] {
            if let Err(err) = conn.execute(ddl, []) {
                let msg = err.to_string().to_ascii_lowercase();
                if !msg.contains("duplicate column") {
                    return Err(err.into());
                }
            }
        }
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at_unix) VALUES (?1, ?2)",
            params![SCHEMA_VERSION, now_unix()],
        )?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> MobileResult<i64> {
        let version: i64 =
            self.conn
                .query_row("SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |row| {
                    row.get(0)
                })?;
        Ok(version)
    }

    pub fn upsert_drive(&self, drive: &LocalDriveRecord) -> MobileResult<()> {
        validate_id(&drive.id, "drive.id")?;
        validate_keystore_alias(&drive.keystore_alias)?;
        let session_label = if drive.session_label.trim().is_empty() {
            "RoxiFile Mobile"
        } else {
            drive.session_label.as_str()
        };
        self.conn.execute(
            "INSERT INTO local_drives (
                id, kind, label, session_label, keystore_alias, telegram_peer_id, proxy_url, enabled, created_at_unix, updated_at_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                kind = excluded.kind,
                label = excluded.label,
                session_label = excluded.session_label,
                keystore_alias = excluded.keystore_alias,
                telegram_peer_id = excluded.telegram_peer_id,
                proxy_url = excluded.proxy_url,
                enabled = excluded.enabled,
                updated_at_unix = excluded.updated_at_unix",
            params![
                drive.id,
                drive.kind.as_str(),
                drive.label,
                session_label,
                drive.keystore_alias,
                drive.telegram_peer_id,
                drive.proxy_url,
                i64::from(drive.enabled),
                drive.created_at_unix,
                drive.updated_at_unix,
            ],
        )?;
        Ok(())
    }

    pub fn list_drives(&self) -> MobileResult<Vec<LocalDriveRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, label, session_label, keystore_alias, telegram_peer_id, proxy_url, enabled, created_at_unix, updated_at_unix
             FROM local_drives ORDER BY created_at_unix ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let kind_raw: String = row.get(1)?;
            Ok(LocalDriveRecord {
                id: row.get(0)?,
                kind: LocalDriveKind::from_sql(&kind_raw)?,
                label: row.get(2)?,
                session_label: row.get(3)?,
                keystore_alias: row.get(4)?,
                telegram_peer_id: row.get(5)?,
                proxy_url: row.get(6)?,
                enabled: row.get::<_, i64>(7)? != 0,
                created_at_unix: row.get(8)?,
                updated_at_unix: row.get(9)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn delete_drive(&self, drive_id: &str) -> MobileResult<bool> {
        let affected = self
            .conn
            .execute("DELETE FROM local_drives WHERE id = ?1", params![drive_id])?;
        Ok(affected > 0)
    }

    pub fn upsert_folder(&self, folder: &LocalFolderRecord) -> MobileResult<()> {
        validate_id(&folder.id, "folder.id")?;
        validate_id(&folder.drive_id, "folder.drive_id")?;
        self.conn.execute(
            "INSERT INTO local_folders (id, drive_id, parent_id, name, created_at_unix, updated_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                drive_id = excluded.drive_id,
                parent_id = excluded.parent_id,
                name = excluded.name,
                updated_at_unix = excluded.updated_at_unix",
            params![
                folder.id,
                folder.drive_id,
                folder.parent_id,
                folder.name,
                folder.created_at_unix,
                folder.updated_at_unix,
            ],
        )?;
        Ok(())
    }

    pub fn list_folders(&self, drive_id: &str, parent_id: Option<&str>) -> MobileResult<Vec<LocalFolderRecord>> {
        let mut stmt = match parent_id {
            Some(_) => self.conn.prepare(
                "SELECT id, drive_id, parent_id, name, created_at_unix, updated_at_unix
                 FROM local_folders WHERE drive_id = ?1 AND parent_id = ?2
                 ORDER BY name COLLATE NOCASE ASC, id ASC",
            )?,
            None => self.conn.prepare(
                "SELECT id, drive_id, parent_id, name, created_at_unix, updated_at_unix
                 FROM local_folders WHERE drive_id = ?1 AND parent_id IS NULL
                 ORDER BY name COLLATE NOCASE ASC, id ASC",
            )?,
        };
        let mapper = |row: &Row<'_>| {
            Ok(LocalFolderRecord {
                id: row.get(0)?,
                drive_id: row.get(1)?,
                parent_id: row.get(2)?,
                name: row.get(3)?,
                created_at_unix: row.get(4)?,
                updated_at_unix: row.get(5)?,
            })
        };
        let out = match parent_id {
            Some(pid) => stmt
                .query_map(params![drive_id, pid], mapper)?
                .collect::<Result<Vec<_>, _>>()?,
            None => stmt
                .query_map(params![drive_id], mapper)?
                .collect::<Result<Vec<_>, _>>()?,
        };
        Ok(out)
    }

    pub fn delete_folder(&self, folder_id: &str) -> MobileResult<bool> {
        let affected = self
            .conn
            .execute("DELETE FROM local_folders WHERE id = ?1", params![folder_id])?;
        Ok(affected > 0)
    }

    pub fn upsert_item(&self, item: &LocalItemRecord) -> MobileResult<()> {
        validate_id(&item.id, "item.id")?;
        validate_id(&item.drive_id, "item.drive_id")?;
        if let Some(rating) = item.rating
            && !(1..=5).contains(&rating)
        {
            return Err(MobileCoreError::InvalidInput(
                "item rating must be between 1 and 5".to_owned(),
            ));
        }
        let size_i64 = to_sql_i64(item.size_bytes, "item.size_bytes")?;
        let play_count_i64 = to_sql_i64(item.play_count, "item.play_count")?;
        let duration_i64 = item
            .duration_secs
            .map(|v| to_sql_i64(v, "item.duration_secs"))
            .transpose()?;
        self.conn.execute(
            "INSERT INTO local_items (
                id, drive_id, folder_id, kind, name, mime_type, size_bytes, sha256_hex,
                is_protected, protected_header_b64, protected_metadata_json, remote_locator_json,
                favorite, rating, play_count, duration_secs, artist, album, captured_at_unix,
                created_at_unix, updated_at_unix, trashed_at_unix
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16, ?17, ?18, ?19,
                ?20, ?21, ?22
             )
             ON CONFLICT(id) DO UPDATE SET
                drive_id = excluded.drive_id,
                folder_id = excluded.folder_id,
                kind = excluded.kind,
                name = excluded.name,
                mime_type = excluded.mime_type,
                size_bytes = excluded.size_bytes,
                sha256_hex = excluded.sha256_hex,
                is_protected = excluded.is_protected,
                protected_header_b64 = excluded.protected_header_b64,
                protected_metadata_json = excluded.protected_metadata_json,
                remote_locator_json = excluded.remote_locator_json,
                favorite = excluded.favorite,
                rating = excluded.rating,
                play_count = excluded.play_count,
                duration_secs = excluded.duration_secs,
                artist = excluded.artist,
                album = excluded.album,
                captured_at_unix = excluded.captured_at_unix,
                updated_at_unix = excluded.updated_at_unix,
                trashed_at_unix = excluded.trashed_at_unix",
            params![
                item.id,
                item.drive_id,
                item.folder_id,
                item.kind.as_str(),
                item.name,
                item.mime_type,
                size_i64,
                item.sha256_hex,
                i64::from(item.is_protected),
                item.protected_header_b64,
                item.protected_metadata_json,
                item.remote_locator_json,
                i64::from(item.favorite),
                item.rating.map(i64::from),
                play_count_i64,
                duration_i64,
                item.artist,
                item.album,
                item.captured_at_unix,
                item.created_at_unix,
                item.updated_at_unix,
                item.trashed_at_unix,
            ],
        )?;
        Ok(())
    }

    pub fn get_item(&self, item_id: &str) -> MobileResult<Option<LocalItemRecord>> {
        let sql = format!("SELECT {ITEM_COLUMNS} FROM local_items WHERE id = ?1");
        self.conn
            .query_row(&sql, params![item_id], map_item)
            .optional()
            .map_err(Into::into)
    }

    pub fn list_items(
        &self,
        drive_id: &str,
        folder_id: Option<&str>,
        include_trashed: bool,
    ) -> MobileResult<Vec<LocalItemRecord>> {
        let trashed_clause = if include_trashed {
            ""
        } else {
            " AND trashed_at_unix IS NULL"
        };
        let sql = match folder_id {
            Some(_) => format!(
                "SELECT {ITEM_COLUMNS} FROM local_items
                 WHERE drive_id = ?1 AND folder_id = ?2{trashed_clause}
                 ORDER BY updated_at_unix DESC, id ASC"
            ),
            None => format!(
                "SELECT {ITEM_COLUMNS} FROM local_items
                 WHERE drive_id = ?1 AND folder_id IS NULL{trashed_clause}
                 ORDER BY updated_at_unix DESC, id ASC"
            ),
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let out = match folder_id {
            Some(fid) => stmt
                .query_map(params![drive_id, fid], map_item)?
                .collect::<Result<Vec<_>, _>>()?,
            None => stmt
                .query_map(params![drive_id], map_item)?
                .collect::<Result<Vec<_>, _>>()?,
        };
        Ok(out)
    }

    /// Plaintext catalog search strictly excludes `ROXIF001` Protected items and trashed rows.
    pub fn search_items(
        &self,
        query: &str,
        drive_id_filter: Option<&str>,
        kind_filter: Option<LocalItemKind>,
    ) -> MobileResult<Vec<LocalItemRecord>> {
        let pattern = format!("%{}%", query.trim().to_lowercase());
        let kind_str = kind_filter.map(LocalItemKind::as_str);
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM local_items
             WHERE is_protected = 0
               AND trashed_at_unix IS NULL
               AND (?1 IS NULL OR drive_id = ?1)
               AND (?2 IS NULL OR kind = ?2)
               AND (
                    LOWER(name) LIKE ?3
                    OR LOWER(COALESCE(artist, '')) LIKE ?3
                    OR LOWER(COALESCE(album, '')) LIKE ?3
                    OR EXISTS (
                        SELECT 1 FROM local_item_tags t
                        WHERE t.item_id = local_items.id AND LOWER(t.tag) LIKE ?3
                    )
               )
             ORDER BY updated_at_unix DESC, id ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![drive_id_filter, kind_str, pattern], map_item)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Returns only `ROXIF001` Protected items for local client-side Vault decryption.
    pub fn list_protected_items(&self, drive_id: &str) -> MobileResult<Vec<LocalItemRecord>> {
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM local_items
             WHERE drive_id = ?1 AND is_protected = 1 AND trashed_at_unix IS NULL
             ORDER BY updated_at_unix DESC, id ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![drive_id], map_item)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn set_item_favorite(&self, item_id: &str, favorite: bool) -> MobileResult<()> {
        let affected = self.conn.execute(
            "UPDATE local_items SET favorite = ?1, updated_at_unix = ?2 WHERE id = ?3",
            params![i64::from(favorite), now_unix(), item_id],
        )?;
        if affected == 0 {
            return Err(MobileCoreError::NotFound(format!("item {item_id}")));
        }
        Ok(())
    }

    pub fn rename_item(&self, item_id: &str, new_name: &str) -> MobileResult<()> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() || trimmed.len() > 255 {
            return Err(MobileCoreError::InvalidInput(
                "item name must be between 1 and 255 bytes".to_owned(),
            ));
        }
        let affected = self.conn.execute(
            "UPDATE local_items SET name = ?1, updated_at_unix = ?2 WHERE id = ?3",
            params![trimmed, now_unix(), item_id],
        )?;
        if affected == 0 {
            return Err(MobileCoreError::NotFound(format!("item {item_id}")));
        }
        Ok(())
    }

    pub fn set_item_trashed(&self, item_id: &str, trashed: bool) -> MobileResult<()> {
        let ts = now_unix();
        let trashed_at = if trashed { Some(ts) } else { None };
        let affected = self.conn.execute(
            "UPDATE local_items SET trashed_at_unix = ?1, updated_at_unix = ?2 WHERE id = ?3",
            params![trashed_at, ts, item_id],
        )?;
        if affected == 0 {
            return Err(MobileCoreError::NotFound(format!("item {item_id}")));
        }
        Ok(())
    }

    pub fn delete_item(&self, item_id: &str) -> MobileResult<bool> {
        let affected = self
            .conn
            .execute("DELETE FROM local_items WHERE id = ?1", params![item_id])?;
        Ok(affected > 0)
    }

    pub fn set_item_rating(&self, item_id: &str, rating: Option<u8>) -> MobileResult<()> {
        if let Some(r) = rating
            && !(1..=5).contains(&r)
        {
            return Err(MobileCoreError::InvalidInput(
                "item rating must be between 1 and 5".to_owned(),
            ));
        }
        let affected = self.conn.execute(
            "UPDATE local_items SET rating = ?1, updated_at_unix = ?2 WHERE id = ?3",
            params![rating.map(i64::from), now_unix(), item_id],
        )?;
        if affected == 0 {
            return Err(MobileCoreError::NotFound(format!("item {item_id}")));
        }
        Ok(())
    }

    pub fn record_item_play(&self, item_id: &str) -> MobileResult<u64> {
        let tx_now = now_unix();
        let affected = self.conn.execute(
            "UPDATE local_items SET play_count = play_count + 1, updated_at_unix = ?1 WHERE id = ?2",
            params![tx_now, item_id],
        )?;
        if affected == 0 {
            return Err(MobileCoreError::NotFound(format!("item {item_id}")));
        }
        let count: i64 = self.conn.query_row(
            "SELECT play_count FROM local_items WHERE id = ?1",
            params![item_id],
            |row| row.get(0),
        )?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    pub fn set_item_tags(&mut self, item_id: &str, tags: &[String]) -> MobileResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM local_item_tags WHERE item_id = ?1", params![item_id])?;
        for tag in tags {
            let trimmed = tag.trim();
            if !trimmed.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO local_item_tags (item_id, tag) VALUES (?1, ?2)",
                    params![item_id, trimmed],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_item_tags(&self, item_id: &str) -> MobileResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT tag FROM local_item_tags WHERE item_id = ?1 ORDER BY tag ASC")?;
        let rows = stmt.query_map(params![item_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn create_playlist(&self, id: &str, name: &str, description: &str) -> MobileResult<LocalPlaylistRecord> {
        validate_id(id, "playlist.id")?;
        let ts = now_unix();
        self.conn.execute(
            "INSERT INTO local_playlists (id, name, description, created_at_unix, updated_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, name, description, ts],
        )?;
        Ok(LocalPlaylistRecord {
            id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            created_at_unix: ts,
            updated_at_unix: ts,
        })
    }

    pub fn set_playlist_items(&mut self, playlist_id: &str, item_ids: &[String]) -> MobileResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM local_playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        for (pos, item_id) in item_ids.iter().enumerate() {
            let pos_i64 = to_sql_i64(pos as u64, "playlist position")?;
            tx.execute(
                "INSERT OR IGNORE INTO local_playlist_items (playlist_id, item_id, position)
                 VALUES (?1, ?2, ?3)",
                params![playlist_id, item_id, pos_i64],
            )?;
        }
        tx.execute(
            "UPDATE local_playlists SET updated_at_unix = ?1 WHERE id = ?2",
            params![now_unix(), playlist_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_playlists(&self) -> MobileResult<Vec<LocalPlaylistRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, description, created_at_unix, updated_at_unix
             FROM local_playlists ORDER BY updated_at_unix DESC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(LocalPlaylistRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                created_at_unix: row.get(3)?,
                updated_at_unix: row.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_playlist_items(&self, playlist_id: &str) -> MobileResult<Vec<LocalItemRecord>> {
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM local_items i
             INNER JOIN local_playlist_items p ON p.item_id = i.id
             WHERE p.playlist_id = ?1
             ORDER BY p.position ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![playlist_id], map_item)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn delete_playlist(&self, playlist_id: &str) -> MobileResult<bool> {
        let affected = self
            .conn
            .execute("DELETE FROM local_playlists WHERE id = ?1", params![playlist_id])?;
        Ok(affected > 0)
    }

    pub fn save_playback_state(
        &self,
        current_item_id: Option<&str>,
        position_ms: u64,
        queue: &[String],
    ) -> MobileResult<()> {
        let pos = to_sql_i64(position_ms, "position_ms")?;
        let queue_json = serde_json::to_string(queue)?;
        self.conn.execute(
            "INSERT INTO playback_state (id, current_item_id, position_ms, queue_json, updated_at_unix)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                current_item_id = excluded.current_item_id,
                position_ms = excluded.position_ms,
                queue_json = excluded.queue_json,
                updated_at_unix = excluded.updated_at_unix",
            params![current_item_id, pos, queue_json, now_unix()],
        )?;
        Ok(())
    }

    pub fn load_playback_state(&self) -> MobileResult<Option<PlaybackStateRecord>> {
        let row: Option<(Option<String>, i64, String, i64)> = self
            .conn
            .query_row(
                "SELECT current_item_id, position_ms, queue_json, updated_at_unix
                 FROM playback_state WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        match row {
            Some((current_item_id, pos_ms, queue_json, updated_at_unix)) => {
                let queue: Vec<String> = serde_json::from_str(&queue_json)?;
                Ok(Some(PlaybackStateRecord {
                    current_item_id,
                    position_ms: u64::try_from(pos_ms).unwrap_or(0),
                    queue,
                    updated_at_unix,
                }))
            }
            None => Ok(None),
        }
    }

    pub fn save_server_link(&self, server_url: &str, user_id: &str, token_keystore_alias: &str) -> MobileResult<()> {
        validate_id(user_id, "user_id")?;
        validate_keystore_alias(token_keystore_alias)?;
        self.conn.execute(
            "INSERT INTO server_link_state (id, server_url, user_id, token_keystore_alias, connected_at_unix)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                server_url = excluded.server_url,
                user_id = excluded.user_id,
                token_keystore_alias = excluded.token_keystore_alias,
                connected_at_unix = excluded.connected_at_unix",
            params![server_url, user_id, token_keystore_alias, now_unix()],
        )?;
        Ok(())
    }

    pub fn load_server_link(&self) -> MobileResult<Option<ServerLinkRecord>> {
        self.conn
            .query_row(
                "SELECT server_url, user_id, token_keystore_alias, connected_at_unix
                 FROM server_link_state WHERE id = 1",
                [],
                |row| {
                    Ok(ServerLinkRecord {
                        server_url: row.get(0)?,
                        user_id: row.get(1)?,
                        token_keystore_alias: row.get(2)?,
                        connected_at_unix: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// Mode B disconnect clears ONLY the optional server link and remote mirror without touching local drives or data.
    pub fn disconnect_server_link(&self) -> MobileResult<bool> {
        self.conn.execute("DELETE FROM sync_cursor_state", [])?;
        self.conn.execute("DELETE FROM remote_catalog_mirror", [])?;
        self.conn.execute("DELETE FROM billing_entitlement_cache", [])?;
        let affected = self.conn.execute("DELETE FROM server_link_state WHERE id = 1", [])?;
        Ok(affected > 0)
    }

    pub fn save_cached_entitlements(&self, ent: &crate::billing::CachedBillingEntitlements) -> MobileResult<()> {
        let tier = roxifile_core::billing::PlanTier::parse(&ent.plan_tier)
            .ok_or_else(|| MobileCoreError::InvalidInput("invalid plan tier".to_owned()))?;
        let edge_i64 = i64::try_from(ent.s3_edge_storage_bytes)
            .map_err(|_| MobileCoreError::InvalidInput("s3_edge_storage_bytes overflow".to_owned()))?;
        let credits_i64 = i64::try_from(ent.ai_credits_balance)
            .map_err(|_| MobileCoreError::InvalidInput("ai_credits_balance overflow".to_owned()))?;
        self.conn.execute(
            "INSERT INTO billing_entitlement_cache (
                id, plan_tier, subscription_status, s3_edge_storage_bytes, ai_credits_balance,
                music_pro_features, always_on_cloud_share_bridge, cross_device_sync,
                managed_wan_mesh_relay, workspaces_rbac_and_encrypted,
                hosted_ai_and_mcp, gates_enforced,
                zero_privacy_penalty_guaranteed, updated_at_unix
             ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12)
             ON CONFLICT(id) DO UPDATE SET
                plan_tier = excluded.plan_tier,
                subscription_status = excluded.subscription_status,
                s3_edge_storage_bytes = excluded.s3_edge_storage_bytes,
                ai_credits_balance = excluded.ai_credits_balance,
                music_pro_features = excluded.music_pro_features,
                always_on_cloud_share_bridge = excluded.always_on_cloud_share_bridge,
                cross_device_sync = excluded.cross_device_sync,
                managed_wan_mesh_relay = excluded.managed_wan_mesh_relay,
                workspaces_rbac_and_encrypted = excluded.workspaces_rbac_and_encrypted,
                hosted_ai_and_mcp = excluded.hosted_ai_and_mcp,
                gates_enforced = excluded.gates_enforced,
                zero_privacy_penalty_guaranteed = 1,
                updated_at_unix = excluded.updated_at_unix",
            params![
                tier.as_str(),
                ent.subscription_status,
                edge_i64,
                credits_i64,
                i64::from(ent.music_pro_features),
                i64::from(ent.always_on_cloud_share_bridge),
                i64::from(ent.cross_device_sync),
                i64::from(ent.managed_wan_mesh_relay),
                i64::from(ent.workspaces_rbac_and_encrypted),
                i64::from(ent.hosted_ai_and_mcp),
                i64::from(ent.gates_enforced),
                ent.updated_at_unix,
            ],
        )?;
        Ok(())
    }

    pub fn load_cached_entitlements(&self) -> MobileResult<crate::billing::CachedBillingEntitlements> {
        let row = self
            .conn
            .query_row(
                "SELECT plan_tier, subscription_status, s3_edge_storage_bytes, ai_credits_balance,
                        music_pro_features, always_on_cloud_share_bridge, cross_device_sync,
                        managed_wan_mesh_relay, workspaces_rbac_and_encrypted,
                        hosted_ai_and_mcp, gates_enforced,
                        zero_privacy_penalty_guaranteed, updated_at_unix
                 FROM billing_entitlement_cache WHERE id = 1",
                [],
                |r| {
                    Ok(crate::billing::CachedBillingEntitlements {
                        plan_tier: r.get(0)?,
                        subscription_status: r.get(1)?,
                        s3_edge_storage_bytes: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                        ai_credits_balance: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
                        music_pro_features: r.get::<_, i64>(4)? != 0,
                        always_on_cloud_share_bridge: r.get::<_, i64>(5)? != 0,
                        cross_device_sync: r.get::<_, i64>(6)? != 0,
                        managed_wan_mesh_relay: r.get::<_, i64>(7)? != 0,
                        workspaces_rbac_and_encrypted: r.get::<_, i64>(8)? != 0,
                        hosted_ai_and_mcp: r.get::<_, i64>(9)? != 0,
                        gates_enforced: r.get::<_, i64>(10)? != 0,
                        zero_privacy_penalty_guaranteed: r.get::<_, i64>(11)? != 0,
                        updated_at_unix: r.get(12)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or_else(|| crate::billing::CachedBillingEntitlements::standalone_free(now_unix())))
    }

    pub fn load_sync_cursor(&self) -> MobileResult<SyncCursorRecord> {
        let row = self
            .conn
            .query_row(
                "SELECT catalog_cursor_unix, playback_revision, last_synced_at_unix, last_device_label
                 FROM sync_cursor_state WHERE id = 1",
                [],
                |r| {
                    Ok(SyncCursorRecord {
                        catalog_cursor_unix: r.get(0)?,
                        playback_revision: r.get(1)?,
                        last_synced_at_unix: r.get(2)?,
                        last_device_label: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or(SyncCursorRecord {
            catalog_cursor_unix: 0,
            playback_revision: 0,
            last_synced_at_unix: 0,
            last_device_label: String::new(),
        }))
    }

    pub fn apply_remote_sync_delta(
        &self,
        next_cursor_unix: i64,
        changes: &[RemoteSyncChange],
        device_label: &str,
    ) -> MobileResult<SyncApplySummary> {
        if next_cursor_unix < 0 {
            return Err(MobileCoreError::InvalidInput(
                "next_cursor_unix must be non-negative".to_owned(),
            ));
        }
        let clean_label: String = device_label.trim().chars().take(120).collect();
        let tx = self.conn.unchecked_transaction()?;
        let existing_cursor: i64 = tx
            .query_row(
                "SELECT catalog_cursor_unix FROM sync_cursor_state WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let existing_playback_rev: i64 = tx
            .query_row(
                "SELECT playback_revision FROM sync_cursor_state WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let mut cursor = existing_cursor.max(next_cursor_unix);

        for change in changes {
            validate_id(&change.remote_id, "remote_id")?;
            if !matches!(change.kind.as_str(), "file" | "directory") {
                return Err(MobileCoreError::InvalidInput(format!(
                    "unsupported remote sync kind: {}",
                    change.kind
                )));
            }
            if change.updated_at_unix > cursor {
                cursor = change.updated_at_unix;
            }
            let size_i64 = change.size_bytes.as_deref().and_then(|s| s.parse::<i64>().ok());
            tx.execute(
                "INSERT INTO remote_catalog_mirror (
                    remote_id, kind, parent_remote_id, name, size_bytes, sha256_hex, metadata_revision, trashed, updated_at_unix
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(remote_id) DO UPDATE SET
                    kind = excluded.kind,
                    parent_remote_id = excluded.parent_remote_id,
                    name = excluded.name,
                    size_bytes = excluded.size_bytes,
                    sha256_hex = excluded.sha256_hex,
                    metadata_revision = excluded.metadata_revision,
                    trashed = excluded.trashed,
                    updated_at_unix = excluded.updated_at_unix",
                params![
                    change.remote_id,
                    change.kind,
                    change.parent_remote_id,
                    change.name,
                    size_i64,
                    change.sha256_hex,
                    change.metadata_revision,
                    i64::from(change.trashed),
                    change.updated_at_unix,
                ],
            )?;
        }

        tx.execute(
            "INSERT INTO sync_cursor_state (id, catalog_cursor_unix, playback_revision, last_synced_at_unix, last_device_label)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                catalog_cursor_unix = excluded.catalog_cursor_unix,
                playback_revision = excluded.playback_revision,
                last_synced_at_unix = excluded.last_synced_at_unix,
                last_device_label = excluded.last_device_label",
            params![cursor, existing_playback_rev, now_unix(), clean_label],
        )?;

        let total: i64 = tx.query_row("SELECT COUNT(*) FROM remote_catalog_mirror", [], |r| r.get(0))?;
        tx.commit()?;
        Ok(SyncApplySummary {
            applied_count: changes.len(),
            next_cursor_unix: cursor,
            mirror_total_count: usize::try_from(total).unwrap_or(0),
        })
    }

    pub fn list_remote_catalog_mirror(&self, include_trashed: bool) -> MobileResult<Vec<RemoteSyncChange>> {
        let sql = if include_trashed {
            "SELECT remote_id, kind, parent_remote_id, name, size_bytes, sha256_hex, metadata_revision, trashed, updated_at_unix
             FROM remote_catalog_mirror ORDER BY updated_at_unix DESC, remote_id ASC"
        } else {
            "SELECT remote_id, kind, parent_remote_id, name, size_bytes, sha256_hex, metadata_revision, trashed, updated_at_unix
             FROM remote_catalog_mirror WHERE trashed = 0 ORDER BY updated_at_unix DESC, remote_id ASC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            let size: Option<i64> = r.get(4)?;
            let trashed: i64 = r.get(7)?;
            Ok(RemoteSyncChange {
                remote_id: r.get(0)?,
                kind: r.get(1)?,
                parent_remote_id: r.get(2)?,
                name: r.get(3)?,
                size_bytes: size.map(|v| v.to_string()),
                sha256_hex: r.get(5)?,
                metadata_revision: r.get(6)?,
                trashed: trashed != 0,
                updated_at_unix: r.get(8)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn reconcile_playback_resume(
        &self,
        remote_track_identity: Option<&str>,
        remote_position_ms: u64,
        remote_queue: &[String],
        remote_revision: i64,
        remote_updated_at_unix: i64,
    ) -> MobileResult<PlaybackSyncDecision> {
        let cursor = self.load_sync_cursor()?;
        let local = self.load_playback_state()?;

        if remote_revision > cursor.playback_revision
            && local
                .as_ref()
                .is_none_or(|pb| remote_updated_at_unix >= pb.updated_at_unix)
        {
            self.save_playback_state(remote_track_identity, remote_position_ms, remote_queue)?;
            self.mark_playback_revision(remote_revision, &cursor.last_device_label)?;
            return Ok(PlaybackSyncDecision {
                action: PlaybackSyncAction::AdoptedRemote,
                current_item_id: remote_track_identity.map(str::to_owned),
                position_ms: remote_position_ms,
                queue: remote_queue.to_vec(),
                revision: remote_revision,
            });
        }

        if let Some(pb) = local {
            let differs = pb.current_item_id.as_deref() != remote_track_identity
                || pb.position_ms != remote_position_ms
                || pb.queue != remote_queue;
            if differs {
                return Ok(PlaybackSyncDecision {
                    action: PlaybackSyncAction::PushLocal,
                    current_item_id: pb.current_item_id,
                    position_ms: pb.position_ms,
                    queue: pb.queue,
                    revision: cursor.playback_revision.max(remote_revision),
                });
            }
            return Ok(PlaybackSyncDecision {
                action: PlaybackSyncAction::UpToDate,
                current_item_id: pb.current_item_id,
                position_ms: pb.position_ms,
                queue: pb.queue,
                revision: cursor.playback_revision.max(remote_revision),
            });
        }

        Ok(PlaybackSyncDecision {
            action: PlaybackSyncAction::UpToDate,
            current_item_id: remote_track_identity.map(str::to_owned),
            position_ms: remote_position_ms,
            queue: remote_queue.to_vec(),
            revision: cursor.playback_revision.max(remote_revision),
        })
    }

    pub fn mark_playback_revision(&self, revision: i64, device_label: &str) -> MobileResult<()> {
        if revision < 0 {
            return Err(MobileCoreError::InvalidInput(
                "revision must be non-negative".to_owned(),
            ));
        }
        let clean_label: String = device_label.trim().chars().take(120).collect();
        self.conn.execute(
            "INSERT INTO sync_cursor_state (id, catalog_cursor_unix, playback_revision, last_synced_at_unix, last_device_label)
             VALUES (1, 0, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
                playback_revision = MAX(sync_cursor_state.playback_revision, excluded.playback_revision),
                last_synced_at_unix = excluded.last_synced_at_unix,
                last_device_label = excluded.last_device_label",
            params![revision, now_unix(), clean_label],
        )?;
        Ok(())
    }

    pub fn record_listening_event(
        &self,
        item_id: &str,
        listened_secs: u64,
        duration_secs: Option<u64>,
        hour_of_day: u8,
        played_at_unix: Option<i64>,
    ) -> MobileResult<ListeningEventResult> {
        validate_id(item_id, "item_id")?;
        if hour_of_day > 23 {
            return Err(MobileCoreError::InvalidInput(
                "hour_of_day must be between 0 and 23".to_owned(),
            ));
        }
        let completed = duration_secs.is_some_and(|d| d > 0 && u128::from(listened_secs) * 100 >= u128::from(d) * 85);
        let skipped_early = listened_secs < 3 && !completed;
        let ts = played_at_unix.unwrap_or_else(now_unix);
        let listened_i64 = to_sql_i64(listened_secs, "listened_secs")?;
        let duration_i64 = duration_secs.map(|d| to_sql_i64(d, "duration_secs")).transpose()?;

        let tx = self.conn.unchecked_transaction()?;
        let sql = format!(
            "UPDATE local_items SET play_count = play_count + ?1, updated_at_unix = ?2
             WHERE id = ?3 AND {RECOMMENDABLE_AUDIO} RETURNING play_count"
        );
        let total_plays: i64 = tx
            .query_row(&sql, params![!skipped_early, ts, item_id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| MobileCoreError::NotFound("No eligible audio item".to_owned()))?;
        tx.execute(
            "INSERT INTO local_listening_events (
                item_id, listened_secs, duration_secs, completed, skipped_early, hour_of_day, played_at_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                item_id,
                listened_i64,
                duration_i64,
                completed,
                skipped_early,
                hour_of_day,
                ts
            ],
        )?;
        tx.commit()?;

        Ok(ListeningEventResult {
            item_id: item_id.to_owned(),
            completed,
            skipped_early,
            total_plays: total_plays as u64,
        })
    }

    pub(crate) fn load_audio_listening_stats(&self) -> MobileResult<HashMap<String, ItemListeningStats>> {
        let sql = format!(
            "SELECT item_id, sum(completed), sum(skipped_early), max(played_at_unix),
                    sum(completed AND hour_of_day BETWEEN 5 AND 11),
                    sum(completed AND hour_of_day BETWEEN 12 AND 16),
                    sum(completed AND hour_of_day BETWEEN 17 AND 21),
                    sum(completed AND (hour_of_day < 5 OR hour_of_day > 21))
             FROM local_listening_events
             WHERE item_id IN (SELECT id FROM local_items WHERE {RECOMMENDABLE_AUDIO})
             GROUP BY item_id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                ItemListeningStats {
                    completed_count: r.get::<_, i64>(1)? as u64,
                    early_skip_count: r.get::<_, i64>(2)? as u64,
                    last_played_at_unix: r.get(3)?,
                    hour_completed_counts: [
                        r.get::<_, i64>(4)? as u64,
                        r.get::<_, i64>(5)? as u64,
                        r.get::<_, i64>(6)? as u64,
                        r.get::<_, i64>(7)? as u64,
                    ],
                },
            ))
        })?;
        rows.collect::<Result<_, _>>().map_err(Into::into)
    }

    pub(crate) fn audio_tags(&self) -> MobileResult<HashMap<String, Vec<String>>> {
        let sql = format!(
            "SELECT item_id, tag FROM local_item_tags
             WHERE item_id IN (SELECT id FROM local_items WHERE {RECOMMENDABLE_AUDIO})
             ORDER BY item_id, tag"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        let mut tags = HashMap::<String, Vec<String>>::new();
        while let Some(row) = rows.next()? {
            tags.entry(row.get(0)?).or_default().push(row.get(1)?);
        }
        Ok(tags)
    }

    pub(crate) fn list_non_protected_audio_items(&self) -> MobileResult<Vec<LocalItemRecord>> {
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM local_items WHERE {RECOMMENDABLE_AUDIO}
             ORDER BY updated_at_unix DESC, id ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_item)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn upsert_cache_entry(&self, entry: &OfflineCacheEntry) -> MobileResult<()> {
        let size_i64 = to_sql_i64(entry.size_bytes, "cache entry size_bytes")?;
        self.conn.execute(
            "INSERT INTO offline_cache_entries (
                cache_key, owner_scope, kind, blob_name, size_bytes, sha256_hex, pinned, created_at_unix, last_accessed_at_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(owner_scope, cache_key) DO UPDATE SET
                kind = excluded.kind,
                blob_name = excluded.blob_name,
                size_bytes = excluded.size_bytes,
                sha256_hex = excluded.sha256_hex,
                pinned = excluded.pinned,
                last_accessed_at_unix = excluded.last_accessed_at_unix",
            params![
                entry.cache_key,
                entry.owner_scope,
                entry.kind.as_str(),
                entry.blob_name,
                size_i64,
                entry.sha256_hex,
                i64::from(entry.pinned),
                entry.created_at_unix,
                entry.last_accessed_at_unix,
            ],
        )?;
        Ok(())
    }

    pub(crate) fn get_cache_entry(
        &self,
        owner_scope: &str,
        cache_key: &str,
    ) -> MobileResult<Option<OfflineCacheEntry>> {
        self.conn
            .query_row(
                "SELECT cache_key, owner_scope, kind, blob_name, size_bytes, sha256_hex, pinned, created_at_unix, last_accessed_at_unix
                 FROM offline_cache_entries WHERE owner_scope = ?1 AND cache_key = ?2",
                params![owner_scope, cache_key],
                map_cache_entry,
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn list_cache_entries(&self) -> MobileResult<Vec<OfflineCacheEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT cache_key, owner_scope, kind, blob_name, size_bytes, sha256_hex, pinned, created_at_unix, last_accessed_at_unix
             FROM offline_cache_entries ORDER BY last_accessed_at_unix ASC, owner_scope ASC, cache_key ASC",
        )?;
        let rows = stmt.query_map([], map_cache_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn list_unpinned_eviction_candidates(
        &self,
        exclude_owner: &str,
        exclude_key: &str,
    ) -> MobileResult<Vec<OfflineCacheEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT cache_key, owner_scope, kind, blob_name, size_bytes, sha256_hex, pinned, created_at_unix, last_accessed_at_unix
             FROM offline_cache_entries
             WHERE pinned = 0 AND NOT (owner_scope = ?1 AND cache_key = ?2)
             ORDER BY last_accessed_at_unix ASC, created_at_unix ASC",
        )?;
        let rows = stmt.query_map(params![exclude_owner, exclude_key], map_cache_entry)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn touch_cache_entry(
        &self,
        owner_scope: &str,
        cache_key: &str,
        accessed_at_unix: i64,
    ) -> MobileResult<()> {
        self.conn.execute(
            "UPDATE offline_cache_entries SET last_accessed_at_unix = ?1
             WHERE owner_scope = ?2 AND cache_key = ?3",
            params![accessed_at_unix, owner_scope, cache_key],
        )?;
        Ok(())
    }

    pub(crate) fn set_cache_entry_pinned(
        &self,
        owner_scope: &str,
        cache_key: &str,
        pinned: bool,
    ) -> MobileResult<bool> {
        let affected = self.conn.execute(
            "UPDATE offline_cache_entries SET pinned = ?1
             WHERE owner_scope = ?2 AND cache_key = ?3",
            params![i64::from(pinned), owner_scope, cache_key],
        )?;
        Ok(affected > 0)
    }

    pub(crate) fn delete_cache_entry(
        &self,
        owner_scope: &str,
        cache_key: &str,
    ) -> MobileResult<Option<OfflineCacheEntry>> {
        let existing = self.get_cache_entry(owner_scope, cache_key)?;
        if existing.is_some() {
            self.conn.execute(
                "DELETE FROM offline_cache_entries WHERE owner_scope = ?1 AND cache_key = ?2",
                params![owner_scope, cache_key],
            )?;
        }
        Ok(existing)
    }

    pub(crate) fn total_cache_bytes(&self) -> MobileResult<(u64, u64, usize)> {
        let row: (i64, i64, i64) = self.conn.query_row(
            "SELECT
                COALESCE(SUM(size_bytes), 0),
                COALESCE(SUM(CASE WHEN pinned = 1 THEN size_bytes ELSE 0 END), 0),
                COUNT(*)
             FROM offline_cache_entries",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok((
            u64::try_from(row.0).unwrap_or(0),
            u64::try_from(row.1).unwrap_or(0),
            usize::try_from(row.2).unwrap_or(0),
        ))
    }

    pub fn compute_local_listening_wrapped(
        &self,
        period_raw: &str,
        year: i32,
        month_opt: Option<u32>,
        locale: &str,
    ) -> MobileResult<LocalListeningWrapped> {
        use roxifile_core::music::{WrappedCardData, WrappedPeriodKind, WrappedStatItem, render_wrapped_card_svg};

        let period = WrappedPeriodKind::parse(period_raw)
            .ok_or_else(|| MobileCoreError::InvalidInput("period must be 'monthly' or 'yearly'".to_owned()))?;
        if !(2020..=2100).contains(&year) {
            return Err(MobileCoreError::InvalidInput(
                "year must be between 2020 and 2100".to_owned(),
            ));
        }
        let month = match period {
            WrappedPeriodKind::Monthly => {
                let m = month_opt.unwrap_or(1);
                if !(1..=12).contains(&m) {
                    return Err(MobileCoreError::InvalidInput(
                        "month must be between 1 and 12".to_owned(),
                    ));
                }
                Some(m)
            }
            WrappedPeriodKind::Yearly => None,
        };

        let (start_unix, end_unix) = match month {
            Some(m) => {
                let (ny, nm) = if m == 12 { (year + 1, 1) } else { (year, m + 1) };
                (
                    days_from_civil(year, m, 1) * 86_400,
                    days_from_civil(ny, nm, 1) * 86_400,
                )
            }
            None => (
                days_from_civil(year, 1, 1) * 86_400,
                days_from_civil(year + 1, 1, 1) * 86_400,
            ),
        };

        let is_fa = locale.trim().to_ascii_lowercase().starts_with("fa");
        let period_label = match month {
            Some(m) => format!("{year}-{m:02}"),
            None => year.to_string(),
        };

        let mut stmt = self.conn.prepare(
            "SELECT e.item_id, e.listened_secs, e.completed, e.hour_of_day,
                    i.name, i.artist, i.is_protected
             FROM local_listening_events e
             JOIN local_items i ON i.id = e.item_id
             WHERE e.played_at_unix >= ?1 AND e.played_at_unix < ?2",
        )?;

        let mut total_plays: i64 = 0;
        let mut total_secs: i64 = 0;
        let mut completed_plays: i64 = 0;
        let mut excluded_protected_count: i64 = 0;
        let mut unique_ids = std::collections::HashSet::<String>::new();
        let mut hour_counts = [0i64; 24];
        let mut artist_counts: HashMap<String, i64> = HashMap::new();
        let mut track_counts: HashMap<String, (String, Option<String>, i64)> = HashMap::new();

        let rows = stmt.query_map(params![start_unix, end_unix], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)? != 0,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)? != 0,
            ))
        })?;

        for row in rows {
            let (item_id, secs, completed, hour, name, artist, is_protected) = row?;
            if is_protected || name.to_ascii_lowercase().ends_with(".roxif") {
                excluded_protected_count = excluded_protected_count.saturating_add(1);
                continue;
            }
            total_plays = total_plays.saturating_add(1);
            total_secs = total_secs.saturating_add(secs.max(0));
            if completed {
                completed_plays = completed_plays.saturating_add(1);
            }
            unique_ids.insert(item_id.clone());
            if (0..24).contains(&hour) {
                hour_counts[hour as usize] = hour_counts[hour as usize].saturating_add(1);
            }
            let clean_artist = artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            if let Some(ref a) = clean_artist {
                *artist_counts.entry(a.clone()).or_insert(0) += 1;
            }
            let entry = track_counts.entry(item_id).or_insert((name, clean_artist, 0));
            entry.2 = entry.2.saturating_add(1);
        }

        let peak_hour_utc = hour_counts
            .iter()
            .enumerate()
            .filter(|(_, c)| **c > 0)
            .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(h, _)| h as u8);

        let mut top_artists: Vec<WrappedStatItem> = artist_counts
            .into_iter()
            .map(|(label, plays)| WrappedStatItem {
                label,
                sublabel: None,
                plays,
            })
            .collect();
        top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.label.cmp(&b.label)));
        top_artists.truncate(5);

        let mut top_tracks: Vec<WrappedStatItem> = track_counts
            .into_values()
            .map(|(label, sublabel, plays)| WrappedStatItem { label, sublabel, plays })
            .collect();
        top_tracks.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.label.cmp(&b.label)));
        top_tracks.truncate(5);

        let unique_tracks = i64::try_from(unique_ids.len()).unwrap_or(0);
        let total_listened_minutes = total_secs / 60;
        let completion_rate_pct = if total_plays > 0 {
            completed_plays.saturating_mul(100) / total_plays
        } else {
            0
        };

        let card_svg = render_wrapped_card_svg(
            &WrappedCardData {
                period_kind: period,
                period_label: period_label.clone(),
                total_plays,
                total_listened_minutes,
                unique_tracks,
                completion_rate_pct,
                peak_hour_utc,
                top_artists: top_artists.clone(),
                top_genres: Vec::new(),
                top_tracks: top_tracks.clone(),
            },
            if is_fa { "fa" } else { "en" },
        );

        Ok(LocalListeningWrapped {
            period_kind: period.as_str().to_owned(),
            year,
            month,
            period_label,
            total_plays,
            total_listened_minutes,
            unique_tracks,
            completion_rate_pct,
            peak_hour_utc,
            excluded_protected_count,
            top_artists,
            top_tracks,
            card_svg,
        })
    }
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(m);
    let d = u64::from(d);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalListeningWrapped {
    pub period_kind: String,
    pub year: i32,
    pub month: Option<u32>,
    pub period_label: String,
    pub total_plays: i64,
    pub total_listened_minutes: i64,
    pub unique_tracks: i64,
    pub completion_rate_pct: i64,
    pub peak_hour_utc: Option<u8>,
    pub excluded_protected_count: i64,
    pub top_artists: Vec<roxifile_core::music::WrappedStatItem>,
    pub top_tracks: Vec<roxifile_core::music::WrappedStatItem>,
    pub card_svg: String,
}

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use roxifile_mesh_core::power::DevicePowerState;

use crate::MobileCore;
use crate::billing::{
    CachedBillingEntitlements, MobileBillingPolicy, resolve_mobile_billing_policy as core_resolve_mobile_billing_policy,
};
use crate::budget::{MobilePlatform, MobileWorkload};
use crate::catalog::{
    ListeningEventResult, LocalDriveKind, LocalDriveRecord, LocalFolderRecord, LocalItemKind, LocalItemRecord,
    LocalPlaylistRecord, OfflineAssetKind, OfflineCacheEntry, PlaybackStateRecord, PlaybackSyncAction,
    PlaybackSyncDecision, RemoteSyncChange, ServerLinkRecord, SyncApplySummary, SyncCursorRecord, now_unix,
};
use crate::error::MobileCoreError;
use crate::lan_p2p::{
    DirectLanReceiver, detect_lan_ip, generate_lan_ticket_secret, generate_lan_transfer_id, send_direct_lan_file,
};
use crate::mtproto::{MOBILE_DEVICE_MODEL, MobileProxyRoute};
use crate::offline_cache::{CacheUsage, ReconcileReport};
use crate::recommendations::{
    OnDeviceMix, PseudonymousTasteSignal, RecommendedTrack,
    build_pseudonymous_taste_signals as core_build_pseudonymous_taste_signals,
    compute_on_device_mixes as core_compute_on_device_mixes,
};
use crate::sharing::{
    ChannelReferenceTarget, ShareDeliveryContext, ShareDeliveryPath, ShareDeliveryPlan, SharePathOption,
    build_channel_reference_uri as core_build_channel_reference_uri,
    parse_channel_reference_uri as core_parse_channel_reference_uri, plan_four_path_share as core_plan_four_path_share,
};
use crate::vault::{
    KeyWrap, MetadataEnvelope, ProtectedMetadata, RecoveryKit, VaultContext, VaultEnvelope, VaultScope,
    change_vault_password, create_recovery_kit, create_vault, decrypt_contents, decrypt_metadata, decrypt_stream,
    encrypt_contents, encrypt_metadata, encrypt_stream, read_recovery_kit, unlock_vault, unlock_vault_with_recovery,
};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{detail}")]
    Crypto { detail: String },
    #[error("{detail}")]
    InvalidInput { detail: String },
    #[error("cache budget exceeded: need {required_bytes}, available {available_bytes}")]
    BudgetExceeded { required_bytes: u64, available_bytes: u64 },
    #[error("{detail}")]
    PowerPolicyBlocked { detail: String },
    #[error("integrity mismatch: expected {expected}, got {actual}")]
    IntegrityMismatch { expected: String, actual: String },
    #[error("{detail}")]
    NotFound { detail: String },
    #[error("{detail}")]
    Storage { detail: String },
}

impl From<MobileCoreError> for FfiError {
    fn from(err: MobileCoreError) -> Self {
        match err {
            MobileCoreError::Crypto(detail) => Self::Crypto { detail },
            MobileCoreError::InvalidInput(detail) => Self::InvalidInput { detail },
            MobileCoreError::BudgetExceeded {
                required_bytes,
                available_bytes,
            } => Self::BudgetExceeded {
                required_bytes,
                available_bytes,
            },
            MobileCoreError::PowerPolicyBlocked(detail) => Self::PowerPolicyBlocked { detail },
            MobileCoreError::IntegrityMismatch { expected, actual } => Self::IntegrityMismatch { expected, actual },
            MobileCoreError::NotFound(detail) => Self::NotFound { detail },
            other => Self::Storage {
                detail: other.to_string(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiPlatform {
    Android,
    Ios,
}

impl From<FfiPlatform> for MobilePlatform {
    fn from(value: FfiPlatform) -> Self {
        match value {
            FfiPlatform::Android => Self::Android,
            FfiPlatform::Ios => Self::Ios,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiWorkload {
    InteractivePlayback,
    UserDownload,
    CameraBackup,
    OfflinePlaylistSync,
    MeshLanTransfer,
    MeshBackgroundHost,
}

impl From<FfiWorkload> for MobileWorkload {
    fn from(value: FfiWorkload) -> Self {
        match value {
            FfiWorkload::InteractivePlayback => Self::InteractivePlayback,
            FfiWorkload::UserDownload => Self::UserDownload,
            FfiWorkload::CameraBackup => Self::CameraBackup,
            FfiWorkload::OfflinePlaylistSync => Self::OfflinePlaylistSync,
            FfiWorkload::MeshLanTransfer => Self::MeshLanTransfer,
            FfiWorkload::MeshBackgroundHost => Self::MeshBackgroundHost,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiPowerState {
    pub on_wifi: bool,
    pub battery_percent: u8,
    pub charging: bool,
    pub active_transfers: u32,
}

impl From<FfiPowerState> for DevicePowerState {
    fn from(value: FfiPowerState) -> Self {
        Self {
            on_wifi: value.on_wifi,
            battery_percent: value.battery_percent,
            charging: value.charging,
            active_transfers: value.active_transfers as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiDriveKind {
    PersonalAccount,
    BotToken,
    PrivateChannel,
    MeshPeer,
    LocalFolder,
}

impl From<FfiDriveKind> for LocalDriveKind {
    fn from(value: FfiDriveKind) -> Self {
        match value {
            FfiDriveKind::PersonalAccount => Self::PersonalAccount,
            FfiDriveKind::BotToken => Self::BotToken,
            FfiDriveKind::PrivateChannel => Self::PrivateChannel,
            FfiDriveKind::MeshPeer => Self::MeshPeer,
            FfiDriveKind::LocalFolder => Self::LocalFolder,
        }
    }
}

impl From<LocalDriveKind> for FfiDriveKind {
    fn from(value: LocalDriveKind) -> Self {
        match value {
            LocalDriveKind::PersonalAccount => Self::PersonalAccount,
            LocalDriveKind::BotToken => Self::BotToken,
            LocalDriveKind::PrivateChannel => Self::PrivateChannel,
            LocalDriveKind::MeshPeer => Self::MeshPeer,
            LocalDriveKind::LocalFolder => Self::LocalFolder,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiDrive {
    pub id: String,
    pub kind: FfiDriveKind,
    pub label: String,
    pub session_label: String,
    pub keystore_alias: String,
    pub telegram_peer_id: Option<String>,
    pub proxy_url: Option<String>,
    pub enabled: bool,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

impl From<FfiDrive> for LocalDriveRecord {
    fn from(d: FfiDrive) -> Self {
        Self {
            id: d.id,
            kind: d.kind.into(),
            label: d.label,
            session_label: d.session_label,
            keystore_alias: d.keystore_alias,
            telegram_peer_id: d.telegram_peer_id,
            proxy_url: d.proxy_url,
            enabled: d.enabled,
            created_at_unix: d.created_at_unix,
            updated_at_unix: d.updated_at_unix,
        }
    }
}

impl From<LocalDriveRecord> for FfiDrive {
    fn from(d: LocalDriveRecord) -> Self {
        Self {
            id: d.id,
            kind: d.kind.into(),
            label: d.label,
            session_label: d.session_label,
            keystore_alias: d.keystore_alias,
            telegram_peer_id: d.telegram_peer_id,
            proxy_url: d.proxy_url,
            enabled: d.enabled,
            created_at_unix: d.created_at_unix,
            updated_at_unix: d.updated_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiFolder {
    pub id: String,
    pub drive_id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

impl From<FfiFolder> for LocalFolderRecord {
    fn from(f: FfiFolder) -> Self {
        Self {
            id: f.id,
            drive_id: f.drive_id,
            parent_id: f.parent_id,
            name: f.name,
            created_at_unix: f.created_at_unix,
            updated_at_unix: f.updated_at_unix,
        }
    }
}

impl From<LocalFolderRecord> for FfiFolder {
    fn from(f: LocalFolderRecord) -> Self {
        Self {
            id: f.id,
            drive_id: f.drive_id,
            parent_id: f.parent_id,
            name: f.name,
            created_at_unix: f.created_at_unix,
            updated_at_unix: f.updated_at_unix,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiItemKind {
    File,
    Audio,
    Image,
    Video,
}

impl From<FfiItemKind> for LocalItemKind {
    fn from(value: FfiItemKind) -> Self {
        match value {
            FfiItemKind::File => Self::File,
            FfiItemKind::Audio => Self::Audio,
            FfiItemKind::Image => Self::Image,
            FfiItemKind::Video => Self::Video,
        }
    }
}

impl From<LocalItemKind> for FfiItemKind {
    fn from(value: LocalItemKind) -> Self {
        match value {
            LocalItemKind::File => Self::File,
            LocalItemKind::Audio => Self::Audio,
            LocalItemKind::Image => Self::Image,
            LocalItemKind::Video => Self::Video,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiItem {
    pub id: String,
    pub drive_id: String,
    pub folder_id: Option<String>,
    pub kind: FfiItemKind,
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

impl From<FfiItem> for LocalItemRecord {
    fn from(i: FfiItem) -> Self {
        Self {
            id: i.id,
            drive_id: i.drive_id,
            folder_id: i.folder_id,
            kind: i.kind.into(),
            name: i.name,
            mime_type: i.mime_type,
            size_bytes: i.size_bytes,
            sha256_hex: i.sha256_hex,
            is_protected: i.is_protected,
            protected_header_b64: i.protected_header_b64,
            protected_metadata_json: i.protected_metadata_json,
            remote_locator_json: i.remote_locator_json,
            favorite: i.favorite,
            rating: i.rating,
            play_count: i.play_count,
            duration_secs: i.duration_secs,
            artist: i.artist,
            album: i.album,
            captured_at_unix: i.captured_at_unix,
            created_at_unix: i.created_at_unix,
            updated_at_unix: i.updated_at_unix,
            trashed_at_unix: i.trashed_at_unix,
        }
    }
}

impl From<LocalItemRecord> for FfiItem {
    fn from(i: LocalItemRecord) -> Self {
        Self {
            id: i.id,
            drive_id: i.drive_id,
            folder_id: i.folder_id,
            kind: i.kind.into(),
            name: i.name,
            mime_type: i.mime_type,
            size_bytes: i.size_bytes,
            sha256_hex: i.sha256_hex,
            is_protected: i.is_protected,
            protected_header_b64: i.protected_header_b64,
            protected_metadata_json: i.protected_metadata_json,
            remote_locator_json: i.remote_locator_json,
            favorite: i.favorite,
            rating: i.rating,
            play_count: i.play_count,
            duration_secs: i.duration_secs,
            artist: i.artist,
            album: i.album,
            captured_at_unix: i.captured_at_unix,
            created_at_unix: i.created_at_unix,
            updated_at_unix: i.updated_at_unix,
            trashed_at_unix: i.trashed_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPlaylist {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

impl From<LocalPlaylistRecord> for FfiPlaylist {
    fn from(p: LocalPlaylistRecord) -> Self {
        Self {
            id: p.id,
            name: p.name,
            description: p.description,
            created_at_unix: p.created_at_unix,
            updated_at_unix: p.updated_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPlaybackState {
    pub current_item_id: Option<String>,
    pub position_ms: u64,
    pub queue: Vec<String>,
    pub updated_at_unix: i64,
}

impl From<PlaybackStateRecord> for FfiPlaybackState {
    fn from(p: PlaybackStateRecord) -> Self {
        Self {
            current_item_id: p.current_item_id,
            position_ms: p.position_ms,
            queue: p.queue,
            updated_at_unix: p.updated_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiServerLink {
    pub server_url: String,
    pub user_id: String,
    pub token_keystore_alias: String,
    pub connected_at_unix: i64,
}

impl From<ServerLinkRecord> for FfiServerLink {
    fn from(s: ServerLinkRecord) -> Self {
        Self {
            server_url: s.server_url,
            user_id: s.user_id,
            token_keystore_alias: s.token_keystore_alias,
            connected_at_unix: s.connected_at_unix,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiOfflineAssetKind {
    File,
    MusicTrack,
    GalleryMedia,
}

impl From<FfiOfflineAssetKind> for OfflineAssetKind {
    fn from(k: FfiOfflineAssetKind) -> Self {
        match k {
            FfiOfflineAssetKind::File => Self::File,
            FfiOfflineAssetKind::MusicTrack => Self::MusicTrack,
            FfiOfflineAssetKind::GalleryMedia => Self::GalleryMedia,
        }
    }
}

impl From<OfflineAssetKind> for FfiOfflineAssetKind {
    fn from(k: OfflineAssetKind) -> Self {
        match k {
            OfflineAssetKind::File => Self::File,
            OfflineAssetKind::MusicTrack => Self::MusicTrack,
            OfflineAssetKind::GalleryMedia => Self::GalleryMedia,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCacheEntry {
    pub cache_key: String,
    pub owner_scope: String,
    pub kind: FfiOfflineAssetKind,
    pub blob_name: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
    pub pinned: bool,
    pub created_at_unix: i64,
    pub last_accessed_at_unix: i64,
}

impl From<OfflineCacheEntry> for FfiCacheEntry {
    fn from(e: OfflineCacheEntry) -> Self {
        Self {
            cache_key: e.cache_key,
            owner_scope: e.owner_scope,
            kind: e.kind.into(),
            blob_name: e.blob_name,
            size_bytes: e.size_bytes,
            sha256_hex: e.sha256_hex,
            pinned: e.pinned,
            created_at_unix: e.created_at_unix,
            last_accessed_at_unix: e.last_accessed_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCacheUsage {
    pub used_bytes: u64,
    pub pinned_bytes: u64,
    pub budget_bytes: u64,
    pub entry_count: u64,
}

impl From<CacheUsage> for FfiCacheUsage {
    fn from(u: CacheUsage) -> Self {
        Self {
            used_bytes: u.used_bytes,
            pinned_bytes: u.pinned_bytes,
            budget_bytes: u.budget_bytes,
            entry_count: u.entry_count as u64,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiReconcileReport {
    pub removed_temp_files: u64,
    pub removed_orphan_blobs: u64,
    pub removed_stale_rows: u64,
}

impl From<ReconcileReport> for FfiReconcileReport {
    fn from(r: ReconcileReport) -> Self {
        Self {
            removed_temp_files: r.removed_temp_files as u64,
            removed_orphan_blobs: r.removed_orphan_blobs as u64,
            removed_stale_rows: r.removed_stale_rows as u64,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiVaultScope {
    Connection,
    ManagedDrive,
}

impl From<FfiVaultScope> for VaultScope {
    fn from(s: FfiVaultScope) -> Self {
        match s {
            FfiVaultScope::Connection => Self::Connection,
            FfiVaultScope::ManagedDrive => Self::ManagedDrive,
        }
    }
}

#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiVaultContext {
    pub user_id: u64,
    pub connection_id: u64,
    pub scope: FfiVaultScope,
}

impl From<FfiVaultContext> for VaultContext {
    fn from(c: FfiVaultContext) -> Self {
        match c.scope {
            FfiVaultScope::Connection => Self::connection(c.user_id, c.connection_id),
            FfiVaultScope::ManagedDrive => Self::managed_drive(c.user_id, c.connection_id),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiKeyWrap {
    pub iv: String,
    pub ciphertext: String,
}

impl From<FfiKeyWrap> for KeyWrap {
    fn from(w: FfiKeyWrap) -> Self {
        Self {
            iv: w.iv,
            ciphertext: w.ciphertext,
        }
    }
}

impl From<KeyWrap> for FfiKeyWrap {
    fn from(w: KeyWrap) -> Self {
        Self {
            iv: w.iv,
            ciphertext: w.ciphertext,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiVaultEnvelope {
    pub version: u32,
    pub salt: String,
    pub iterations: u32,
    pub password: FfiKeyWrap,
    pub recovery: FfiKeyWrap,
}

impl From<FfiVaultEnvelope> for VaultEnvelope {
    fn from(e: FfiVaultEnvelope) -> Self {
        Self {
            version: e.version,
            salt: e.salt,
            iterations: e.iterations,
            password: e.password.into(),
            recovery: e.recovery.into(),
        }
    }
}

impl From<VaultEnvelope> for FfiVaultEnvelope {
    fn from(e: VaultEnvelope) -> Self {
        Self {
            version: e.version,
            salt: e.salt,
            iterations: e.iterations,
            password: e.password.into(),
            recovery: e.recovery.into(),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCreatedVault {
    pub envelope: FfiVaultEnvelope,
    pub recovery_secret: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRecoveryKit {
    pub format: String,
    pub user_id: u64,
    pub connection_id: u64,
    pub scope: FfiVaultScope,
    pub recovery_secret: String,
    pub envelope: FfiVaultEnvelope,
}

impl From<RecoveryKit> for FfiRecoveryKit {
    fn from(k: RecoveryKit) -> Self {
        Self {
            format: k.format,
            user_id: k.user_id,
            connection_id: k.connection_id,
            scope: match k.scope {
                Some(VaultScope::ManagedDrive) => FfiVaultScope::ManagedDrive,
                _ => FfiVaultScope::Connection,
            },
            recovery_secret: k.recovery_secret,
            envelope: k.envelope.into(),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiEncryptedFile {
    pub header: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub expected_sha256: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiStreamEncryptedFile {
    pub header_b64: String,
    pub expected_sha256: String,
    pub ciphertext_size_bytes: u64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiProtectedMetadata {
    pub name: String,
    pub mime: String,
    pub tags: Vec<String>,
    pub description: String,
}

impl From<FfiProtectedMetadata> for ProtectedMetadata {
    fn from(m: FfiProtectedMetadata) -> Self {
        Self {
            name: m.name,
            mime: m.mime,
            tags: m.tags,
            description: m.description,
        }
    }
}

impl From<ProtectedMetadata> for FfiProtectedMetadata {
    fn from(m: ProtectedMetadata) -> Self {
        Self {
            name: m.name,
            mime: m.mime,
            tags: m.tags,
            description: m.description,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMetadataEnvelope {
    pub version: u32,
    pub salt: String,
    pub iv: String,
    pub ciphertext: String,
}

impl From<FfiMetadataEnvelope> for MetadataEnvelope {
    fn from(e: FfiMetadataEnvelope) -> Self {
        Self {
            version: e.version,
            salt: e.salt,
            iv: e.iv,
            ciphertext: e.ciphertext,
        }
    }
}

impl From<MetadataEnvelope> for FfiMetadataEnvelope {
    fn from(e: MetadataEnvelope) -> Self {
        Self {
            version: e.version,
            salt: e.salt,
            iv: e.iv,
            ciphertext: e.ciphertext,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiValidatedProxy {
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub has_auth: bool,
}

#[uniffi::export]
pub fn mobile_device_model() -> String {
    MOBILE_DEVICE_MODEL.to_owned()
}

#[uniffi::export]
pub fn validate_proxy_route(raw_url: String) -> Result<FfiValidatedProxy, FfiError> {
    let parsed = MobileProxyRoute::parse(&raw_url)?;
    match parsed {
        MobileProxyRoute::Socks5 {
            host,
            port,
            username,
            password,
        } => Ok(FfiValidatedProxy {
            kind: "socks5".to_owned(),
            host,
            port,
            has_auth: username.is_some() || password.is_some(),
        }),
        MobileProxyRoute::HttpConnect {
            host,
            port,
            username,
            password,
        } => Ok(FfiValidatedProxy {
            kind: "http_connect".to_owned(),
            host,
            port,
            has_auth: username.is_some() || password.is_some(),
        }),
        MobileProxyRoute::DirectOrSystemVpn => Err(FfiError::InvalidInput {
            detail: "Direct route rejected for proxy validation.".to_owned(),
        }),
    }
}

#[uniffi::export]
pub fn vault_create(password: String, context: FfiVaultContext) -> Result<FfiCreatedVault, FfiError> {
    let created = create_vault(&password, &context.into())?;
    Ok(FfiCreatedVault {
        envelope: created.envelope.into(),
        recovery_secret: created.recovery_secret,
    })
}

#[uniffi::export]
pub fn vault_change_password(
    envelope: FfiVaultEnvelope,
    credential: String,
    new_password: String,
    context: FfiVaultContext,
    is_recovery: bool,
) -> Result<FfiVaultEnvelope, FfiError> {
    let updated = change_vault_password(
        &envelope.into(),
        &credential,
        &new_password,
        &context.into(),
        is_recovery,
    )?;
    Ok(updated.into())
}

#[uniffi::export]
pub fn vault_create_recovery_kit(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
) -> Result<FfiRecoveryKit, FfiError> {
    let kit = create_recovery_kit(&envelope.into(), &credential, &context.into(), is_recovery)?;
    Ok(kit.into())
}

#[uniffi::export]
pub fn vault_read_recovery_kit(contents_json: String, context: FfiVaultContext) -> Result<String, FfiError> {
    Ok(read_recovery_kit(&contents_json, &context.into())?)
}

fn open_vault_key(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: &VaultContext,
    is_recovery: bool,
) -> Result<crate::vault::VaultKey, FfiError> {
    let env: VaultEnvelope = envelope.into();
    let key = if is_recovery {
        unlock_vault_with_recovery(&env, &credential, context)?
    } else {
        unlock_vault(&env, &credential, context)?
    };
    Ok(key)
}

#[uniffi::export]
pub fn vault_encrypt_file(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
    plaintext: Vec<u8>,
) -> Result<FfiEncryptedFile, FfiError> {
    let ctx: VaultContext = context.into();
    let key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    let encrypted = encrypt_contents(&plaintext, &key, &ctx)?;
    Ok(FfiEncryptedFile {
        header: encrypted.header.to_vec(),
        ciphertext: encrypted.ciphertext,
        expected_sha256: encrypted.expected_sha256,
    })
}

#[uniffi::export]
pub fn vault_decrypt_file(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
    ciphertext: Vec<u8>,
) -> Result<Vec<u8>, FfiError> {
    let ctx: VaultContext = context.into();
    let key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    Ok(decrypt_contents(&ciphertext, &key, &ctx)?)
}

#[uniffi::export]
pub fn vault_verify_unlock(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
) -> Result<bool, FfiError> {
    let ctx: VaultContext = context.into();
    let _key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    Ok(true)
}

#[uniffi::export]
pub fn vault_encrypt_file_path(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
    source_path: String,
    dest_path: String,
) -> Result<FfiStreamEncryptedFile, FfiError> {
    let ctx: VaultContext = context.into();
    let key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    let src_file = File::open(&source_path).map_err(|err| FfiError::Storage {
        detail: format!("failed to open source file: {err}"),
    })?;
    let plaintext_size = src_file
        .metadata()
        .map_err(|err| FfiError::Storage {
            detail: format!("failed to stat source file: {err}"),
        })?
        .len();
    let mut reader = BufReader::new(src_file);
    let dest_file = File::create(&dest_path).map_err(|err| FfiError::Storage {
        detail: format!("failed to create destination file: {err}"),
    })?;
    let mut writer = BufWriter::new(dest_file);
    let res = encrypt_stream(&mut reader, plaintext_size, &mut writer, &key, &ctx);
    let (header, expected_sha256) = match res {
        Ok(ok) => ok,
        Err(err) => {
            drop(writer);
            let _ = fs::remove_file(&dest_path);
            return Err(err.into());
        }
    };
    drop(writer);
    let ciphertext_size_bytes = fs::metadata(&dest_path)
        .map_err(|err| FfiError::Storage {
            detail: format!("failed to stat encrypted output: {err}"),
        })?
        .len();
    Ok(FfiStreamEncryptedFile {
        header_b64: STANDARD.encode(header),
        expected_sha256,
        ciphertext_size_bytes,
    })
}

#[uniffi::export]
pub fn vault_decrypt_file_path(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
    source_path: String,
    dest_path: String,
) -> Result<u64, FfiError> {
    let ctx: VaultContext = context.into();
    let key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    let src_file = File::open(&source_path).map_err(|err| FfiError::Storage {
        detail: format!("failed to open encrypted source file: {err}"),
    })?;
    let mut reader = BufReader::new(src_file);
    let dest_file = File::create(&dest_path).map_err(|err| FfiError::Storage {
        detail: format!("failed to create decrypted destination file: {err}"),
    })?;
    let mut writer = BufWriter::new(dest_file);
    match decrypt_stream(&mut reader, &mut writer, &key, &ctx) {
        Ok(bytes) => {
            drop(writer);
            Ok(bytes)
        }
        Err(err) => {
            drop(writer);
            let _ = fs::remove_file(&dest_path);
            Err(err.into())
        }
    }
}

#[uniffi::export]
pub fn vault_encrypt_metadata(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
    identity: String,
    metadata: FfiProtectedMetadata,
) -> Result<FfiMetadataEnvelope, FfiError> {
    let ctx: VaultContext = context.into();
    let key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    Ok(encrypt_metadata(&metadata.into(), &key, &ctx, &identity)?.into())
}

#[uniffi::export]
pub fn vault_decrypt_metadata(
    envelope: FfiVaultEnvelope,
    credential: String,
    context: FfiVaultContext,
    is_recovery: bool,
    identity: String,
    metadata_envelope: FfiMetadataEnvelope,
) -> Result<FfiProtectedMetadata, FfiError> {
    let ctx: VaultContext = context.into();
    let key = open_vault_key(envelope, credential, &ctx, is_recovery)?;
    Ok(decrypt_metadata(&metadata_envelope.into(), &key, &ctx, &identity)?.into())
}

#[derive(uniffi::Object)]
pub struct MobileCoreHandle {
    inner: Mutex<MobileCore>,
}

impl MobileCoreHandle {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, MobileCore>, FfiError> {
        self.inner.lock().map_err(|_| FfiError::Storage {
            detail: "mobile core lock poisoned".to_owned(),
        })
    }
}

#[uniffi::export]
impl MobileCoreHandle {
    #[uniffi::constructor]
    pub fn open(data_dir: String, cache_budget_bytes: u64, platform: FfiPlatform) -> Result<Arc<Self>, FfiError> {
        let core = MobileCore::open(data_dir, cache_budget_bytes, platform.into())?;
        Ok(Arc::new(Self {
            inner: Mutex::new(core),
        }))
    }

    pub fn upsert_drive(&self, drive: FfiDrive) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.upsert_drive(&drive.into())?;
        Ok(())
    }

    pub fn list_drives(&self) -> Result<Vec<FfiDrive>, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.list_drives()?.into_iter().map(Into::into).collect())
    }

    pub fn delete_drive(&self, drive_id: String) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.delete_drive(&drive_id)?)
    }

    pub fn upsert_folder(&self, folder: FfiFolder) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.upsert_folder(&folder.into())?;
        Ok(())
    }

    pub fn list_folders(&self, drive_id: String, parent_id: Option<String>) -> Result<Vec<FfiFolder>, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .list_folders(&drive_id, parent_id.as_deref())?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn delete_folder(&self, folder_id: String) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.delete_folder(&folder_id)?)
    }

    pub fn upsert_item(&self, item: FfiItem) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.upsert_item(&item.into())?;
        Ok(())
    }

    pub fn get_item(&self, item_id: String) -> Result<Option<FfiItem>, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.get_item(&item_id)?.map(Into::into))
    }

    pub fn list_items(
        &self,
        drive_id: String,
        folder_id: Option<String>,
        include_trashed: bool,
    ) -> Result<Vec<FfiItem>, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .list_items(&drive_id, folder_id.as_deref(), include_trashed)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn search_items(
        &self,
        query: String,
        drive_id_filter: Option<String>,
        kind_filter: Option<FfiItemKind>,
    ) -> Result<Vec<FfiItem>, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .search_items(&query, drive_id_filter.as_deref(), kind_filter.map(Into::into))?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn list_protected_items(&self, drive_id: String) -> Result<Vec<FfiItem>, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .list_protected_items(&drive_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn set_item_favorite(&self, item_id: String, favorite: bool) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.set_item_favorite(&item_id, favorite)?;
        Ok(())
    }

    pub fn rename_item(&self, item_id: String, new_name: String) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.rename_item(&item_id, &new_name)?;
        Ok(())
    }

    pub fn set_item_trashed(&self, item_id: String, trashed: bool) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.set_item_trashed(&item_id, trashed)?;
        Ok(())
    }

    pub fn delete_item(&self, item_id: String) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.delete_item(&item_id)?)
    }

    pub fn set_item_rating(&self, item_id: String, rating: Option<u8>) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.set_item_rating(&item_id, rating)?;
        Ok(())
    }

    pub fn record_item_play(&self, item_id: String) -> Result<u64, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.record_item_play(&item_id)?)
    }

    pub fn set_item_tags(&self, item_id: String, tags: Vec<String>) -> Result<(), FfiError> {
        let mut core = self.lock()?;
        core.catalog.set_item_tags(&item_id, &tags)?;
        Ok(())
    }

    pub fn list_item_tags(&self, item_id: String) -> Result<Vec<String>, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.list_item_tags(&item_id)?)
    }

    pub fn create_playlist(&self, id: String, name: String, description: String) -> Result<FfiPlaylist, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.create_playlist(&id, &name, &description)?.into())
    }

    pub fn set_playlist_items(&self, playlist_id: String, item_ids: Vec<String>) -> Result<(), FfiError> {
        let mut core = self.lock()?;
        core.catalog.set_playlist_items(&playlist_id, &item_ids)?;
        Ok(())
    }

    pub fn list_playlists(&self) -> Result<Vec<FfiPlaylist>, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.list_playlists()?.into_iter().map(Into::into).collect())
    }

    pub fn get_playlist_items(&self, playlist_id: String) -> Result<Vec<FfiItem>, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .get_playlist_items(&playlist_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn delete_playlist(&self, playlist_id: String) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.delete_playlist(&playlist_id)?)
    }

    pub fn save_playback_state(
        &self,
        current_item_id: Option<String>,
        position_ms: u64,
        queue: Vec<String>,
    ) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog
            .save_playback_state(current_item_id.as_deref(), position_ms, &queue)?;
        Ok(())
    }

    pub fn load_playback_state(&self) -> Result<Option<FfiPlaybackState>, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.load_playback_state()?.map(Into::into))
    }

    pub fn save_server_link(
        &self,
        server_url: String,
        user_id: String,
        token_keystore_alias: String,
    ) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog
            .save_server_link(&server_url, &user_id, &token_keystore_alias)?;
        Ok(())
    }

    pub fn load_server_link(&self) -> Result<Option<FfiServerLink>, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.load_server_link()?.map(Into::into))
    }

    pub fn disconnect_server_link(&self) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.disconnect_server_link()?)
    }

    pub fn save_cached_entitlements(&self, entitlements: FfiBillingEntitlements) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.save_cached_entitlements(&entitlements.into())?;
        Ok(())
    }

    pub fn load_cached_entitlements(&self) -> Result<FfiBillingEntitlements, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.load_cached_entitlements()?.into())
    }

    pub fn load_sync_cursor(&self) -> Result<FfiSyncCursor, FfiError> {
        let core = self.lock()?;
        Ok(core.catalog.load_sync_cursor()?.into())
    }

    pub fn apply_remote_sync_delta(
        &self,
        next_cursor_unix: i64,
        changes: Vec<FfiRemoteSyncChange>,
        device_label: String,
    ) -> Result<FfiSyncApplySummary, FfiError> {
        let core = self.lock()?;
        let native_changes: Vec<RemoteSyncChange> = changes.into_iter().map(Into::into).collect();
        Ok(core
            .catalog
            .apply_remote_sync_delta(next_cursor_unix, &native_changes, &device_label)?
            .into())
    }

    pub fn list_remote_catalog_mirror(&self, include_trashed: bool) -> Result<Vec<FfiRemoteSyncChange>, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .list_remote_catalog_mirror(include_trashed)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn reconcile_playback_resume(
        &self,
        remote_track_identity: Option<String>,
        remote_position_ms: u64,
        remote_queue: Vec<String>,
        remote_revision: i64,
        remote_updated_at_unix: i64,
    ) -> Result<FfiPlaybackSyncDecision, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .reconcile_playback_resume(
                remote_track_identity.as_deref(),
                remote_position_ms,
                &remote_queue,
                remote_revision,
                remote_updated_at_unix,
            )?
            .into())
    }

    pub fn mark_playback_revision(&self, revision: i64, device_label: String) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.catalog.mark_playback_revision(revision, &device_label)?;
        Ok(())
    }

    pub fn record_listening_event(
        &self,
        item_id: String,
        listened_secs: u64,
        duration_secs: Option<u64>,
        hour_of_day: u8,
    ) -> Result<FfiListeningEventResult, FfiError> {
        let core = self.lock()?;
        Ok(core
            .catalog
            .record_listening_event(&item_id, listened_secs, duration_secs, hour_of_day, None)?
            .into())
    }

    pub fn compute_on_device_mixes(
        &self,
        current_hour: u8,
        limit_per_mix: u32,
    ) -> Result<Vec<FfiOnDeviceMix>, FfiError> {
        let core = self.lock()?;
        Ok(
            core_compute_on_device_mixes(&core.catalog, current_hour, now_unix(), limit_per_mix as usize)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    }

    pub fn build_pseudonymous_taste_signals(
        &self,
        max_signals: u32,
    ) -> Result<Vec<FfiPseudonymousTasteSignal>, FfiError> {
        let core = self.lock()?;
        Ok(
            core_build_pseudonymous_taste_signals(&core.catalog, max_signals as usize)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    }

    pub fn compute_listening_wrapped(
        &self,
        period: String,
        year: i32,
        month: Option<u32>,
        locale: String,
    ) -> Result<FfiListeningWrapped, FfiError> {
        let core = self.lock()?;
        let w = core
            .catalog
            .compute_local_listening_wrapped(&period, year, month, &locale)?;
        Ok(FfiListeningWrapped {
            period_kind: w.period_kind,
            year: w.year,
            month: w.month,
            period_label: w.period_label,
            total_plays: w.total_plays,
            total_listened_minutes: w.total_listened_minutes,
            unique_tracks: w.unique_tracks,
            completion_rate_pct: w.completion_rate_pct,
            peak_hour_utc: w.peak_hour_utc,
            excluded_protected_count: w.excluded_protected_count,
            top_artists: w
                .top_artists
                .into_iter()
                .map(|i| FfiWrappedStatItem {
                    label: i.label,
                    sublabel: i.sublabel,
                    plays: i.plays,
                })
                .collect(),
            top_tracks: w
                .top_tracks
                .into_iter()
                .map(|i| FfiWrappedStatItem {
                    label: i.label,
                    sublabel: i.sublabel,
                    plays: i.plays,
                })
                .collect(),
            card_svg: w.card_svg,
        })
    }

    pub fn check_workload(&self, workload: FfiWorkload, state: FfiPowerState) -> Result<(), FfiError> {
        let core = self.lock()?;
        core.budget
            .check_workload(core.platform, workload.into(), state.into())?;
        Ok(())
    }

    pub fn recommended_wake_interval_secs(&self, state: FfiPowerState) -> Result<u64, FfiError> {
        let core = self.lock()?;
        Ok(core.budget.recommended_wake_interval_secs(state.into()))
    }

    pub fn should_hold_foreground_service(&self, state: FfiPowerState) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.budget.should_hold_foreground_service(state.into()))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn store_offline_file(
        &self,
        owner_scope: String,
        cache_key: String,
        kind: FfiOfflineAssetKind,
        expected_sha256_hex: String,
        expected_size_bytes: u64,
        pinned: bool,
        source_path: String,
    ) -> Result<FfiCacheEntry, FfiError> {
        let core = self.lock()?;
        let mut file = File::open(&source_path).map_err(|err| FfiError::Storage {
            detail: format!("failed to open offline source file: {err}"),
        })?;
        let entry = core.cache.store_from_reader(
            &core.catalog,
            &owner_scope,
            &cache_key,
            kind.into(),
            &expected_sha256_hex,
            expected_size_bytes,
            pinned,
            &mut file,
        )?;
        Ok(entry.into())
    }

    pub fn verify_offline_file(&self, owner_scope: String, cache_key: String) -> Result<String, FfiError> {
        let core = self.lock()?;
        let path = core
            .cache
            .verify_and_get_path(&core.catalog, &owner_scope, &cache_key)?;
        Ok(path.to_string_lossy().into_owned())
    }

    pub fn set_offline_pinned(&self, owner_scope: String, cache_key: String, pinned: bool) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.cache.set_pinned(&core.catalog, &owner_scope, &cache_key, pinned)?)
    }

    pub fn remove_offline_file(&self, owner_scope: String, cache_key: String) -> Result<bool, FfiError> {
        let core = self.lock()?;
        Ok(core.cache.remove(&core.catalog, &owner_scope, &cache_key)?)
    }

    pub fn cache_usage(&self) -> Result<FfiCacheUsage, FfiError> {
        let core = self.lock()?;
        Ok(core.cache.usage(&core.catalog)?.into())
    }

    pub fn reconcile_cache(&self) -> Result<FfiReconcileReport, FfiError> {
        let core = self.lock()?;
        Ok(core.cache.reconcile(&core.catalog)?.into())
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiLanReceiverInfo {
    pub ip_hint: String,
    pub port: u16,
    pub transfer_id: i64,
    pub ticket_secret: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiLanTransferOutcome {
    pub bytes_transferred: u64,
    pub sha256_hex: String,
}

#[derive(uniffi::Object)]
pub struct MobileLanReceiverHandle {
    inner: DirectLanReceiver,
}

#[uniffi::export]
impl MobileLanReceiverHandle {
    #[uniffi::constructor]
    pub fn start(inbox_dir: String, bind_port: u16) -> Result<Arc<Self>, FfiError> {
        let transfer_id = generate_lan_transfer_id()?;
        let secret = generate_lan_ticket_secret()?;
        let inner = DirectLanReceiver::start(inbox_dir, transfer_id, secret, bind_port)?;
        Ok(Arc::new(Self { inner }))
    }

    pub fn info(&self) -> FfiLanReceiverInfo {
        FfiLanReceiverInfo {
            ip_hint: self.inner.ip_hint.clone(),
            port: self.inner.local_addr.port(),
            transfer_id: self.inner.transfer_id,
            ticket_secret: self.inner.ticket_secret.clone(),
        }
    }

    pub fn stop(&self) {
        self.inner.stop();
    }
}

#[uniffi::export]
pub fn lan_detect_ip_hint() -> String {
    detect_lan_ip()
}

#[uniffi::export]
#[allow(clippy::too_many_arguments)]
pub fn lan_send_file_direct(
    peer_addr: String,
    transfer_id: i64,
    ticket_secret: String,
    source_dir: String,
    source_rel_path: String,
    dest_rel_path: String,
    expected_sha256: Option<String>,
) -> Result<FfiLanTransferOutcome, FfiError> {
    let (bytes_transferred, sha256_hex) = send_direct_lan_file(
        &peer_addr,
        transfer_id,
        &ticket_secret,
        Path::new(&source_dir),
        &source_rel_path,
        &dest_rel_path,
        expected_sha256.as_deref(),
    )?;
    Ok(FfiLanTransferOutcome {
        bytes_transferred,
        sha256_hex,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiShareDeliveryPath {
    ChannelReference,
    DirectMeshP2p,
    CloudShareBridge,
    ConnectedWebSession,
}

impl From<ShareDeliveryPath> for FfiShareDeliveryPath {
    fn from(value: ShareDeliveryPath) -> Self {
        match value {
            ShareDeliveryPath::ChannelReference => Self::ChannelReference,
            ShareDeliveryPath::DirectMeshP2p => Self::DirectMeshP2p,
            ShareDeliveryPath::CloudShareBridge => Self::CloudShareBridge,
            ShareDeliveryPath::ConnectedWebSession => Self::ConnectedWebSession,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiShareDeliveryContext {
    pub item_kind: FfiItemKind,
    pub size_bytes: u64,
    pub is_protected: bool,
    pub has_public_channel_locator: bool,
    pub has_local_cached_blob: bool,
    pub server_connected: bool,
    pub has_sharing_write_scope: bool,
    pub has_cloud_bridge_available: bool,
    pub has_web_session: bool,
    pub recipient_offline_24x7: bool,
    pub recipient_has_roxifile_app: bool,
    pub platform: FfiPlatform,
}

impl From<FfiShareDeliveryContext> for ShareDeliveryContext {
    fn from(c: FfiShareDeliveryContext) -> Self {
        Self {
            item_kind: c.item_kind.into(),
            size_bytes: c.size_bytes,
            is_protected: c.is_protected,
            has_public_channel_locator: c.has_public_channel_locator,
            has_local_cached_blob: c.has_local_cached_blob,
            server_connected: c.server_connected,
            has_sharing_write_scope: c.has_sharing_write_scope,
            has_cloud_bridge_available: c.has_cloud_bridge_available,
            has_web_session: c.has_web_session,
            recipient_offline_24x7: c.recipient_offline_24x7,
            recipient_has_roxifile_app: c.recipient_has_roxifile_app,
            platform: c.platform.into(),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSharePathOption {
    pub path: FfiShareDeliveryPath,
    pub available: bool,
    pub recommended: bool,
    pub server_bandwidth_tier: String,
    pub reason_code: String,
    pub requires_explicit_opt_in: bool,
}

impl From<SharePathOption> for FfiSharePathOption {
    fn from(o: SharePathOption) -> Self {
        Self {
            path: o.path.into(),
            available: o.available,
            recommended: o.recommended,
            server_bandwidth_tier: o.server_bandwidth_tier,
            reason_code: o.reason_code,
            requires_explicit_opt_in: o.requires_explicit_opt_in,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiShareDeliveryPlan {
    pub recommended: FfiShareDeliveryPath,
    pub options: Vec<FfiSharePathOption>,
    pub e2ee_preserved: bool,
    pub honest_scope_note: String,
}

impl From<ShareDeliveryPlan> for FfiShareDeliveryPlan {
    fn from(p: ShareDeliveryPlan) -> Self {
        Self {
            recommended: p.recommended.into(),
            options: p.options.into_iter().map(Into::into).collect(),
            e2ee_preserved: p.e2ee_preserved,
            honest_scope_note: p.honest_scope_note,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiChannelReferenceTarget {
    pub peer: String,
    pub message_id: i64,
    pub title: Option<String>,
}

impl From<ChannelReferenceTarget> for FfiChannelReferenceTarget {
    fn from(t: ChannelReferenceTarget) -> Self {
        Self {
            peer: t.peer,
            message_id: t.message_id,
            title: t.title,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSyncCursor {
    pub catalog_cursor_unix: i64,
    pub playback_revision: i64,
    pub last_synced_at_unix: i64,
    pub last_device_label: String,
}

impl From<SyncCursorRecord> for FfiSyncCursor {
    fn from(c: SyncCursorRecord) -> Self {
        Self {
            catalog_cursor_unix: c.catalog_cursor_unix,
            playback_revision: c.playback_revision,
            last_synced_at_unix: c.last_synced_at_unix,
            last_device_label: c.last_device_label,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRemoteSyncChange {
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

impl From<RemoteSyncChange> for FfiRemoteSyncChange {
    fn from(c: RemoteSyncChange) -> Self {
        Self {
            remote_id: c.remote_id,
            kind: c.kind,
            parent_remote_id: c.parent_remote_id,
            name: c.name,
            size_bytes: c.size_bytes,
            sha256_hex: c.sha256_hex,
            metadata_revision: c.metadata_revision,
            trashed: c.trashed,
            updated_at_unix: c.updated_at_unix,
        }
    }
}

impl From<FfiRemoteSyncChange> for RemoteSyncChange {
    fn from(c: FfiRemoteSyncChange) -> Self {
        Self {
            remote_id: c.remote_id,
            kind: c.kind,
            parent_remote_id: c.parent_remote_id,
            name: c.name,
            size_bytes: c.size_bytes,
            sha256_hex: c.sha256_hex,
            metadata_revision: c.metadata_revision,
            trashed: c.trashed,
            updated_at_unix: c.updated_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSyncApplySummary {
    pub applied_count: u64,
    pub next_cursor_unix: i64,
    pub mirror_total_count: u64,
}

impl From<SyncApplySummary> for FfiSyncApplySummary {
    fn from(s: SyncApplySummary) -> Self {
        Self {
            applied_count: s.applied_count as u64,
            next_cursor_unix: s.next_cursor_unix,
            mirror_total_count: s.mirror_total_count as u64,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPlaybackSyncAction {
    AdoptedRemote,
    PushLocal,
    UpToDate,
}

impl From<PlaybackSyncAction> for FfiPlaybackSyncAction {
    fn from(a: PlaybackSyncAction) -> Self {
        match a {
            PlaybackSyncAction::AdoptedRemote => Self::AdoptedRemote,
            PlaybackSyncAction::PushLocal => Self::PushLocal,
            PlaybackSyncAction::UpToDate => Self::UpToDate,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPlaybackSyncDecision {
    pub action: FfiPlaybackSyncAction,
    pub current_item_id: Option<String>,
    pub position_ms: u64,
    pub queue: Vec<String>,
    pub revision: i64,
}

impl From<PlaybackSyncDecision> for FfiPlaybackSyncDecision {
    fn from(d: PlaybackSyncDecision) -> Self {
        Self {
            action: d.action.into(),
            current_item_id: d.current_item_id,
            position_ms: d.position_ms,
            queue: d.queue,
            revision: d.revision,
        }
    }
}

#[uniffi::export]
pub fn plan_four_path_share(ctx: FfiShareDeliveryContext) -> FfiShareDeliveryPlan {
    core_plan_four_path_share(&ctx.into()).into()
}

#[uniffi::export]
pub fn build_channel_reference_uri(peer: String, message_id: i64, title: Option<String>) -> Result<String, FfiError> {
    Ok(core_build_channel_reference_uri(&peer, message_id, title.as_deref())?)
}

#[uniffi::export]
pub fn parse_channel_reference_uri(uri: String) -> Result<FfiChannelReferenceTarget, FfiError> {
    Ok(core_parse_channel_reference_uri(&uri)?.into())
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiListeningEventResult {
    pub item_id: String,
    pub completed: bool,
    pub skipped_early: bool,
    pub total_plays: u64,
}

impl From<ListeningEventResult> for FfiListeningEventResult {
    fn from(r: ListeningEventResult) -> Self {
        Self {
            item_id: r.item_id,
            completed: r.completed,
            skipped_early: r.skipped_early,
            total_plays: r.total_plays,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiRecommendedTrack {
    pub item_id: String,
    pub name: String,
    pub artist: Option<String>,
    pub score_bp: i64,
    pub reason_code: String,
}

impl From<RecommendedTrack> for FfiRecommendedTrack {
    fn from(t: RecommendedTrack) -> Self {
        Self {
            item_id: t.item_id,
            name: t.name,
            artist: t.artist,
            score_bp: t.score_bp,
            reason_code: t.reason_code,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiOnDeviceMix {
    pub id: String,
    pub kind: String,
    pub title_en: String,
    pub title_fa: String,
    pub subtitle_en: String,
    pub subtitle_fa: String,
    pub tracks: Vec<FfiRecommendedTrack>,
}

impl From<OnDeviceMix> for FfiOnDeviceMix {
    fn from(m: OnDeviceMix) -> Self {
        Self {
            id: m.id,
            kind: m.kind,
            title_en: m.title_en,
            title_fa: m.title_fa,
            subtitle_en: m.subtitle_en,
            subtitle_fa: m.subtitle_fa,
            tracks: m.tracks.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPseudonymousTasteSignal {
    pub fingerprint_hex: String,
    pub play_weight: u32,
    pub completion_ratio_bp: u16,
}

impl From<PseudonymousTasteSignal> for FfiPseudonymousTasteSignal {
    fn from(s: PseudonymousTasteSignal) -> Self {
        Self {
            fingerprint_hex: s.fingerprint_hex,
            play_weight: s.play_weight,
            completion_ratio_bp: s.completion_ratio_bp,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiBillingEntitlements {
    pub plan_tier: String,
    pub subscription_status: Option<String>,
    pub s3_edge_storage_bytes: u64,
    pub ai_credits_balance: u64,
    pub music_pro_features: bool,
    pub always_on_cloud_share_bridge: bool,
    pub cross_device_sync: bool,
    pub managed_wan_mesh_relay: bool,
    pub workspaces_rbac_and_encrypted: bool,
    pub hosted_ai_and_mcp: bool,
    pub gates_enforced: bool,
    pub zero_privacy_penalty_guaranteed: bool,
    pub updated_at_unix: i64,
}

impl From<CachedBillingEntitlements> for FfiBillingEntitlements {
    fn from(e: CachedBillingEntitlements) -> Self {
        Self {
            plan_tier: e.plan_tier,
            subscription_status: e.subscription_status,
            s3_edge_storage_bytes: e.s3_edge_storage_bytes,
            ai_credits_balance: e.ai_credits_balance,
            music_pro_features: e.music_pro_features,
            always_on_cloud_share_bridge: e.always_on_cloud_share_bridge,
            cross_device_sync: e.cross_device_sync,
            managed_wan_mesh_relay: e.managed_wan_mesh_relay,
            workspaces_rbac_and_encrypted: e.workspaces_rbac_and_encrypted,
            hosted_ai_and_mcp: e.hosted_ai_and_mcp,
            gates_enforced: e.gates_enforced,
            zero_privacy_penalty_guaranteed: e.zero_privacy_penalty_guaranteed,
            updated_at_unix: e.updated_at_unix,
        }
    }
}

impl From<FfiBillingEntitlements> for CachedBillingEntitlements {
    fn from(e: FfiBillingEntitlements) -> Self {
        Self {
            plan_tier: e.plan_tier,
            subscription_status: e.subscription_status,
            s3_edge_storage_bytes: e.s3_edge_storage_bytes,
            ai_credits_balance: e.ai_credits_balance,
            music_pro_features: e.music_pro_features,
            always_on_cloud_share_bridge: e.always_on_cloud_share_bridge,
            cross_device_sync: e.cross_device_sync,
            managed_wan_mesh_relay: e.managed_wan_mesh_relay,
            workspaces_rbac_and_encrypted: e.workspaces_rbac_and_encrypted,
            hosted_ai_and_mcp: e.hosted_ai_and_mcp,
            gates_enforced: e.gates_enforced,
            zero_privacy_penalty_guaranteed: e.zero_privacy_penalty_guaranteed,
            updated_at_unix: e.updated_at_unix,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiFeatureGateDecision {
    pub feature: String,
    pub allowed: bool,
    pub enforced: bool,
    pub required_tier: String,
    pub reason_code: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiWrappedStatItem {
    pub label: String,
    pub sublabel: Option<String>,
    pub plays: i64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiListeningWrapped {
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
    pub top_artists: Vec<FfiWrappedStatItem>,
    pub top_tracks: Vec<FfiWrappedStatItem>,
    pub card_svg: String,
}

#[uniffi::export]
pub fn evaluate_mobile_feature_gate(
    entitlements: FfiBillingEntitlements,
    feature: String,
) -> Result<FfiFeatureGateDecision, FfiError> {
    let cached: CachedBillingEntitlements = entitlements.into();
    let dec =
        crate::billing::evaluate_mobile_feature_gate(&cached, &feature).ok_or_else(|| FfiError::InvalidInput {
            detail: format!("unknown gated feature: {feature}"),
        })?;
    Ok(FfiFeatureGateDecision {
        feature: dec.feature,
        allowed: dec.allowed,
        enforced: dec.enforced,
        required_tier: dec.required_tier,
        reason_code: dec.reason_code,
    })
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiBillingPolicy {
    pub market: String,
    pub distribution_channel: String,
    pub allows_external_web_checkout: bool,
    pub allowed_rails: Vec<String>,
    pub zero_privacy_penalty_guaranteed: bool,
}

impl From<MobileBillingPolicy> for FfiBillingPolicy {
    fn from(p: MobileBillingPolicy) -> Self {
        Self {
            market: p.market,
            distribution_channel: p.distribution_channel,
            allows_external_web_checkout: p.allows_external_web_checkout,
            allowed_rails: p.allowed_rails,
            zero_privacy_penalty_guaranteed: p.zero_privacy_penalty_guaranteed,
        }
    }
}

#[uniffi::export]
pub fn resolve_mobile_billing_policy(market: String, distribution_channel: String) -> FfiBillingPolicy {
    core_resolve_mobile_billing_policy(&market, &distribution_channel).into()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiCreatorFeeBreakdown {
    pub gross_minor: i64,
    pub fee_bps: i32,
    pub platform_fee_minor: i64,
    pub creator_net_minor: i64,
}

#[uniffi::export]
pub fn calculate_mobile_creator_fee(kind: String, gross_minor: i64) -> Result<FfiCreatorFeeBreakdown, FfiError> {
    let parsed =
        roxifile_core::billing::CreatorMonetizationKind::parse(&kind).ok_or_else(|| FfiError::InvalidInput {
            detail: format!("unknown creator monetization kind: {kind}"),
        })?;
    let b = roxifile_core::billing::calculate_creator_fee_breakdown(parsed, gross_minor);
    Ok(FfiCreatorFeeBreakdown {
        gross_minor: b.gross_minor,
        fee_bps: b.fee_bps,
        platform_fee_minor: b.platform_fee_minor,
        creator_net_minor: b.creator_net_minor,
    })
}

#[uniffi::export]
pub fn validate_mobile_curator_handle(raw: String) -> Result<String, FfiError> {
    roxifile_core::billing::validate_curator_handle(&raw)
        .map_err(|msg| FfiError::InvalidInput { detail: msg.to_owned() })
}

package com.roxifile.mobile.core

enum class DriveKind {
    PERSONAL_ACCOUNT,
    BOT_TOKEN,
    PRIVATE_CHANNEL,
    MESH_PEER,
    LOCAL_FOLDER,
}

enum class ItemKind {
    FILE,
    AUDIO,
    IMAGE,
    VIDEO,
}

enum class WorkloadKind {
    INTERACTIVE_PLAYBACK,
    USER_DOWNLOAD,
    CAMERA_BACKUP,
    OFFLINE_PLAYLIST_SYNC,
    MESH_LAN_TRANSFER,
    MESH_BACKGROUND_HOST,
}

enum class VaultScopeKind {
    CONNECTION,
    MANAGED_DRIVE,
}

data class DriveSummary(
    val id: String,
    val kind: DriveKind,
    val label: String,
    val sessionLabel: String,
    val keystoreAlias: String,
    val telegramPeerId: String?,
    val proxyUrl: String?,
    val enabled: Boolean,
    val createdAtUnix: Long,
    val updatedAtUnix: Long,
)

data class FolderSummary(
    val id: String,
    val driveId: String,
    val parentId: String?,
    val name: String,
    val createdAtUnix: Long,
    val updatedAtUnix: Long,
)

data class ItemSummary(
    val id: String,
    val driveId: String,
    val folderId: String?,
    val kind: ItemKind,
    val name: String,
    val mimeType: String,
    val sizeBytes: Long,
    val sha256Hex: String,
    val isProtected: Boolean,
    val favorite: Boolean,
    val rating: Int?,
    val playCount: Long,
    val durationSecs: Long?,
    val artist: String?,
    val album: String?,
    val createdAtUnix: Long,
    val updatedAtUnix: Long,
    val trashedAtUnix: Long?,
    val protectedHeaderB64: String? = null,
    val protectedMetadataJson: String? = null,
)

data class PlaylistSummary(
    val id: String,
    val name: String,
    val description: String,
    val createdAtUnix: Long,
    val updatedAtUnix: Long,
)

data class PlaybackStateSummary(
    val currentItemId: String?,
    val positionMs: Long,
    val queueIds: List<String>,
    val updatedAtUnix: Long,
)

data class ServerLinkSummary(
    val serverUrl: String,
    val userId: String,
    val tokenKeystoreAlias: String,
    val connectedAtUnix: Long,
)

data class CacheSummary(
    val usedBytes: Long,
    val pinnedBytes: Long,
    val budgetBytes: Long,
    val entryCount: Long,
)

data class ReconcileSummary(
    val removedTempFiles: Long,
    val removedOrphanBlobs: Long,
    val removedStaleRows: Long,
)

data class ProxyCheckResult(
    val kind: String,
    val host: String,
    val port: Int,
    val hasAuth: Boolean,
)

data class VaultContextSummary(
    val userId: Long,
    val connectionId: Long,
    val scope: VaultScopeKind,
)

data class KeyWrapSummary(
    val iv: String,
    val ciphertext: String,
)

data class VaultEnvelopeSummary(
    val version: Int,
    val salt: String,
    val iterations: Int,
    val password: KeyWrapSummary,
    val recovery: KeyWrapSummary,
)

data class CreatedVaultSummary(
    val envelope: VaultEnvelopeSummary,
    val recoverySecret: String,
)

data class StreamEncryptedSummary(
    val headerB64: String,
    val expectedSha256: String,
    val ciphertextSizeBytes: Long,
)

data class ProtectedMetadataSummary(
    val name: String,
    val mime: String,
    val tags: List<String>,
    val description: String,
)

data class MetadataEnvelopeSummary(
    val version: Int,
    val salt: String,
    val iv: String,
    val ciphertext: String,
)

data class LanReceiverInfoSummary(
    val ipHint: String,
    val port: Int,
    val transferId: Long,
    val ticketSecret: String,
)

data class LanTransferOutcomeSummary(
    val bytesTransferred: Long,
    val sha256Hex: String,
)

enum class ShareDeliveryPathKind {
    CHANNEL_REFERENCE,
    DIRECT_MESH_P2P,
    CLOUD_SHARE_BRIDGE,
    CONNECTED_WEB_SESSION,
}

data class ShareDeliveryContextSummary(
    val itemKind: ItemKind,
    val sizeBytes: Long,
    val isProtected: Boolean,
    val hasPublicChannelLocator: Boolean,
    val hasLocalCachedBlob: Boolean,
    val serverConnected: Boolean,
    val hasSharingWriteScope: Boolean,
    val hasCloudBridgeAvailable: Boolean,
    val hasWebSession: Boolean,
    val recipientOffline24x7: Boolean,
    val recipientHasRoxifileApp: Boolean,
)

data class SharePathOptionSummary(
    val path: ShareDeliveryPathKind,
    val available: Boolean,
    val recommended: Boolean,
    val serverBandwidthTier: String,
    val reasonCode: String,
    val requiresExplicitOptIn: Boolean,
)

data class ShareDeliveryPlanSummary(
    val recommended: ShareDeliveryPathKind,
    val options: List<SharePathOptionSummary>,
    val e2eePreserved: Boolean,
    val honestScopeNote: String,
)

data class ChannelReferenceTargetSummary(
    val peer: String,
    val messageId: Long,
    val title: String?,
)

data class SyncCursorSummary(
    val catalogCursorUnix: Long,
    val playbackRevision: Long,
    val lastSyncedAtUnix: Long,
    val lastDeviceLabel: String,
)

data class RemoteSyncChangeSummary(
    val remoteId: String,
    val kind: String,
    val parentRemoteId: String?,
    val name: String,
    val sizeBytes: String?,
    val sha256Hex: String?,
    val metadataRevision: String?,
    val trashed: Boolean,
    val updatedAtUnix: Long,
)

data class SyncApplyResultSummary(
    val appliedCount: Long,
    val nextCursorUnix: Long,
    val mirrorTotalCount: Long,
)

enum class PlaybackSyncDecisionAction {
    ADOPTED_REMOTE,
    PUSH_LOCAL,
    UP_TO_DATE,
}

data class PlaybackSyncDecisionSummary(
    val action: PlaybackSyncDecisionAction,
    val currentItemId: String?,
    val positionMs: Long,
    val queueIds: List<String>,
    val revision: Long,
)

data class ListeningEventResultSummary(
    val itemId: String,
    val completed: Boolean,
    val skippedEarly: Boolean,
    val totalPlays: Long,
)

data class RecommendedTrackSummary(
    val itemId: String,
    val name: String,
    val artist: String?,
    val scoreBp: Long,
    val reasonCode: String,
)

data class WrappedStatItemSummary(
    val label: String,
    val sublabel: String?,
    val plays: Long,
)

data class ListeningWrappedSummary(
    val periodKind: String,
    val year: Int,
    val month: Int?,
    val periodLabel: String,
    val totalPlays: Long,
    val totalListenedMinutes: Long,
    val uniqueTracks: Long,
    val completionRatePct: Long,
    val peakHourUtc: Int?,
    val excludedProtectedCount: Long,
    val topArtists: List<WrappedStatItemSummary>,
    val topTracks: List<WrappedStatItemSummary>,
    val cardSvg: String,
)

data class OnDeviceMixSummary(
    val id: String,
    val kind: String,
    val titleEn: String,
    val titleFa: String,
    val subtitleEn: String,
    val subtitleFa: String,
    val tracks: List<RecommendedTrackSummary>,
)

data class PseudonymousTasteSignalSummary(
    val fingerprintHex: String,
    val playWeight: Int,
    val completionRatioBp: Int,
)

data class BillingEntitlementCacheSummary(
    val planTier: String,
    val subscriptionStatus: String?,
    val s3EdgeStorageBytes: Long,
    val aiCreditsBalance: Long,
    val musicProFeatures: Boolean,
    val alwaysOnCloudShareBridge: Boolean,
    val crossDeviceSync: Boolean,
    val managedWanMeshRelay: Boolean,
    val workspacesRbacAndEncrypted: Boolean,
    val hostedAiAndMcp: Boolean = false,
    val gatesEnforced: Boolean = false,
    val zeroPrivacyPenaltyGuaranteed: Boolean,
    val updatedAtUnix: Long,
)

data class MobileFeatureGateDecisionSummary(
    val feature: String,
    val allowed: Boolean,
    val enforced: Boolean,
    val requiredTier: String,
    val reasonCode: String,
)

data class MobileBillingPolicySummary(
    val market: String,
    val distributionChannel: String,
    val allowsExternalWebCheckout: Boolean,
    val allowedRails: List<String>,
    val zeroPrivacyPenaltyGuaranteed: Boolean,
)

interface LanReceiverSession {
    val info: LanReceiverInfoSummary
    fun stop()
}

/**
 * Clean Kotlin boundary over `uniffi.roxifile_mobile_core`.
 * Isolates Compose UI and ViewModel logic from generated JNA/ULong types.
 */
interface MobileCoreGateway {
    fun mobileDeviceModel(): String
    fun validateProxyRoute(rawUrl: String): Result<ProxyCheckResult>

    fun listDrives(): List<DriveSummary>
    fun upsertDrive(drive: DriveSummary)
    fun deleteDrive(driveId: String): Boolean

    fun listFolders(driveId: String, parentId: String?): List<FolderSummary>
    fun upsertFolder(folder: FolderSummary)
    fun deleteFolder(folderId: String): Boolean

    fun listItems(driveId: String, folderId: String?, includeTrashed: Boolean): List<ItemSummary>
    fun listProtectedItems(driveId: String): List<ItemSummary>
    fun searchItems(query: String, driveIdFilter: String?, kindFilter: ItemKind?): List<ItemSummary>
    fun upsertItem(item: ItemSummary)
    fun renameItem(itemId: String, newName: String)
    fun setItemFavorite(itemId: String, favorite: Boolean)
    fun setItemRating(itemId: String, rating: Int?)
    fun recordItemPlay(itemId: String): Long
    fun setItemTrashed(itemId: String, trashed: Boolean)
    fun deleteItem(itemId: String): Boolean

    fun listItemTags(itemId: String): List<String>
    fun setItemTags(itemId: String, tags: List<String>)

    fun createPlaylist(id: String, name: String, description: String): PlaylistSummary
    fun setPlaylistItems(playlistId: String, itemIds: List<String>)
    fun listPlaylists(): List<PlaylistSummary>
    fun getPlaylistItems(playlistId: String): List<ItemSummary>
    fun deletePlaylist(playlistId: String): Boolean

    fun savePlaybackState(currentItemId: String?, positionMs: Long, queueIds: List<String>)
    fun loadPlaybackState(): PlaybackStateSummary?

    fun verifyOfflineFile(ownerScope: String, cacheKey: String): String?
    fun setOfflinePinned(ownerScope: String, cacheKey: String, pinned: Boolean): Boolean
    fun removeOfflineFile(ownerScope: String, cacheKey: String): Boolean
    fun cacheUsage(): CacheSummary
    fun reconcileCache(): ReconcileSummary

    fun saveServerLink(serverUrl: String, userId: String, tokenKeystoreAlias: String)
    fun loadServerLink(): ServerLinkSummary?
    fun disconnectServerLink(): Boolean

    fun planFourPathShare(context: ShareDeliveryContextSummary): ShareDeliveryPlanSummary
    fun buildChannelReferenceUri(peer: String, messageId: Long, title: String?): Result<String>
    fun parseChannelReferenceUri(uri: String): Result<ChannelReferenceTargetSummary>

    fun loadSyncCursor(): SyncCursorSummary
    fun applyRemoteSyncDelta(
        nextCursorUnix: Long,
        changes: List<RemoteSyncChangeSummary>,
        deviceLabel: String,
    ): SyncApplyResultSummary
    fun listRemoteCatalogMirror(includeTrashed: Boolean): List<RemoteSyncChangeSummary>
    fun reconcilePlaybackResume(
        remoteTrackIdentity: String?,
        remotePositionMs: Long,
        remoteQueue: List<String>,
        remoteRevision: Long,
        remoteUpdatedAtUnix: Long,
    ): PlaybackSyncDecisionSummary
    fun markPlaybackRevision(revision: Long, deviceLabel: String)

    fun recordListeningEvent(
        itemId: String,
        listenedSecs: Long,
        durationSecs: Long?,
        hourOfDay: Int,
    ): ListeningEventResultSummary
    fun computeOnDeviceMixes(currentHour: Int, limitPerMix: Int = 15): List<OnDeviceMixSummary>
    fun buildPseudonymousTasteSignals(maxSignals: Int = 30): List<PseudonymousTasteSignalSummary>
    fun computeListeningWrapped(period: String, year: Int, month: Int?, locale: String): ListeningWrappedSummary

    fun resolveMobileBillingPolicy(market: String, distributionChannel: String): MobileBillingPolicySummary
    fun evaluateFeatureGate(entitlements: BillingEntitlementCacheSummary, feature: String): MobileFeatureGateDecisionSummary
    fun saveCachedEntitlements(entitlements: BillingEntitlementCacheSummary)
    fun loadCachedEntitlements(): BillingEntitlementCacheSummary

    fun lanDetectIpHint(): String
    fun startLanReceiver(inboxDir: java.io.File, bindPort: Int = 0): LanReceiverSession
    fun lanSendFileDirect(
        peerAddr: String,
        transferId: Long,
        ticketSecret: String,
        sourceDir: java.io.File,
        sourceRelPath: String,
        destRelPath: String,
        expectedSha256: String?,
    ): LanTransferOutcomeSummary

    fun checkWorkload(
        workload: WorkloadKind,
        onWifi: Boolean,
        batteryPercent: Int,
        charging: Boolean,
        activeTransfers: Int = 0,
    ): Result<Unit>

    fun recommendedWakeIntervalSecs(onWifi: Boolean, batteryPercent: Int, charging: Boolean): Long

    // ROXIF001 Vault operations
    fun vaultCreate(password: String, context: VaultContextSummary): CreatedVaultSummary
    fun vaultVerifyUnlock(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
    ): Boolean

    fun vaultChangePassword(
        envelope: VaultEnvelopeSummary,
        credential: String,
        newPassword: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
    ): VaultEnvelopeSummary

    fun vaultCreateRecoveryKitJson(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
    ): Pair<VaultEnvelopeSummary, String>

    fun vaultReadRecoveryKit(contentsJson: String, context: VaultContextSummary): String
    fun vaultEncryptFilePath(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        sourcePath: String,
        destPath: String,
    ): StreamEncryptedSummary

    fun vaultDecryptFilePath(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        sourcePath: String,
        destPath: String,
    ): Long

    fun vaultEncryptMetadata(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        identity: String,
        metadata: ProtectedMetadataSummary,
    ): MetadataEnvelopeSummary

    fun vaultDecryptMetadata(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        identity: String,
        metadataEnvelope: MetadataEnvelopeSummary,
    ): ProtectedMetadataSummary
}

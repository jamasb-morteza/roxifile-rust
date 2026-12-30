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
)

data class PlaylistSummary(
    val id: String,
    val name: String,
    val description: String,
    val createdAtUnix: Long,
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

/**
 * Clean Kotlin boundary over `uniffi.roxifile_mobile_core.MobileCoreHandle`.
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
    fun searchItems(query: String, driveIdFilter: String?, kindFilter: ItemKind?): List<ItemSummary>
    fun upsertItem(item: ItemSummary)
    fun renameItem(itemId: String, newName: String)
    fun setItemFavorite(itemId: String, favorite: Boolean)
    fun setItemTrashed(itemId: String, trashed: Boolean)
    fun deleteItem(itemId: String): Boolean

    fun listItemTags(itemId: String): List<String>
    fun setItemTags(itemId: String, tags: List<String>)

    fun listPlaylists(): List<PlaylistSummary>

    fun verifyOfflineFile(ownerScope: String, cacheKey: String): String?
    fun setOfflinePinned(ownerScope: String, cacheKey: String, pinned: Boolean): Boolean
    fun removeOfflineFile(ownerScope: String, cacheKey: String): Boolean
    fun cacheUsage(): CacheSummary
    fun reconcileCache(): ReconcileSummary

    fun loadServerLink(): ServerLinkSummary?
    fun disconnectServerLink(): Boolean

    fun recommendedWakeIntervalSecs(onWifi: Boolean, batteryPercent: Int, charging: Boolean): Long
}

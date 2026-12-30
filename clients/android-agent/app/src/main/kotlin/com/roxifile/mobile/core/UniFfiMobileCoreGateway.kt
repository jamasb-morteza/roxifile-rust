package com.roxifile.mobile.core

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.i18n.Formatters
import uniffi.roxifile_mobile_core.FfiDrive
import uniffi.roxifile_mobile_core.FfiDriveKind
import uniffi.roxifile_mobile_core.FfiFolder
import uniffi.roxifile_mobile_core.FfiItem
import uniffi.roxifile_mobile_core.FfiItemKind
import uniffi.roxifile_mobile_core.FfiOfflineAssetKind
import uniffi.roxifile_mobile_core.FfiPlatform
import uniffi.roxifile_mobile_core.FfiPowerState
import uniffi.roxifile_mobile_core.MobileCoreHandle
import uniffi.roxifile_mobile_core.mobileDeviceModel as ffiMobileDeviceModel
import uniffi.roxifile_mobile_core.validateProxyRoute as ffiValidateProxyRoute
import java.io.File
import java.security.MessageDigest
import java.util.UUID

/**
 * Live JNA/UniFFI adapter backed by `crates/roxifile-mobile-core` (`libroxifile_mobile_core.so`).
 */
class UniFfiMobileCoreGateway(
    dataDir: File,
    cacheBudgetBytes: Long = DEFAULT_CACHE_BUDGET_BYTES,
    platform: FfiPlatform = FfiPlatform.ANDROID,
) : MobileCoreGateway {
    private val handle: MobileCoreHandle = MobileCoreHandle.open(
        dataDir = dataDir.absolutePath,
        cacheBudgetBytes = cacheBudgetBytes.coerceAtLeast(1024L).toULong(),
        platform = platform,
    )

    override fun mobileDeviceModel(): String = ffiMobileDeviceModel()

    override fun validateProxyRoute(rawUrl: String): Result<ProxyCheckResult> = runCatching {
        val checked = ffiValidateProxyRoute(rawUrl)
        ProxyCheckResult(
            kind = checked.kind,
            host = checked.host,
            port = checked.port.toInt(),
            hasAuth = checked.hasAuth,
        )
    }

    override fun listDrives(): List<DriveSummary> = handle.listDrives().map { it.toSummary() }

    override fun upsertDrive(drive: DriveSummary) {
        handle.upsertDrive(drive.toFfi())
    }

    override fun deleteDrive(driveId: String): Boolean = handle.deleteDrive(driveId)

    override fun listFolders(driveId: String, parentId: String?): List<FolderSummary> =
        handle.listFolders(driveId, parentId).map { it.toSummary() }

    override fun upsertFolder(folder: FolderSummary) {
        handle.upsertFolder(folder.toFfi())
    }

    override fun deleteFolder(folderId: String): Boolean = handle.deleteFolder(folderId)

    override fun listItems(driveId: String, folderId: String?, includeTrashed: Boolean): List<ItemSummary> =
        handle.listItems(driveId, folderId, includeTrashed).map { it.toSummary() }

    override fun searchItems(query: String, driveIdFilter: String?, kindFilter: ItemKind?): List<ItemSummary> =
        handle.searchItems(query, driveIdFilter, kindFilter?.toFfi()).map { it.toSummary() }

    override fun upsertItem(item: ItemSummary) {
        handle.upsertItem(item.toFfi())
    }

    override fun renameItem(itemId: String, newName: String) {
        handle.renameItem(itemId, newName)
    }

    override fun setItemFavorite(itemId: String, favorite: Boolean) {
        handle.setItemFavorite(itemId, favorite)
    }

    override fun setItemTrashed(itemId: String, trashed: Boolean) {
        handle.setItemTrashed(itemId, trashed)
    }

    override fun deleteItem(itemId: String): Boolean = handle.deleteItem(itemId)

    override fun listItemTags(itemId: String): List<String> = handle.listItemTags(itemId)

    override fun setItemTags(itemId: String, tags: List<String>) {
        handle.setItemTags(itemId, tags)
    }

    override fun listPlaylists(): List<PlaylistSummary> = handle.listPlaylists().map {
        PlaylistSummary(
            id = it.id,
            name = it.name,
            description = it.description,
            createdAtUnix = it.createdAtUnix,
            updatedAtUnix = it.updatedAtUnix,
        )
    }

    override fun verifyOfflineFile(ownerScope: String, cacheKey: String): String? =
        runCatching { handle.verifyOfflineFile(ownerScope, cacheKey) }.getOrNull()

    override fun setOfflinePinned(ownerScope: String, cacheKey: String, pinned: Boolean): Boolean =
        handle.setOfflinePinned(ownerScope, cacheKey, pinned)

    override fun removeOfflineFile(ownerScope: String, cacheKey: String): Boolean =
        handle.removeOfflineFile(ownerScope, cacheKey)

    override fun cacheUsage(): CacheSummary = handle.cacheUsage().let {
        CacheSummary(
            usedBytes = it.usedBytes.toLong(),
            pinnedBytes = it.pinnedBytes.toLong(),
            budgetBytes = it.budgetBytes.toLong(),
            entryCount = it.entryCount.toLong(),
        )
    }

    override fun reconcileCache(): ReconcileSummary = handle.reconcileCache().let {
        ReconcileSummary(
            removedTempFiles = it.removedTempFiles.toLong(),
            removedOrphanBlobs = it.removedOrphanBlobs.toLong(),
            removedStaleRows = it.removedStaleRows.toLong(),
        )
    }

    override fun loadServerLink(): ServerLinkSummary? = handle.loadServerLink()?.let {
        ServerLinkSummary(
            serverUrl = it.serverUrl,
            userId = it.userId,
            tokenKeystoreAlias = it.tokenKeystoreAlias,
            connectedAtUnix = it.connectedAtUnix,
        )
    }

    override fun disconnectServerLink(): Boolean = handle.disconnectServerLink()

    override fun recommendedWakeIntervalSecs(onWifi: Boolean, batteryPercent: Int, charging: Boolean): Long =
        handle.recommendedWakeIntervalSecs(
            FfiPowerState(
                onWifi = onWifi,
                batteryPercent = batteryPercent.coerceIn(0, 100).toUByte(),
                charging = charging,
                activeTransfers = 0u,
            ),
        ).toLong()

    /**
     * Streams a SAF/OpenDocument URI in 64 KiB chunks into a private temp file, verifies SHA-256
     * via the Rust offline cache engine, and registers the item in SQLite.
     */
    fun importDocumentUri(
        context: Context,
        uri: Uri,
        driveId: String,
        folderId: String?,
    ): ItemSummary {
        val resolver = context.contentResolver
        var displayName = "imported-${System.currentTimeMillis()}"
        var mimeType = resolver.getType(uri) ?: "application/octet-stream"
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) {
                    cursor.getString(idx)?.takeIf { it.isNotBlank() }?.let { displayName = it.trim() }
                }
            }
        }
        val stageDir = File(context.cacheDir, "mobile-import").apply { mkdirs() }
        val tmpFile = File(stageDir, "imp-${UUID.randomUUID()}.bin")
        val itemId = "item_${UUID.randomUUID()}"
        val now = System.currentTimeMillis() / 1000L
        try {
            val digest = MessageDigest.getInstance("SHA-256")
            var totalBytes = 0L
            resolver.openInputStream(uri)?.use { input ->
                tmpFile.outputStream().use { output ->
                    val buf = ByteArray(STREAM_CHUNK_BYTES)
                    while (true) {
                        val read = input.read(buf)
                        if (read <= 0) break
                        digest.update(buf, 0, read)
                        output.write(buf, 0, read)
                        totalBytes += read
                    }
                    output.flush()
                }
            } ?: error("Unable to open selected document stream")
            val shaHex = digest.digest().joinToString("") { "%02x".format(it) }
            val kind = Formatters.classifyItemKind(mimeType, displayName)
            val assetKind = when (kind) {
                ItemKind.AUDIO -> FfiOfflineAssetKind.MUSIC_TRACK
                ItemKind.IMAGE, ItemKind.VIDEO -> FfiOfflineAssetKind.GALLERY_MEDIA
                ItemKind.FILE -> FfiOfflineAssetKind.FILE
            }
            handle.storeOfflineFile(
                ownerScope = OFFLINE_SCOPE_LOCAL,
                cacheKey = itemId,
                kind = assetKind,
                expectedSha256Hex = shaHex,
                expectedSizeBytes = totalBytes.toULong(),
                pinned = true,
                sourcePath = tmpFile.absolutePath,
            )
            val item = ItemSummary(
                id = itemId,
                driveId = driveId,
                folderId = folderId,
                kind = kind,
                name = displayName,
                mimeType = mimeType,
                sizeBytes = totalBytes,
                sha256Hex = shaHex,
                isProtected = false,
                favorite = false,
                rating = null,
                playCount = 0L,
                durationSecs = null,
                artist = null,
                album = null,
                createdAtUnix = now,
                updatedAtUnix = now,
                trashedAtUnix = null,
            )
            upsertItem(item)
            return item
        } finally {
            tmpFile.delete()
        }
    }

    /**
     * Walks a user-granted SAF tree URI and indexes its folder/file hierarchy into a `LOCAL_FOLDER` drive.
     */
    fun indexSafFolderIntoDrive(
        context: Context,
        treeUriString: String,
        driveId: String,
    ): Int {
        val entries = SafStorageBridge.walkIndexedEntries(context, treeUriString)
        val now = System.currentTimeMillis() / 1000L
        val folderIdsByPath = HashMap<String, String>()
        var indexed = 0

        for (entry in entries.filter { it.isDirectory }) {
            val parentPath = entry.relativePath.substringBeforeLast('/', "").takeIf { it.isNotEmpty() }
            val parentId = parentPath?.let { folderIdsByPath[it] }
            val folderId = stableId("fld", "$driveId:${entry.relativePath}")
            folderIdsByPath[entry.relativePath] = folderId
            upsertFolder(
                FolderSummary(
                    id = folderId,
                    driveId = driveId,
                    parentId = parentId,
                    name = entry.relativePath.substringAfterLast('/'),
                    createdAtUnix = entry.modifiedAtUnix.takeIf { it > 0L } ?: now,
                    updatedAtUnix = now,
                ),
            )
            indexed++
        }

        for (entry in entries.filter { !it.isDirectory }) {
            val parentPath = entry.relativePath.substringBeforeLast('/', "").takeIf { it.isNotEmpty() }
            val folderId = parentPath?.let { folderIdsByPath[it] }
            val fileName = entry.relativePath.substringAfterLast('/')
            val mime = entry.mimeType ?: "application/octet-stream"
            upsertItem(
                ItemSummary(
                    id = stableId("itm", "$driveId:${entry.relativePath}"),
                    driveId = driveId,
                    folderId = folderId,
                    kind = Formatters.classifyItemKind(mime, fileName),
                    name = fileName,
                    mimeType = mime,
                    sizeBytes = entry.sizeBytes,
                    sha256Hex = entry.sha256Hex.orEmpty(),
                    isProtected = false,
                    favorite = false,
                    rating = null,
                    playCount = 0L,
                    durationSecs = null,
                    artist = null,
                    album = null,
                    createdAtUnix = entry.modifiedAtUnix.takeIf { it > 0L } ?: now,
                    updatedAtUnix = now,
                    trashedAtUnix = null,
                ),
            )
            indexed++
        }
        return indexed
    }

    private fun stableId(prefix: String, key: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(key.toByteArray(Charsets.UTF_8))
        val shortHex = digest.take(12).joinToString("") { "%02x".format(it) }
        return "${prefix}_$shortHex"
    }

    companion object {
        const val OFFLINE_SCOPE_LOCAL = "local"
        const val DEFAULT_CACHE_BUDGET_BYTES = 256L * 1024L * 1024L
        private const val STREAM_CHUNK_BYTES = 64 * 1024

        fun openForApp(context: Context): UniFfiMobileCoreGateway {
            val dataDir = File(context.noBackupFilesDir, "roxifile-mobile").apply { mkdirs() }
            return UniFfiMobileCoreGateway(dataDir = dataDir)
        }
    }
}

private fun FfiDriveKind.toDomain(): DriveKind = when (this) {
    FfiDriveKind.PERSONAL_ACCOUNT -> DriveKind.PERSONAL_ACCOUNT
    FfiDriveKind.BOT_TOKEN -> DriveKind.BOT_TOKEN
    FfiDriveKind.PRIVATE_CHANNEL -> DriveKind.PRIVATE_CHANNEL
    FfiDriveKind.MESH_PEER -> DriveKind.MESH_PEER
    FfiDriveKind.LOCAL_FOLDER -> DriveKind.LOCAL_FOLDER
}

private fun DriveKind.toFfi(): FfiDriveKind = when (this) {
    DriveKind.PERSONAL_ACCOUNT -> FfiDriveKind.PERSONAL_ACCOUNT
    DriveKind.BOT_TOKEN -> FfiDriveKind.BOT_TOKEN
    DriveKind.PRIVATE_CHANNEL -> FfiDriveKind.PRIVATE_CHANNEL
    DriveKind.MESH_PEER -> FfiDriveKind.MESH_PEER
    DriveKind.LOCAL_FOLDER -> FfiDriveKind.LOCAL_FOLDER
}

private fun FfiItemKind.toDomain(): ItemKind = when (this) {
    FfiItemKind.FILE -> ItemKind.FILE
    FfiItemKind.AUDIO -> ItemKind.AUDIO
    FfiItemKind.IMAGE -> ItemKind.IMAGE
    FfiItemKind.VIDEO -> ItemKind.VIDEO
}

private fun ItemKind.toFfi(): FfiItemKind = when (this) {
    ItemKind.FILE -> FfiItemKind.FILE
    ItemKind.AUDIO -> FfiItemKind.AUDIO
    ItemKind.IMAGE -> FfiItemKind.IMAGE
    ItemKind.VIDEO -> FfiItemKind.VIDEO
}

private fun FfiDrive.toSummary(): DriveSummary = DriveSummary(
    id = id,
    kind = kind.toDomain(),
    label = label,
    sessionLabel = sessionLabel,
    keystoreAlias = keystoreAlias,
    telegramPeerId = telegramPeerId,
    proxyUrl = proxyUrl,
    enabled = enabled,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun DriveSummary.toFfi(): FfiDrive = FfiDrive(
    id = id,
    kind = kind.toFfi(),
    label = label,
    sessionLabel = sessionLabel,
    keystoreAlias = keystoreAlias,
    telegramPeerId = telegramPeerId,
    proxyUrl = proxyUrl,
    enabled = enabled,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun FfiFolder.toSummary(): FolderSummary = FolderSummary(
    id = id,
    driveId = driveId,
    parentId = parentId,
    name = name,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun FolderSummary.toFfi(): FfiFolder = FfiFolder(
    id = id,
    driveId = driveId,
    parentId = parentId,
    name = name,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun FfiItem.toSummary(): ItemSummary = ItemSummary(
    id = id,
    driveId = driveId,
    folderId = folderId,
    kind = kind.toDomain(),
    name = name,
    mimeType = mimeType,
    sizeBytes = sizeBytes.toLong(),
    sha256Hex = sha256Hex,
    isProtected = isProtected,
    favorite = favorite,
    rating = rating?.toInt(),
    playCount = playCount.toLong(),
    durationSecs = durationSecs?.toLong(),
    artist = artist,
    album = album,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
    trashedAtUnix = trashedAtUnix,
)

private fun ItemSummary.toFfi(): FfiItem = FfiItem(
    id = id,
    driveId = driveId,
    folderId = folderId,
    kind = kind.toFfi(),
    name = name,
    mimeType = mimeType,
    sizeBytes = sizeBytes.coerceAtLeast(0L).toULong(),
    sha256Hex = sha256Hex,
    isProtected = isProtected,
    protectedHeaderB64 = null,
    protectedMetadataJson = null,
    remoteLocatorJson = null,
    favorite = favorite,
    rating = rating?.coerceIn(1, 5)?.toUByte(),
    playCount = playCount.coerceAtLeast(0L).toULong(),
    durationSecs = durationSecs?.coerceAtLeast(0L)?.toULong(),
    artist = artist,
    album = album,
    capturedAtUnix = null,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
    trashedAtUnix = trashedAtUnix,
)

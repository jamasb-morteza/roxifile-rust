package com.roxifile.mobile.state

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.roxifile.mesh.DevicePowerReader
import com.roxifile.mesh.MeshPowerWorker
import com.roxifile.mesh.MeshTransferForegroundService
import com.roxifile.mesh.NativeMeshBridge
import com.roxifile.mesh.PairingLinkParser
import com.roxifile.mesh.ParsedPairingLink
import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.core.AndroidSecretKeystore
import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.FolderSummary
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.LanReceiverSession
import com.roxifile.mobile.core.MobileCoreGateway
import com.roxifile.mobile.core.OnDeviceMixSummary
import com.roxifile.mobile.core.PlaybackSyncDecisionAction
import com.roxifile.mobile.core.PlaylistSummary
import com.roxifile.mobile.core.ProxyCheckResult
import com.roxifile.mobile.core.RemoteSyncChangeSummary
import com.roxifile.mobile.core.ShareDeliveryContextSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.core.WorkloadKind
import com.roxifile.mobile.gallery.CameraBackupPolicy
import com.roxifile.mobile.gallery.CameraBackupPrefs
import com.roxifile.mobile.gallery.CameraBackupWorker
import com.roxifile.mobile.gallery.LocalThumbnailLoader
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppThemeMode
import com.roxifile.mobile.i18n.stringsFor
import com.roxifile.mobile.media.EqPreset
import com.roxifile.mobile.media.MusicPlayerUiState
import com.roxifile.mobile.media.RoxiMusicController
import com.roxifile.mobile.mesh.LanTransferLinkParser
import com.roxifile.mobile.server.ApiConflictException
import com.roxifile.mobile.server.EncryptedGrantLists
import com.roxifile.mobile.server.RoxiServerApiClient
import com.roxifile.mobile.server.ServerCloudSnapshot
import com.roxifile.mobile.server.TasteSignalSubmission
import com.roxifile.mobile.vault.LocalVaultStore
import com.roxifile.mobile.vault.VaultUnlockedSession
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID

/**
 * Pure Kotlin state controller decoupled from Android framework APIs for fast JVM unit tests.
 */
class RoxiAppController(
    private val gateway: MobileCoreGateway,
    private val scope: CoroutineScope,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val hasSecret: (String) -> Boolean = { false },
    private val readSecret: (String) -> ByteArray? = { null },
    private val saveSecret: (String, ByteArray) -> Unit = { _, _ -> },
    private val deleteSecret: (String) -> Unit = {},
    private val persistPreferences: (AppLanguage, AppThemeMode, Boolean) -> Unit = { _, _, _ -> },
    initialLanguage: AppLanguage = AppLanguage.EN,
    initialThemeMode: AppThemeMode = AppThemeMode.SYSTEM,
    initialOnboardingCompleted: Boolean = false,
    private val distributionChannel: String = "android_direct_apk",
) {
    private var recommendationJob: Job? = null
    private val _uiState = MutableStateFlow(
        RoxiAppUiState(
            language = initialLanguage,
            themeMode = initialThemeMode,
            onboardingCompleted = initialOnboardingCompleted,
            billing = BillingUiState(distributionChannel = distributionChannel),
        ),
    )
    val uiState: StateFlow<RoxiAppUiState> = _uiState.asStateFlow()

    fun bootstrap(
        onWifi: Boolean = true,
        batteryPercent: Int = 80,
        charging: Boolean = false,
        onPlaybackStateLoaded: ((List<ItemSummary>, String?, Long, List<String>) -> Unit)? = null,
    ) {
        scope.launch {
            val loaded = withContext(ioDispatcher) {
                val model = gateway.mobileDeviceModel()
                val drives = gateway.listDrives()
                val secrets = drives.filter { hasSecret(it.keystoreAlias) }.map { it.id }.toSet()
                val usage = gateway.cacheUsage()
                val link = gateway.loadServerLink()
                val playlists = gateway.listPlaylists()
                val playlistCounts = playlists.associate { it.id to gateway.getPlaylistItems(it.id).size }
                val wakeSecs = gateway.recommendedWakeIntervalSecs(onWifi, batteryPercent, charging)
                val selectedId = _uiState.value.selectedDriveId?.takeIf { id -> drives.any { it.id == id } }
                    ?: drives.firstOrNull()?.id
                val folders = if (selectedId != null) gateway.listFolders(selectedId, null) else emptyList()
                val items = if (selectedId != null) gateway.listItems(selectedId, null, _uiState.value.showTrash) else emptyList()
                val audio = gateway.searchItems("", null, ItemKind.AUDIO)
                val cachedIds = audio.filter {
                    gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, it.id) != null
                }.map { it.id }.toSet()
                val protectedMedia = drives.flatMap { gateway.listProtectedItems(it.id) }
                val media = gateway.searchItems("", null, ItemKind.IMAGE) +
                    gateway.searchItems("", null, ItemKind.VIDEO) +
                    protectedMedia
                val playback = gateway.loadPlaybackState()
                val mixes = runCatching {
                    gateway.computeOnDeviceMixes(java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY), 15)
                }.getOrDefault(emptyList())
                val cachedBilling = runCatching { gateway.loadCachedEntitlements() }.getOrNull()
                val billingPolicy = runCatching {
                    gateway.resolveMobileBillingPolicy(_uiState.value.billing.market, distributionChannel)
                }.getOrNull()
                val doneOnboarding = _uiState.value.onboardingCompleted || drives.isNotEmpty()
                BootstrapData(
                    model, drives, secrets, usage, link, playlists, playlistCounts, wakeSecs,
                    selectedId, folders, items, audio, cachedIds, media, playback, doneOnboarding, mixes,
                    cachedBilling, billingPolicy,
                )
            }
            val wasDone = _uiState.value.onboardingCompleted
            _uiState.update {
                it.copy(
                    initialized = true,
                    deviceModel = loaded.model,
                    drives = loaded.drives,
                    secretSavedDriveIds = loaded.secrets,
                    cacheUsage = loaded.usage,
                    serverLink = loaded.link,
                    playlists = loaded.playlists,
                    playlistTrackCounts = loaded.playlistCounts,
                    recommendedWakeSecs = loaded.wakeSecs,
                    selectedDriveId = loaded.selectedId,
                    folderStack = emptyList(),
                    folders = loaded.folders,
                    items = loaded.items,
                    allAudioItems = loaded.audio,
                    cachedItemIds = loaded.cachedIds,
                    allMediaItems = loaded.media,
                    recommendations = it.recommendations.copy(onDeviceMixes = loaded.onDeviceMixes),
                    billing = it.billing.copy(
                        distributionChannel = distributionChannel,
                        allowsExternalWebCheckout = loaded.billingPolicy?.allowsExternalWebCheckout ?: it.billing.allowsExternalWebCheckout,
                        allowedRails = loaded.billingPolicy?.allowedRails ?: it.billing.allowedRails,
                        cachedEntitlements = loaded.cachedBilling ?: it.billing.cachedEntitlements,
                    ),
                    onboardingCompleted = loaded.onboardingCompleted,
                )
            }
            loaded.playback?.let { pb ->
                onPlaybackStateLoaded?.invoke(loaded.audio, pb.currentItemId, pb.positionMs, pb.queueIds)
            }
            if (loaded.onboardingCompleted && !wasDone) {
                persistPrefs()
            }
        }
    }

    fun toggleLanguage() {
        val next = if (_uiState.value.language == AppLanguage.EN) AppLanguage.FA else AppLanguage.EN
        selectLanguage(next)
    }

    fun selectLanguage(language: AppLanguage) {
        _uiState.update { it.copy(language = language) }
        persistPrefs()
    }

    fun selectTheme(themeMode: AppThemeMode) {
        _uiState.update { it.copy(themeMode = themeMode) }
        persistPrefs()
    }

    fun completeOnboardingStandalone() {
        _uiState.update { it.copy(onboardingCompleted = true, activeTab = AppDestination.FILES) }
        persistPrefs()
    }

    fun onboardingAddTelegramDrive() {
        _uiState.update {
            it.copy(
                onboardingCompleted = true,
                activeTab = AppDestination.DRIVES,
                drivesSubTab = DrivesSubTab.DIRECT,
                openAddDriveOnEntry = true,
            )
        }
        persistPrefs()
    }

    fun onboardingCreateLocalWorkspace() {
        val strings = stringsFor(_uiState.value.language)
        addDrive(
            kind = DriveKind.LOCAL_FOLDER,
            label = strings.driveKindLocalFolder,
            peerId = null,
            botToken = null,
            proxyUrl = null,
            switchToFiles = true,
            markOnboardingComplete = true,
        )
    }

    fun selectTab(tab: AppDestination) {
        _uiState.update { it.copy(activeTab = tab) }
    }

    fun selectDrivesSubTab(subTab: DrivesSubTab) {
        _uiState.update { it.copy(drivesSubTab = subTab) }
    }

    fun consumeOpenAddDrive() {
        _uiState.update { it.copy(openAddDriveOnEntry = false) }
    }

    fun consumeSnackbar() {
        _uiState.update { it.copy(snackbarMessage = null) }
    }

    fun postSnackbar(message: String) {
        _uiState.update { it.copy(snackbarMessage = message) }
    }

    fun validateProxy(rawUrl: String): Result<ProxyCheckResult> = gateway.validateProxyRoute(rawUrl)

    fun addDrive(
        kind: DriveKind,
        label: String,
        peerId: String?,
        botToken: String?,
        proxyUrl: String?,
        switchToFiles: Boolean = false,
        markOnboardingComplete: Boolean = false,
    ) {
        val strings = stringsFor(_uiState.value.language)
        scope.launch {
            val result = withContext(ioDispatcher) {
                runCatching {
                    val trimmedProxy = proxyUrl?.trim()?.takeIf { it.isNotEmpty() }
                    if (trimmedProxy != null) {
                        gateway.validateProxyRoute(trimmedProxy).getOrThrow()
                    }
                    val id = "drv_${UUID.randomUUID().toString().replace("-", "").take(12)}"
                    val alias = "roxi_drive_$id"
                    if (!botToken.isNullOrBlank()) {
                        val bytes = botToken.trim().toByteArray(Charsets.UTF_8)
                        try {
                            saveSecret(alias, bytes)
                        } finally {
                            bytes.fill(0)
                        }
                    }
                    val now = System.currentTimeMillis() / 1000L
                    val record = DriveSummary(
                        id = id,
                        kind = kind,
                        label = label.trim().ifEmpty { kind.name },
                        sessionLabel = gateway.mobileDeviceModel(),
                        keystoreAlias = alias,
                        telegramPeerId = peerId?.trim()?.takeIf { it.isNotEmpty() },
                        proxyUrl = trimmedProxy,
                        enabled = true,
                        createdAtUnix = now,
                        updatedAtUnix = now,
                    )
                    gateway.upsertDrive(record)
                    record
                }
            }
            result.fold(
                onSuccess = { created ->
                    if (markOnboardingComplete) {
                        _uiState.update { it.copy(onboardingCompleted = true) }
                        persistPrefs()
                    }
                    _uiState.update {
                        it.copy(
                            selectedDriveId = created.id,
                            folderStack = emptyList(),
                            activeTab = if (switchToFiles) AppDestination.FILES else it.activeTab,
                            snackbarMessage = strings.msgDriveAdded,
                        )
                    }
                    refreshCatalogState()
                },
                onFailure = { err -> postSnackbar(err.message ?: strings.addDriveProxyInvalid) },
            )
        }
    }

    fun toggleDriveEnabled(drive: DriveSummary, enabled: Boolean) {
        scope.launch {
            withContext(ioDispatcher) {
                gateway.upsertDrive(drive.copy(enabled = enabled, updatedAtUnix = System.currentTimeMillis() / 1000L))
            }
            refreshCatalogState()
        }
    }

    fun deleteDrive(drive: DriveSummary) {
        val strings = stringsFor(_uiState.value.language)
        scope.launch {
            withContext(ioDispatcher) {
                deleteSecret(drive.keystoreAlias)
                gateway.deleteDrive(drive.id)
            }
            _uiState.update {
                it.copy(
                    folderStack = if (it.selectedDriveId == drive.id) emptyList() else it.folderStack,
                    snackbarMessage = strings.msgDriveDeleted,
                )
            }
            refreshCatalogState()
        }
    }

    fun selectDrive(driveId: String) {
        _uiState.update {
            it.copy(selectedDriveId = driveId, folderStack = emptyList(), searchQuery = "", searchResults = emptyList())
        }
        refreshCatalogState()
    }

    fun openFolder(folder: FolderSummary) {
        _uiState.update { it.copy(folderStack = it.folderStack + FolderCrumb(folder.id, folder.name)) }
        refreshCatalogState()
    }

    fun navigateBreadcrumb(index: Int) {
        _uiState.update { it.copy(folderStack = if (index < 0) emptyList() else it.folderStack.take(index + 1)) }
        refreshCatalogState()
    }

    fun toggleTrash() {
        _uiState.update { it.copy(showTrash = !it.showTrash, searchQuery = "", searchResults = emptyList()) }
        refreshCatalogState()
    }

    fun updateSearchQuery(query: String) {
        _uiState.update { it.copy(searchQuery = query) }
        val driveId = _uiState.value.selectedDriveId
        if (query.isBlank()) {
            _uiState.update { it.copy(searchResults = emptyList()) }
            return
        }
        scope.launch {
            val found = withContext(ioDispatcher) { gateway.searchItems(query, driveId, null) }
            if (_uiState.value.searchQuery == query) {
                _uiState.update { it.copy(searchResults = found) }
            }
        }
    }

    fun createFolder(name: String) {
        val driveId = _uiState.value.selectedDriveId ?: return
        val parentId = _uiState.value.currentFolderId
        val now = System.currentTimeMillis() / 1000L
        scope.launch {
            withContext(ioDispatcher) {
                gateway.upsertFolder(
                    FolderSummary(
                        id = "fld_${UUID.randomUUID().toString().replace("-", "").take(12)}",
                        driveId = driveId,
                        parentId = parentId,
                        name = name.trim(),
                        createdAtUnix = now,
                        updatedAtUnix = now,
                    ),
                )
            }
            refreshCatalogState()
        }
    }

    fun deleteFolder(folder: FolderSummary) {
        scope.launch {
            withContext(ioDispatcher) { gateway.deleteFolder(folder.id) }
            refreshCatalogState()
        }
    }

    fun toggleFavorite(item: ItemSummary) {
        scope.launch {
            withContext(ioDispatcher) { gateway.setItemFavorite(item.id, !item.favorite) }
            refreshCatalogState()
        }
    }

    fun setItemRating(item: ItemSummary, rating: Int?) {
        scope.launch {
            withContext(ioDispatcher) { gateway.setItemRating(item.id, rating) }
            val updatedItem = item.copy(rating = rating)
            _uiState.update { cur ->
                val curTrack = cur.musicPlayer.currentItem
                cur.copy(
                    musicPlayer = if (curTrack?.id == item.id) cur.musicPlayer.copy(currentItem = updatedItem) else cur.musicPlayer,
                )
            }
            refreshCatalogState()
        }
    }

    fun renameItem(item: ItemSummary, newName: String) {
        scope.launch {
            withContext(ioDispatcher) {
                runCatching { gateway.renameItem(item.id, newName) }
            }.onFailure { err -> postSnackbar(err.message ?: "Rename failed") }
            refreshCatalogState()
        }
    }

    fun loadItemTags(itemId: String) {
        scope.launch {
            val tags = withContext(ioDispatcher) { gateway.listItemTags(itemId) }
            _uiState.update { it.copy(itemTags = it.itemTags + (itemId to tags)) }
        }
    }

    fun saveItemTags(item: ItemSummary, tags: List<String>) {
        scope.launch {
            withContext(ioDispatcher) { gateway.setItemTags(item.id, tags) }
            _uiState.update { it.copy(itemTags = it.itemTags + (item.id to tags)) }
            if (_uiState.value.searchQuery.isNotBlank()) {
                updateSearchQuery(_uiState.value.searchQuery)
            }
        }
    }

    fun createPlaylist(name: String, description: String, initialItemIds: List<String>) {
        scope.launch {
            withContext(ioDispatcher) {
                val id = "pl_${UUID.randomUUID().toString().replace("-", "").take(12)}"
                gateway.createPlaylist(id, name.trim(), description.trim())
                if (initialItemIds.isNotEmpty()) {
                    gateway.setPlaylistItems(id, initialItemIds.distinct())
                }
            }
            refreshCatalogState()
        }
    }

    fun deletePlaylist(playlist: PlaylistSummary) {
        scope.launch {
            withContext(ioDispatcher) { gateway.deletePlaylist(playlist.id) }
            refreshCatalogState()
        }
    }

    fun addTrackToPlaylist(playlist: PlaylistSummary, track: ItemSummary) {
        scope.launch {
            withContext(ioDispatcher) {
                val existing = gateway.getPlaylistItems(playlist.id).map { it.id }
                if (track.id !in existing) {
                    gateway.setPlaylistItems(playlist.id, existing + track.id)
                }
            }
            refreshCatalogState()
        }
    }

    fun loadPlaylistItems(playlistId: String, onLoaded: (List<ItemSummary>) -> Unit) {
        scope.launch {
            val items = withContext(ioDispatcher) { gateway.getPlaylistItems(playlistId) }
            onLoaded(items)
        }
    }

    fun pinPlaylistOffline(playlist: PlaylistSummary, onWifi: Boolean, batteryPercent: Int, charging: Boolean) {
        scope.launch {
            val summary = withContext(ioDispatcher) {
                val check = gateway.checkWorkload(WorkloadKind.OFFLINE_PLAYLIST_SYNC, onWifi, batteryPercent, charging, 0)
                if (check.isFailure) {
                    return@withContext check.exceptionOrNull()?.message ?: "Blocked by power policy"
                }
                val tracks = gateway.getPlaylistItems(playlist.id)
                var pinned = 0
                for (t in tracks) {
                    if (gateway.setOfflinePinned(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, t.id, true)) {
                        pinned++
                    }
                }
                "Pinned $pinned/${tracks.size} tracks offline"
            }
            postSnackbar(summary)
            refreshCatalogState()
        }
    }

    fun setItemOfflinePinned(item: ItemSummary, pinned: Boolean) {
        val strings = stringsFor(_uiState.value.language)
        scope.launch {
            val updated = withContext(ioDispatcher) {
                gateway.setOfflinePinned(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, item.id, pinned)
            }
            val usage = withContext(ioDispatcher) { gateway.cacheUsage() }
            _uiState.update {
                it.copy(
                    cacheUsage = usage,
                    snackbarMessage = if (!updated) {
                        strings.msgAudioNotCached
                    } else if (pinned) {
                        strings.msgPinnedOffline
                    } else {
                        strings.msgUnpinnedOffline
                    },
                )
            }
        }
    }

    fun setItemTrashed(item: ItemSummary, trashed: Boolean) {
        scope.launch {
            withContext(ioDispatcher) { gateway.setItemTrashed(item.id, trashed) }
            refreshCatalogState()
        }
    }

    fun deleteItemPermanently(item: ItemSummary) {
        scope.launch {
            withContext(ioDispatcher) {
                runCatching { gateway.removeOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, item.id) }
                gateway.deleteItem(item.id)
            }
            refreshCatalogState()
        }
    }

    fun reconcileCache() {
        val strings = stringsFor(_uiState.value.language)
        scope.launch {
            val (report, usage) = withContext(ioDispatcher) { gateway.reconcileCache() to gateway.cacheUsage() }
            val removedTotal = report.removedTempFiles + report.removedOrphanBlobs + report.removedStaleRows
            _uiState.update {
                it.copy(cacheUsage = usage, snackbarMessage = "${strings.msgReconciled}: $removedTotal")
            }
        }
    }

    fun connectServerLink(
        serverUrl: String,
        userId: String,
        tokenAlias: String,
        tokenBytes: ByteArray,
        snapshot: ServerCloudSnapshot,
    ) {
        val strings = stringsFor(_uiState.value.language)
        recommendationJob?.cancel()
        scope.launch {
            withContext(ioDispatcher) {
                try {
                    saveSecret(tokenAlias, tokenBytes)
                } finally {
                    tokenBytes.fill(0)
                }
                gateway.saveServerLink(serverUrl, userId, tokenAlias)
            }
            _uiState.update {
                it.copy(
                    recommendations = RecommendationsUiState(onDeviceMixes = it.recommendations.onDeviceMixes),
                    serverCloud = ServerCloudUiState(connecting = false, snapshot = snapshot, errorMessage = null),
                    snackbarMessage = strings.settingsConnectedSuccess,
                )
            }
            refreshCatalogState()
        }
    }

    fun disconnectServerLink() {
        recommendationJob?.cancel()
        val strings = stringsFor(_uiState.value.language)
        scope.launch {
            withContext(ioDispatcher) {
                val existing = gateway.loadServerLink()
                if (existing != null) {
                    deleteSecret(existing.tokenKeystoreAlias)
                }
                gateway.disconnectServerLink()
            }
            _uiState.update {
                it.copy(
                    serverLink = null,
                    serverCloud = ServerCloudUiState(),
                    sharingHub = SharingHubUiState(),
                    cloudMusic = CloudMusicUiState(),
                    crossDeviceSync = CrossDeviceSyncUiState(),
                    recommendations = RecommendationsUiState(onDeviceMixes = it.recommendations.onDeviceMixes),
                    billing = BillingUiState(
                        market = it.billing.market,
                        distributionChannel = distributionChannel,
                        allowsExternalWebCheckout = it.billing.allowsExternalWebCheckout,
                        allowedRails = it.billing.allowedRails,
                    ),
                    snackbarMessage = strings.settingsDisconnectSuccess,
                )
            }
            refreshCatalogState()
        }
    }

    // --- Four-Path Sharing Delivery (ROXI-MOBILE.11) ---

    fun openShareItem(item: ItemSummary) {
        val cur = _uiState.value
        val plan = buildSharePlan(item, offline24x7 = false, hasApp = true, cur = cur)
        _uiState.update {
            it.copy(
                shareItem = ShareItemUiState(
                    open = true,
                    item = item,
                    recipientOffline24x7 = false,
                    recipientHasRoxifileApp = true,
                    plan = plan,
                ),
            )
        }
    }

    fun updateShareOptions(offline24x7: Boolean, hasApp: Boolean) {
        val cur = _uiState.value
        val item = cur.shareItem.item ?: return
        val plan = buildSharePlan(item, offline24x7, hasApp, cur)
        _uiState.update {
            it.copy(
                shareItem = it.shareItem.copy(
                    recipientOffline24x7 = offline24x7,
                    recipientHasRoxifileApp = hasApp,
                    plan = plan,
                ),
            )
        }
    }

    fun dismissShareItem() {
        _uiState.update { it.copy(shareItem = ShareItemUiState()) }
    }

    private fun buildSharePlan(
        item: ItemSummary,
        offline24x7: Boolean,
        hasApp: Boolean,
        cur: RoxiAppUiState,
    ) = gateway.planFourPathShare(
        ShareDeliveryContextSummary(
            itemKind = item.kind,
            sizeBytes = item.sizeBytes,
            isProtected = item.isProtected,
            hasPublicChannelLocator = !item.isProtected && item.kind == ItemKind.AUDIO,
            hasLocalCachedBlob = item.id in cur.cachedItemIds || item.isProtected,
            serverConnected = cur.serverLink != null,
            hasSharingWriteScope = cur.serverCloud.snapshot?.grantedScopes?.contains("sharing:read") == true ||
                cur.serverLink != null,
            hasCloudBridgeAvailable = cur.serverLink != null,
            hasWebSession = cur.serverLink != null,
            recipientOffline24x7 = offline24x7,
            recipientHasRoxifileApp = hasApp,
        ),
    )

    // --- Mode B Sharing & Workspaces Hub (ROXI-MOBILE.12) ---

    private fun withModeBToken(block: suspend (serverUrl: String, token: String) -> Unit): Job? {
        val link = _uiState.value.serverLink ?: return null
        return scope.launch {
            val tokenBytes = withContext(ioDispatcher) { readSecret(link.tokenKeystoreAlias) }
            if (tokenBytes == null) {
                _uiState.update {
                    it.copy(
                        sharingHub = it.sharingHub.copy(
                            busy = false,
                            errorMessage = "API token missing from keystore.",
                        ),
                    )
                }
                return@launch
            }
            val token = String(tokenBytes, Charsets.UTF_8)
            tokenBytes.fill(0)
            if (link == _uiState.value.serverLink) block(link.serverUrl, token)
        }
    }

    fun openSharingHub() {
        _uiState.update { it.copy(sharingHub = it.sharingHub.copy(open = true, errorMessage = null)) }
        if (_uiState.value.serverLink != null) {
            refreshSharingHub()
        }
    }

    fun closeSharingHub() {
        _uiState.update { it.copy(sharingHub = it.sharingHub.copy(open = false, lastCreatedToken = null)) }
    }

    fun refreshSharingHub() {
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = true, errorMessage = null)) }
            val result = withContext(ioDispatcher) {
                val outgoing = RoxiServerApiClient.listOutgoingShareLinks(serverUrl, token).getOrDefault(emptyList())
                val incoming = RoxiServerApiClient.listIncomingShares(serverUrl, token).getOrDefault(emptyList())
                val requests = RoxiServerApiClient.listFileRequests(serverUrl, token).getOrDefault(emptyList())
                val grants = RoxiServerApiClient.listEncryptedGrants(serverUrl, token)
                    .getOrDefault(EncryptedGrantLists(emptyList(), emptyList()))
                val trusted = RoxiServerApiClient.listTrustedRecipients(serverUrl, token).getOrDefault(emptyList())
                val workspaces = RoxiServerApiClient.listWorkspaces(serverUrl, token).getOrDefault(emptyList())
                Triple(Triple(outgoing, incoming, requests), Triple(grants, trusted, workspaces), Unit)
            }
            _uiState.update {
                it.copy(
                    sharingHub = it.sharingHub.copy(
                        busy = false,
                        outgoingLinks = result.first.first,
                        incomingShares = result.first.second,
                        fileRequests = result.first.third,
                        encryptedGrants = result.second.first,
                        trustedRecipients = result.second.second,
                        workspaces = result.second.third,
                    ),
                )
            }
        }
    }

    fun createShareLink(targetFileId: Long, audience: String, recipientUserId: Long?) {
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = true, errorMessage = null)) }
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.createShareLink(
                    serverUrl = serverUrl,
                    token = token,
                    targetKind = "file",
                    targetId = targetFileId,
                    audience = audience.ifBlank { "public" },
                    recipientUserId = if (audience == "recipient") recipientUserId else null,
                )
            }
            res.fold(
                onSuccess = { created ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                busy = false,
                                lastCreatedToken = created.token,
                                outgoingLinks = listOf(created.link) + it.sharingHub.outgoingLinks,
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = false, errorMessage = err.message)) }
                },
            )
        }
    }

    fun revokeShareLink(linkId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.revokeShareLink(serverUrl, token, linkId) }
            res.fold(
                onSuccess = { updated ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                outgoingLinks = it.sharingHub.outgoingLinks.map { l -> if (l.id == linkId) updated else l },
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun saveIncomingShare(shareLinkId: String, copiedName: String) {
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = true, errorMessage = null)) }
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.saveSharedFileToLibrary(serverUrl, token, shareLinkId, copiedName)
            }
            res.fold(
                onSuccess = {
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(busy = false),
                            snackbarMessage = "${stringsFor(it.language).hubSaveToLibraryButton}: $copiedName",
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = false, errorMessage = err.message)) }
                },
            )
        }
    }

    fun createFileRequest(name: String, maxSubmissions: Int?) {
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = true, errorMessage = null)) }
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.createFileRequest(serverUrl, token, name, maxSubmissions)
            }
            res.fold(
                onSuccess = { created ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                busy = false,
                                lastCreatedToken = created.token,
                                fileRequests = listOf(created.request) + it.sharingHub.fileRequests,
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = false, errorMessage = err.message)) }
                },
            )
        }
    }

    fun revokeFileRequest(requestId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.revokeFileRequest(serverUrl, token, requestId) }
            res.fold(
                onSuccess = { updated ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                fileRequests = it.sharingHub.fileRequests.map { r -> if (r.id == requestId) updated else r },
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun revokeEncryptedGrant(grantId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.revokeEncryptedGrant(serverUrl, token, grantId) }
            res.fold(
                onSuccess = { updated ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                encryptedGrants = it.sharingHub.encryptedGrants.copy(
                                    outgoing = it.sharingHub.encryptedGrants.outgoing.map { g -> if (g.id == grantId) updated else g },
                                ),
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun createWorkspace(name: String) {
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = true, errorMessage = null)) }
            val res = withContext(ioDispatcher) { RoxiServerApiClient.createWorkspace(serverUrl, token, name) }
            res.fold(
                onSuccess = { ws ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                busy = false,
                                workspaces = listOf(ws) + it.sharingHub.workspaces,
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(busy = false, errorMessage = err.message)) }
                },
            )
        }
    }

    fun selectWorkspace(workspaceId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.getWorkspaceDetail(serverUrl, token, workspaceId) }
            res.fold(
                onSuccess = { detail ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(selectedWorkspace = detail)) }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun inviteWorkspaceMember(workspaceId: String, email: String, role: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.inviteWorkspaceMember(serverUrl, token, workspaceId, email, role)
            }
            res.fold(
                onSuccess = { created ->
                    _uiState.update {
                        it.copy(sharingHub = it.sharingHub.copy(lastCreatedToken = created.token))
                    }
                    selectWorkspace(workspaceId)
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun acceptWorkspaceInvitation(inviteToken: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.acceptWorkspaceInvitation(serverUrl, token, inviteToken)
            }
            res.fold(
                onSuccess = { ws ->
                    _uiState.update {
                        it.copy(
                            sharingHub = it.sharingHub.copy(
                                workspaces = (listOf(ws) + it.sharingHub.workspaces.filterNot { w -> w.id == ws.id }),
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun postWorkspaceComment(workspaceId: String, body: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.postWorkspaceComment(serverUrl, token, workspaceId, body)
            }
            res.fold(
                onSuccess = { selectWorkspace(workspaceId) },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun markWorkspaceRead(workspaceId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.markWorkspaceRead(serverUrl, token, workspaceId) }
            res.fold(
                onSuccess = { selectWorkspace(workspaceId) },
                onFailure = { err ->
                    _uiState.update { it.copy(sharingHub = it.sharingHub.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    // --- Cloud/Collaborative Playlists & Discover (ROXI-MOBILE.13) ---

    fun refreshCloudMusic() {
        refreshCloudRecommendations()
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(busy = true, errorMessage = null)) }
            val res = withContext(ioDispatcher) {
                val mine = RoxiServerApiClient.listCloudPlaylists(serverUrl, token)
                val q = _uiState.value.cloudMusic.discoverQuery
                val disc = RoxiServerApiClient.discoverPublicPlaylists(serverUrl, token, q)
                val curators = RoxiServerApiClient.fetchVerifiedCurators(serverUrl, token, q)
                Triple(mine.getOrDefault(emptyList()), disc.getOrDefault(emptyList()), curators.getOrDefault(emptyList()))
            }
            _uiState.update {
                it.copy(
                    cloudMusic = it.cloudMusic.copy(
                        busy = false,
                        cloudPlaylists = res.first,
                        discoveredPlaylists = res.second,
                        verifiedCurators = res.third,
                    ),
                )
            }
        }
    }

    // --- Three-Layer Music Recommendations (ROXI-MOBILE.14) ---

    fun refreshOnDeviceMixes(hourOfDay: Int = java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY)) {
        scope.launch {
            val mixes = withContext(ioDispatcher) {
                runCatching { gateway.computeOnDeviceMixes(hourOfDay, 15) }.getOrDefault(emptyList())
            }
            _uiState.update { it.copy(recommendations = it.recommendations.copy(onDeviceMixes = mixes)) }
        }
    }

    fun refreshCloudRecommendations() {
        if (_uiState.value.recommendations.syncingTaste) return
        recommendationJob?.cancel()
        recommendationJob = withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(recommendations = it.recommendations.copy(loading = true, lastStatus = null)) }
            val result = withContext(ioDispatcher) { RoxiServerApiClient.fetchMediaRecommendations(serverUrl, token) }
            _uiState.update {
                it.copy(
                    recommendations = it.recommendations.copy(
                        loading = false,
                        cloudRecommendations = result.getOrNull(),
                        lastStatus = result.exceptionOrNull()?.message,
                    ),
                )
            }
        }
    }

    fun syncOptInTasteSignals() = updateTasteSignals(withdraw = false)

    fun withdrawOptInTasteSignals() = updateTasteSignals(withdraw = true)

    fun selectBillingMarket(market: String) {
        val clean = if (market == "iran") "iran" else "international"
        scope.launch {
            val policy = withContext(ioDispatcher) {
                runCatching { gateway.resolveMobileBillingPolicy(clean, distributionChannel) }.getOrNull()
            }
            _uiState.update {
                it.copy(
                    billing = it.billing.copy(
                        market = clean,
                        allowsExternalWebCheckout = policy?.allowsExternalWebCheckout ?: it.billing.allowsExternalWebCheckout,
                        allowedRails = policy?.allowedRails ?: it.billing.allowedRails,
                        errorMessage = null,
                    ),
                )
            }
            if (_uiState.value.serverLink != null) {
                refreshBilling()
            }
        }
    }

    fun refreshBilling() {
        val market = _uiState.value.billing.market
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(billing = it.billing.copy(loading = true, errorMessage = null)) }
            val result = withContext(ioDispatcher) {
                val entRes = RoxiServerApiClient.fetchBillingEntitlements(serverUrl, token)
                val catRes = RoxiServerApiClient.fetchBillingCatalog(serverUrl, token, market, distributionChannel)
                entRes.onSuccess { ent ->
                    val cache = com.roxifile.mobile.core.BillingEntitlementCacheSummary(
                        planTier = ent.effectiveTier,
                        subscriptionStatus = ent.subscription?.status,
                        s3EdgeStorageBytes = ent.capabilities.s3EdgeStorageBytes,
                        aiCreditsBalance = ent.capabilities.aiCreditsBalance,
                        musicProFeatures = ent.capabilities.musicProFeatures,
                        alwaysOnCloudShareBridge = ent.capabilities.alwaysOnCloudShareBridge,
                        crossDeviceSync = ent.capabilities.crossDeviceSync,
                        managedWanMeshRelay = ent.capabilities.managedWanMeshRelay,
                        workspacesRbacAndEncrypted = ent.capabilities.workspacesRbacAndEncrypted,
                        hostedAiAndMcp = ent.capabilities.hostedAiAndMcp,
                        gatesEnforced = ent.gatesEnforced,
                        zeroPrivacyPenaltyGuaranteed = ent.capabilities.zeroPrivacyPenaltyGuaranteed,
                        updatedAtUnix = System.currentTimeMillis() / 1000L,
                    )
                    runCatching { gateway.saveCachedEntitlements(cache) }
                }
                Triple(entRes, catRes, runCatching { gateway.loadCachedEntitlements() }.getOrNull())
            }
            val (entRes, catRes, cached) = result
            val err = entRes.exceptionOrNull()?.message ?: catRes.exceptionOrNull()?.message
            _uiState.update {
                it.copy(
                    billing = it.billing.copy(
                        loading = false,
                        cachedEntitlements = cached ?: it.billing.cachedEntitlements,
                        catalog = catRes.getOrNull() ?: it.billing.catalog,
                        allowedRails = catRes.getOrNull()?.allowedRails?.map { r -> r.rail } ?: it.billing.allowedRails,
                        allowsExternalWebCheckout = catRes.getOrNull()?.channelAllowsExternalWebCheckout
                            ?: it.billing.allowsExternalWebCheckout,
                        errorMessage = err,
                    ),
                )
            }
        }
    }

    private fun updateTasteSignals(withdraw: Boolean) {
        val strings = stringsFor(_uiState.value.language)
        if (_uiState.value.recommendations.syncingTaste) return
        recommendationJob?.cancel()
        recommendationJob = withModeBToken { serverUrl, token ->
            _uiState.update {
                it.copy(recommendations = it.recommendations.copy(loading = false, syncingTaste = true, lastStatus = null))
            }
            val result = withContext(ioDispatcher) {
                runCatching {
                    if (withdraw) {
                        val status = RoxiServerApiClient.withdrawTasteSignals(serverUrl, token).getOrThrow()
                        check(!status.consentGranted && status.signalCount == 0L)
                    } else {
                        // A cached grant may already have been revoked on another device.
                        val current = RoxiServerApiClient.fetchMediaRecommendations(serverUrl, token, 1).getOrThrow()
                        check(current.tasteConsentGranted) { strings.recConsentRequired }
                        ensureActive()
                        val signals = gateway.buildPseudonymousTasteSignals(30).map {
                            TasteSignalSubmission(it.fingerprintHex, it.playWeight, it.completionRatioBp)
                        }
                        check(signals.isNotEmpty()) { strings.recNoSignals }
                        ensureActive()
                        val status = RoxiServerApiClient.submitTasteSignals(serverUrl, token, signals).getOrThrow()
                        check(status.consentGranted && status.signalCount == signals.size.toLong())
                    }
                }
            }
            val message = if (withdraw) strings.recTasteWithdrawnMsg else strings.recTasteSyncedMsg
            _uiState.update {
                it.copy(
                    recommendations = it.recommendations.copy(
                        syncingTaste = false,
                        cloudRecommendations = null,
                        lastStatus = result.exceptionOrNull()?.message ?: message,
                    ),
                    snackbarMessage = if (result.isSuccess) message else it.snackbarMessage,
                )
            }
            if (result.isSuccess) {
                recommendationJob = null
                refreshCloudRecommendations()
            }
        }
    }

    fun discoverPublicPlaylists(query: String) {
        _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(discoverQuery = query)) }
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) {
                val playlists = RoxiServerApiClient.discoverPublicPlaylists(serverUrl, token, query)
                val curators = RoxiServerApiClient.fetchVerifiedCurators(serverUrl, token, query)
                playlists to curators.getOrDefault(emptyList())
            }
            res.first.fold(
                onSuccess = { list ->
                    _uiState.update {
                        it.copy(
                            cloudMusic = it.cloudMusic.copy(
                                discoveredPlaylists = list,
                                verifiedCurators = res.second,
                                errorMessage = null,
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun createCloudPlaylist(name: String, visibility: String, collaborative: Boolean) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.createCloudPlaylist(
                    serverUrl = serverUrl,
                    token = token,
                    name = name,
                    visibility = visibility.ifBlank { "private" },
                    collaborative = collaborative,
                )
            }
            res.fold(
                onSuccess = { pl ->
                    _uiState.update {
                        it.copy(cloudMusic = it.cloudMusic.copy(cloudPlaylists = listOf(pl) + it.cloudMusic.cloudPlaylists))
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun toggleCloudPlaylistFollow(playlistId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.togglePlaylistFollow(serverUrl, token, playlistId) }
            res.fold(
                onSuccess = { toggle ->
                    _uiState.update { cur ->
                        val nextSet = if (toggle.active) cur.cloudMusic.followedIds + playlistId else cur.cloudMusic.followedIds - playlistId
                        cur.copy(
                            cloudMusic = cur.cloudMusic.copy(
                                followedIds = nextSet,
                                discoveredPlaylists = cur.cloudMusic.discoveredPlaylists.map { p ->
                                    if (p.id == playlistId) p.copy(followerCount = toggle.count) else p
                                },
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun toggleCloudPlaylistLike(playlistId: String) {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) { RoxiServerApiClient.togglePlaylistLike(serverUrl, token, playlistId) }
            res.fold(
                onSuccess = { toggle ->
                    _uiState.update { cur ->
                        val nextSet = if (toggle.active) cur.cloudMusic.likedIds + playlistId else cur.cloudMusic.likedIds - playlistId
                        cur.copy(
                            cloudMusic = cur.cloudMusic.copy(
                                likedIds = nextSet,
                                discoveredPlaylists = cur.cloudMusic.discoveredPlaylists.map { p ->
                                    if (p.id == playlistId) p.copy(likeCount = toggle.count) else p
                                },
                            ),
                        )
                    }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    fun upsertCloudPlaylistCollaborator(playlistId: String, email: String, role: String = "contributor") {
        withModeBToken { serverUrl, token ->
            val res = withContext(ioDispatcher) {
                RoxiServerApiClient.upsertPlaylistCollaborator(serverUrl, token, playlistId, email, role)
            }
            res.fold(
                onSuccess = {
                    _uiState.update { it.copy(snackbarMessage = "${stringsFor(it.language).musicAddCollaborator}: $email") }
                },
                onFailure = { err ->
                    _uiState.update { it.copy(cloudMusic = it.cloudMusic.copy(errorMessage = err.message)) }
                },
            )
        }
    }

    // --- Cross-Device Sync (ROXI-MOBILE.13) ---

    fun syncCrossDeviceNow(deviceLabel: String = "RoxiFile Android") {
        val strings = stringsFor(_uiState.value.language)
        withModeBToken { serverUrl, token ->
            _uiState.update { it.copy(crossDeviceSync = it.crossDeviceSync.copy(syncing = true, lastStatus = null)) }
            val result = withContext(ioDispatcher) {
                runCatching {
                    val cursorBefore = gateway.loadSyncCursor()
                    val delta = RoxiServerApiClient.fetchSyncDelta(serverUrl, token, cursorBefore.catalogCursorUnix, 50)
                        .getOrThrow()
                    val applyRes = gateway.applyRemoteSyncDelta(
                        nextCursorUnix = delta.nextCursorUnix,
                        changes = delta.changes.map { entry ->
                            RemoteSyncChangeSummary(
                                remoteId = "${entry.kind}:${entry.id}",
                                kind = entry.kind,
                                parentRemoteId = entry.directoryId,
                                name = entry.name,
                                sizeBytes = entry.sizeBytes,
                                sha256Hex = entry.sha256,
                                metadataRevision = entry.metadataRevision,
                                trashed = entry.trashed,
                                updatedAtUnix = entry.updatedAtUnix,
                            )
                        },
                        deviceLabel = deviceLabel,
                    )

                    val remotePb = RoxiServerApiClient.fetchPlaybackSyncState(serverUrl, token).getOrNull()
                    var finalPbRev = cursorBefore.playbackRevision
                    var statusMsg = strings.syncDoneMessage
                    if (remotePb != null) {
                        val decision = gateway.reconcilePlaybackResume(
                            remoteTrackIdentity = remotePb.trackIdentity,
                            remotePositionMs = remotePb.positionMs,
                            remoteQueue = remotePb.queueIdentities,
                            remoteRevision = remotePb.revision,
                            remoteUpdatedAtUnix = remotePb.updatedAtUnix,
                        )
                        finalPbRev = decision.revision
                        if (decision.action == PlaybackSyncDecisionAction.PUSH_LOCAL) {
                            val pushRes = RoxiServerApiClient.pushPlaybackSyncState(
                                serverUrl = serverUrl,
                                token = token,
                                trackIdentity = decision.currentItemId,
                                positionMs = decision.positionMs,
                                queueIdentities = decision.queueIds,
                                deviceLabel = deviceLabel,
                                expectedRevision = remotePb.revision,
                            )
                            pushRes.fold(
                                onSuccess = { pushed ->
                                    finalPbRev = pushed.revision
                                    gateway.markPlaybackRevision(pushed.revision, deviceLabel)
                                },
                                onFailure = { err ->
                                    if (err is ApiConflictException) {
                                        statusMsg = strings.syncConflictMessage
                                    }
                                },
                            )
                        }
                    } else {
                        val localPb = gateway.loadPlaybackState()
                        if (localPb != null && localPb.currentItemId != null) {
                            val pushRes = RoxiServerApiClient.pushPlaybackSyncState(
                                serverUrl = serverUrl,
                                token = token,
                                trackIdentity = localPb.currentItemId,
                                positionMs = localPb.positionMs,
                                queueIdentities = localPb.queueIds,
                                deviceLabel = deviceLabel,
                                expectedRevision = 0L,
                            )
                            pushRes.getOrNull()?.let { pushed ->
                                finalPbRev = pushed.revision
                                gateway.markPlaybackRevision(pushed.revision, deviceLabel)
                            }
                        }
                    }

                    val cursorAfter = gateway.loadSyncCursor()
                    CrossDeviceSyncUiState(
                        syncing = false,
                        catalogCursorUnix = applyRes.nextCursorUnix,
                        mirroredItemCount = applyRes.mirrorTotalCount.toInt(),
                        playbackRevision = finalPbRev,
                        lastDeviceLabel = cursorAfter.lastDeviceLabel,
                        lastSyncedAtUnix = cursorAfter.lastSyncedAtUnix,
                        lastStatus = statusMsg,
                    )
                }
            }
            result.fold(
                onSuccess = { syncState ->
                    _uiState.update { it.copy(crossDeviceSync = syncState, snackbarMessage = syncState.lastStatus) }
                },
                onFailure = { err ->
                    _uiState.update {
                        it.copy(
                            crossDeviceSync = it.crossDeviceSync.copy(
                                syncing = false,
                                lastStatus = err.message ?: "Sync failed",
                            ),
                        )
                    }
                },
            )
        }
    }

    fun refreshCatalogState() {
        scope.launch {
            val cur = _uiState.value
            val loaded = withContext(ioDispatcher) {
                val drives = gateway.listDrives()
                val secrets = drives.filter { hasSecret(it.keystoreAlias) }.map { it.id }.toSet()
                val selectedId = cur.selectedDriveId?.takeIf { id -> drives.any { it.id == id } }
                    ?: drives.firstOrNull()?.id
                val folderId = if (selectedId == cur.selectedDriveId) cur.currentFolderId else null
                val folders = if (selectedId != null && !cur.showTrash) {
                    gateway.listFolders(selectedId, folderId)
                } else {
                    emptyList()
                }
                val items = if (selectedId != null) {
                    gateway.listItems(selectedId, if (cur.showTrash) null else folderId, cur.showTrash).let { list ->
                        if (cur.showTrash) list.filter { it.trashedAtUnix != null } else list
                    }
                } else {
                    emptyList()
                }
                val searchResults = if (cur.searchQuery.isNotBlank()) {
                    gateway.searchItems(cur.searchQuery, selectedId, null)
                } else {
                    emptyList()
                }
                val audio = gateway.searchItems("", null, ItemKind.AUDIO)
                val cachedIds = audio.filter {
                    gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, it.id) != null
                }.map { it.id }.toSet()
                val protectedMedia = drives.flatMap { gateway.listProtectedItems(it.id) }
                val media = gateway.searchItems("", null, ItemKind.IMAGE) +
                    gateway.searchItems("", null, ItemKind.VIDEO) +
                    protectedMedia
                val playlists = gateway.listPlaylists()
                val playlistCounts = playlists.associate { it.id to gateway.getPlaylistItems(it.id).size }
                val usage = gateway.cacheUsage()
                val link = gateway.loadServerLink()
                val cursor = gateway.loadSyncCursor()
                val mirrorCount = gateway.listRemoteCatalogMirror(false).size
                RefreshData(
                    drives, secrets, selectedId, folders, items, searchResults,
                    audio, cachedIds, media, playlists, playlistCounts, usage, link,
                    cursor, mirrorCount,
                )
            }
            _uiState.update {
                it.copy(
                    drives = loaded.drives,
                    secretSavedDriveIds = loaded.secrets,
                    selectedDriveId = loaded.selectedId,
                    folderStack = if (loaded.selectedId == it.selectedDriveId) it.folderStack else emptyList(),
                    folders = loaded.folders,
                    items = loaded.items,
                    searchResults = loaded.searchResults,
                    allAudioItems = loaded.audio,
                    cachedItemIds = loaded.cachedIds,
                    allMediaItems = loaded.media,
                    playlists = loaded.playlists,
                    playlistTrackCounts = loaded.playlistCounts,
                    cacheUsage = loaded.usage,
                    serverLink = loaded.link,
                    crossDeviceSync = it.crossDeviceSync.copy(
                        catalogCursorUnix = loaded.syncCursor.catalogCursorUnix,
                        mirroredItemCount = loaded.mirrorCount,
                        playbackRevision = loaded.syncCursor.playbackRevision,
                        lastDeviceLabel = loaded.syncCursor.lastDeviceLabel,
                        lastSyncedAtUnix = loaded.syncCursor.lastSyncedAtUnix,
                    ),
                )
            }
        }
    }

    fun updateMeshState(transform: (MeshUiState) -> MeshUiState) {
        _uiState.update { it.copy(mesh = transform(it.mesh)) }
    }

    fun updateMusicPlayer(state: MusicPlayerUiState) {
        _uiState.update { it.copy(musicPlayer = state) }
    }

    fun updateCameraBackupState(policy: CameraBackupPolicy) {
        _uiState.update { it.copy(cameraBackup = policy) }
    }

    fun updateVaultState(transform: (VaultUiState) -> VaultUiState) {
        _uiState.update { it.copy(vault = transform(it.vault)) }
    }

    fun updateDirectLanState(transform: (DirectLanUiState) -> DirectLanUiState) {
        _uiState.update { it.copy(directLan = transform(it.directLan)) }
    }

    fun updateServerCloudState(transform: (ServerCloudUiState) -> ServerCloudUiState) {
        _uiState.update { it.copy(serverCloud = transform(it.serverCloud)) }
    }

    private fun persistPrefs() {
        val cur = _uiState.value
        persistPreferences(cur.language, cur.themeMode, cur.onboardingCompleted)
    }

    private data class BootstrapData(
        val model: String,
        val drives: List<DriveSummary>,
        val secrets: Set<String>,
        val usage: com.roxifile.mobile.core.CacheSummary,
        val link: com.roxifile.mobile.core.ServerLinkSummary?,
        val playlists: List<PlaylistSummary>,
        val playlistCounts: Map<String, Int>,
        val wakeSecs: Long,
        val selectedId: String?,
        val folders: List<FolderSummary>,
        val items: List<ItemSummary>,
        val audio: List<ItemSummary>,
        val cachedIds: Set<String>,
        val media: List<ItemSummary>,
        val playback: com.roxifile.mobile.core.PlaybackStateSummary?,
        val onboardingCompleted: Boolean,
        val onDeviceMixes: List<OnDeviceMixSummary>,
        val cachedBilling: com.roxifile.mobile.core.BillingEntitlementCacheSummary?,
        val billingPolicy: com.roxifile.mobile.core.MobileBillingPolicySummary?,
    )

    private data class RefreshData(
        val drives: List<DriveSummary>,
        val secrets: Set<String>,
        val selectedId: String?,
        val folders: List<FolderSummary>,
        val items: List<ItemSummary>,
        val searchResults: List<ItemSummary>,
        val audio: List<ItemSummary>,
        val cachedIds: Set<String>,
        val media: List<ItemSummary>,
        val playlists: List<PlaylistSummary>,
        val playlistCounts: Map<String, Int>,
        val usage: com.roxifile.mobile.core.CacheSummary,
        val link: com.roxifile.mobile.core.ServerLinkSummary?,
        val syncCursor: com.roxifile.mobile.core.SyncCursorSummary,
        val mirrorCount: Int,
    )
}

class RoxiAppViewModel(application: Application) : AndroidViewModel(application) {
    private val appContext = application.applicationContext
    private val uiPrefs = appContext.getSharedPreferences(UI_PREFS_NAME, Context.MODE_PRIVATE)
    private val meshPrefs = appContext.getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
    private val keystore = AndroidSecretKeystore(appContext)
    private val gateway = UniFfiMobileCoreGateway.openForApp(appContext)
    private val vaultStore = LocalVaultStore.forApp(appContext)
    private var unlockedVault: VaultUnlockedSession? = null
    private var activeLanReceiver: LanReceiverSession? = null
    private val lanInboxDir: File = File(appContext.noBackupFilesDir, "lan-inbox").apply { mkdirs() }
    private var pendingDecryptItem: ItemSummary? = null
    private var pendingRecoveryKitToSave: String? = null

    val thumbnailLoader = LocalThumbnailLoader { itemId ->
        gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, itemId)
    }

    private val musicController = RoxiMusicController(
        context = appContext,
        scope = viewModelScope,
        resolveLocalPath = { itemId -> gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, itemId) },
        onListen = { itemId, seconds, duration, hour ->
            viewModelScope.launch(Dispatchers.IO) {
                runCatching { gateway.recordListeningEvent(itemId, seconds, duration, hour) }
                    .onSuccess {
                        controller.refreshCatalogState()
                        controller.refreshOnDeviceMixes()
                    }
            }
        },
        onPersistPlaybackState = { itemId, posMs, queueIds ->
            viewModelScope.launch(Dispatchers.IO) {
                runCatching { gateway.savePlaybackState(itemId, posMs, queueIds) }
            }
        },
    )

    val controller = RoxiAppController(
        gateway = gateway,
        scope = viewModelScope,
        hasSecret = { alias -> keystore.hasSecret(alias) },
        readSecret = { alias -> runCatching { keystore.loadSecret(alias) }.getOrNull() },
        saveSecret = { alias, bytes -> keystore.saveSecret(alias, bytes) },
        deleteSecret = { alias ->
            keystore.deleteSecret(alias)
            vaultStore.deleteEnvelope(alias.removePrefix("roxi_drive_"))
        },
        persistPreferences = { lang, theme, done ->
            uiPrefs.edit()
                .putString(KEY_LANGUAGE, lang.code)
                .putString(KEY_THEME, theme.name)
                .putBoolean(KEY_ONBOARDING_DONE, done)
                .apply()
        },
        initialLanguage = AppLanguage.fromCode(uiPrefs.getString(KEY_LANGUAGE, null)),
        initialThemeMode = AppThemeMode.fromName(uiPrefs.getString(KEY_THEME, null)),
        initialOnboardingCompleted = uiPrefs.getBoolean(KEY_ONBOARDING_DONE, false),
        distributionChannel = com.roxifile.mesh.BuildConfig.ROXIFILE_DISTRIBUTION_CHANNEL,
    )

    val uiState: StateFlow<RoxiAppUiState> = controller.uiState

    init {
        val minBattery = meshPrefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20)
        val wifiOnly = meshPrefs.getBoolean(MeshPowerWorker.KEY_WIFI_ONLY, true)
        NativeMeshBridge.init(minBattery, wifiOnly)

        val power = DevicePowerReader.snapshot(appContext)
        controller.updateCameraBackupState(CameraBackupPrefs.load(appContext))
        controller.bootstrap(power.onWifi, power.batteryPercent, power.charging) { audio, itemId, posMs, queueIds ->
            musicController.restoreSavedState(audio, itemId, posMs, queueIds)
        }
        refreshMeshState()

        viewModelScope.launch {
            musicController.state.collect { playerState ->
                controller.updateMusicPlayer(playerState)
            }
        }
    }

    override fun onCleared() {
        stopDirectLanReceive()
        lockVaultInternal()
        thumbnailLoader.clear()
        musicController.release()
        super.onCleared()
    }

    // --- Direct Encrypted LAN P2P (ROXI-MOBILE.09) ---

    fun startDirectLanReceive() {
        viewModelScope.launch {
            controller.updateDirectLanState { it.copy(busy = true, lastStatus = null) }
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    activeLanReceiver?.stop()
                    val session = gateway.startLanReceiver(lanInboxDir, bindPort = 0)
                    val info = session.info
                    val shareLink = LanTransferLinkParser.build(info.ipHint, info.port, info.transferId, info.ticketSecret)
                    Triple(session, info, shareLink)
                }
            }
            result.fold(
                onSuccess = { (session, info, link) ->
                    activeLanReceiver = session
                    controller.updateDirectLanState {
                        it.copy(
                            busy = false,
                            receiving = true,
                            ipHint = info.ipHint,
                            port = info.port,
                            shareLink = link,
                            receivedFiles = listLanInboxFiles(),
                        )
                    }
                    appendMeshLog("LAN P2P receiver listening on ${info.ipHint}:${info.port}")
                },
                onFailure = { err ->
                    controller.updateDirectLanState {
                        it.copy(busy = false, receiving = false, lastStatus = err.message ?: "Failed to start receiver")
                    }
                },
            )
        }
    }

    fun stopDirectLanReceive() {
        activeLanReceiver?.stop()
        activeLanReceiver = null
        controller.updateDirectLanState {
            it.copy(
                receiving = false,
                shareLink = null,
                receivedFiles = listLanInboxFiles(),
            )
        }
    }

    fun copyLanShareLink(link: String) {
        val strings = stringsFor(uiState.value.language)
        val cm = appContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        cm?.setPrimaryClip(ClipData.newPlainText("RoxiFile LAN Transfer Link", link))
        controller.postSnackbar(strings.lanLinkCopied)
    }

    fun sendDocumentOverDirectLan(uri: Uri) {
        val strings = stringsFor(uiState.value.language)
        val parsed = LanTransferLinkParser.parse(uiState.value.directLan.peerLinkInput)
        if (parsed == null) {
            controller.updateDirectLanState { it.copy(lastStatus = strings.lanInvalidLink) }
            return
        }
        viewModelScope.launch {
            controller.updateDirectLanState { it.copy(busy = true, lastStatus = null) }
            val power = DevicePowerReader.snapshot(appContext)
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    gateway.checkWorkload(WorkloadKind.MESH_LAN_TRANSFER, power.onWifi, power.batteryPercent, power.charging, 0)
                        .getOrThrow()
                    gateway.sendDocumentOverDirectLan(
                        context = appContext,
                        uri = uri,
                        peerAddr = parsed.peerAddr,
                        transferId = parsed.transferId,
                        ticketSecret = parsed.ticketSecret,
                    )
                }
            }
            result.fold(
                onSuccess = { out ->
                    controller.updateDirectLanState {
                        it.copy(
                            busy = false,
                            lastStatus = "${strings.lanTransferSuccess}: ${out.bytesTransferred} B (${out.sha256Hex.take(10)}…)",
                        )
                    }
                    appendMeshLog("Direct LAN sent ${out.bytesTransferred} B to ${parsed.peerAddr}")
                },
                onFailure = { err ->
                    controller.updateDirectLanState { it.copy(busy = false, lastStatus = err.message ?: "LAN send failed") }
                },
            )
        }
    }

    fun importLanReceivedFile(fileName: String) {
        val driveId = uiState.value.selectedDriveId ?: uiState.value.drives.firstOrNull()?.id ?: return
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val imported = withContext(Dispatchers.IO) {
                val safe = File(lanInboxDir, fileName)
                if (!safe.canonicalPath.startsWith(lanInboxDir.canonicalPath + File.separator) || !safe.isFile) {
                    return@withContext false
                }
                runCatching {
                    gateway.importDocumentUri(appContext, Uri.fromFile(safe), driveId, uiState.value.currentFolderId)
                    true
                }.getOrDefault(false)
            }
            if (imported) {
                controller.postSnackbar(strings.msgImported)
                controller.refreshCatalogState()
            } else {
                controller.postSnackbar("Import failed")
            }
        }
    }

    private fun listLanInboxFiles(): List<String> =
        lanInboxDir.listFiles()?.filter { it.isFile && !it.name.endsWith(".roxifile.part") }
            ?.sortedByDescending { it.lastModified() }
            ?.map { it.name }
            .orEmpty()

    // --- Optional Mode B RoxiFile Server Connect (ROXI-MOBILE.10) ---

    fun connectModeBServer(rawServerUrl: String, rawToken: String) {
        controller.updateServerCloudState { it.copy(connecting = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                RoxiServerApiClient.connectAndSnapshot(rawServerUrl, rawToken)
            }
            res.fold(
                onSuccess = { snapshot ->
                    val tokenBytes = rawToken.trim().toByteArray(Charsets.UTF_8)
                    controller.connectServerLink(
                        serverUrl = snapshot.serverUrl,
                        userId = "api_token",
                        tokenAlias = MODE_B_TOKEN_ALIAS,
                        tokenBytes = tokenBytes,
                        snapshot = snapshot,
                    )
                },
                onFailure = { err ->
                    controller.updateServerCloudState {
                        it.copy(connecting = false, errorMessage = err.message ?: "Connection failed")
                    }
                },
            )
        }
    }

    fun refreshModeBSnapshot() {
        val link = uiState.value.serverLink ?: return
        controller.updateServerCloudState { it.copy(connecting = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                val tokenBytes = runCatching { keystore.loadSecret(link.tokenKeystoreAlias) }.getOrNull()
                    ?: return@withContext Result.failure(IllegalStateException("Saved API token missing from Android Keystore."))
                val token = String(tokenBytes, Charsets.UTF_8)
                tokenBytes.fill(0)
                RoxiServerApiClient.connectAndSnapshot(link.serverUrl, token)
            }
            res.fold(
                onSuccess = { snapshot ->
                    controller.updateServerCloudState {
                        it.copy(connecting = false, snapshot = snapshot, errorMessage = null)
                    }
                },
                onFailure = { err ->
                    controller.updateServerCloudState {
                        it.copy(connecting = false, errorMessage = err.message ?: "Refresh failed")
                    }
                },
            )
        }
    }

    // --- Files & SAF ---

    fun importDocumentUri(uri: Uri) {
        val driveId = uiState.value.selectedDriveId ?: return
        val folderId = uiState.value.currentFolderId
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching { gateway.importDocumentUri(appContext, uri, driveId, folderId) }
            }
            result.fold(
                onSuccess = {
                    controller.postSnackbar(strings.msgImported)
                    controller.refreshCatalogState()
                },
                onFailure = { err -> controller.postSnackbar(err.message ?: "Import failed") },
            )
        }
    }

    fun indexSafFolderIntoSelectedDrive(uri: Uri) {
        val driveId = uiState.value.selectedDriveId ?: return
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val count = withContext(Dispatchers.IO) {
                runCatching { gateway.indexSafFolderIntoDrive(appContext, uri.toString(), driveId).first }.getOrNull()
            }
            if (count != null) {
                controller.postSnackbar("${strings.msgSafIndexed}: $count")
                controller.refreshCatalogState()
            } else {
                controller.postSnackbar("SAF indexing failed")
            }
        }
    }

    fun syncAudioFolderSaf(uri: Uri) {
        val driveId = uiState.value.selectedDriveId ?: uiState.value.drives.firstOrNull()?.id ?: return
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val indexed = withContext(Dispatchers.IO) {
                runCatching { gateway.indexSafFolderIntoDrive(appContext, uri.toString(), driveId, audioOnly = true) }.getOrNull()
            }
            if (indexed != null) {
                val (count, audioIds) = indexed
                if (audioIds.isNotEmpty()) {
                    val label = SafStorageBridge.friendlyTreeLabel(uri.toString())
                    controller.createPlaylist(label, "Synced local audio folder", audioIds)
                }
                controller.postSnackbar("${strings.msgSafIndexed}: $count")
                controller.refreshCatalogState()
            } else {
                controller.postSnackbar("Audio folder sync failed")
            }
        }
    }

    // --- Media3 Music Player ---

    fun playAudioItem(item: ItemSummary) {
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val path = withContext(Dispatchers.IO) {
                gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, item.id)
            }
            if (path == null) {
                controller.postSnackbar(strings.msgAudioNotCached)
            } else {
                musicController.playSingleItem(item, path)
            }
        }
    }

    fun playQueue(items: List<ItemSummary>, startIndex: Int) {
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val ok = withContext(Dispatchers.IO) {
                items.getOrNull(startIndex)?.let {
                    gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, it.id) != null
                } ?: false
            }
            if (!ok) {
                controller.postSnackbar(strings.msgAudioNotCached)
            } else {
                musicController.playQueue(items, startIndex)
            }
        }
    }

    fun playPlaylist(playlist: PlaylistSummary) {
        controller.loadPlaylistItems(playlist.id) { tracks ->
            if (tracks.isNotEmpty()) playQueue(tracks, 0)
        }
    }

    fun pinPlaylistOffline(playlist: PlaylistSummary) {
        val power = DevicePowerReader.snapshot(appContext)
        controller.pinPlaylistOffline(playlist, power.onWifi, power.batteryPercent, power.charging)
    }

    fun addToQueue(item: ItemSummary) = musicController.addToQueue(item)
    fun removeFromQueue(index: Int) = musicController.removeFromQueue(index)
    fun moveQueueItem(from: Int, to: Int) = musicController.moveQueueItem(from, to)
    fun clearQueue() = musicController.clearQueue()
    fun togglePlayPause() = musicController.togglePlayPause()
    fun skipNext() = musicController.skipNext()
    fun skipPrevious() = musicController.skipPrevious()
    fun seekTo(positionMs: Long) = musicController.seekTo(positionMs)
    fun toggleShuffle() = musicController.toggleShuffle()
    fun cycleRepeatMode() = musicController.cycleRepeatMode()
    fun setPlaybackSpeed(speed: Float) = musicController.setPlaybackSpeed(speed)
    fun setCrossfadeSecs(secs: Int) = musicController.setCrossfadeSecs(secs)
    fun setEqEnabled(enabled: Boolean) = musicController.setEqEnabled(enabled)
    fun applyEqPreset(preset: EqPreset) = musicController.applyEqPreset(preset)
    fun setEqBandLevel(bandIndex: Int, levelMb: Int) = musicController.setEqBandLevel(bandIndex, levelMb)
    fun stopAudio() = musicController.stop()

    // --- Opt-in Camera Backup ---

    fun updateCameraBackupPolicy(policy: CameraBackupPolicy) {
        CameraBackupPrefs.save(appContext, policy)
        CameraBackupPrefs.syncSchedule(appContext, policy)
        controller.updateCameraBackupState(policy)
    }

    fun onCameraBackupFolderPicked(uri: Uri) {
        val cur = uiState.value.cameraBackup
        val destId = cur.destinationDriveId ?: uiState.value.selectedDriveId ?: uiState.value.drives.firstOrNull()?.id
        updateCameraBackupPolicy(cur.copy(sourceTreeUri = uri.toString(), destinationDriveId = destId))
    }

    fun runCameraBackupNow() {
        val policy = uiState.value.cameraBackup
        viewModelScope.launch {
            val power = DevicePowerReader.snapshot(appContext)
            withContext(Dispatchers.IO) {
                CameraBackupWorker.executeBackupCycle(appContext, gateway, policy, power.onWifi, power.batteryPercent, power.charging)
            }
            val updated = CameraBackupPrefs.load(appContext)
            controller.updateCameraBackupState(updated)
            updated.lastStatusMessage?.let { controller.postSnackbar(it) }
            controller.refreshCatalogState()
        }
    }

    // --- On-Device ROXIF001 Vault ---

    fun openVaultForDrive(driveId: String?) {
        val targetId = driveId ?: uiState.value.selectedDriveId ?: uiState.value.drives.firstOrNull()?.id ?: return
        val drive = uiState.value.drives.firstOrNull { it.id == targetId } ?: return
        val hasVault = vaultStore.hasEnvelope(targetId)
        val isUnlocked = unlockedVault?.driveId == targetId
        controller.updateVaultState {
            VaultUiState(
                open = true,
                driveId = targetId,
                driveLabel = drive.label,
                hasVault = hasVault,
                unlocked = isUnlocked,
                errorMessage = null,
            )
        }
        if (isUnlocked) {
            loadProtectedItemsForUnlockedVault()
        }
    }

    fun closeVault() {
        controller.updateVaultState { it.copy(open = false, pendingRecoveryKitJson = null, errorMessage = null) }
    }

    fun lockVault() {
        lockVaultInternal()
        controller.updateVaultState {
            it.copy(unlocked = false, pendingRecoveryKitJson = null, protectedItems = emptyList(), errorMessage = null)
        }
    }

    private fun lockVaultInternal() {
        unlockedVault?.zeroize()
        unlockedVault = null
    }

    fun createVault(password: String) {
        val driveId = uiState.value.vault.driveId ?: return
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val ctx = LocalVaultStore.localVaultContextForDrive(driveId)
                    val created = gateway.vaultCreate(password, ctx)
                    vaultStore.saveEnvelope(driveId, created.envelope)
                    val kitJson = LocalVaultStore.encodeRecoveryKitJson(ctx, created.recoverySecret, created.envelope)
                    Triple(ctx, created, kitJson)
                }
            }
            res.fold(
                onSuccess = { (ctx, _, kitJson) ->
                    lockVaultInternal()
                    unlockedVault = VaultUnlockedSession(driveId, ctx, password.toCharArray(), isRecovery = false)
                    controller.updateVaultState {
                        it.copy(
                            busy = false,
                            hasVault = true,
                            unlocked = true,
                            pendingRecoveryKitJson = kitJson,
                            errorMessage = null,
                        )
                    }
                    loadProtectedItemsForUnlockedVault()
                },
                onFailure = { err ->
                    controller.updateVaultState { it.copy(busy = false, errorMessage = err.message) }
                },
            )
        }
    }

    fun unlockVaultWithPassword(password: String) {
        val driveId = uiState.value.vault.driveId ?: return
        val strings = stringsFor(uiState.value.language)
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val ok = withContext(Dispatchers.IO) {
                val env = vaultStore.loadEnvelope(driveId) ?: return@withContext null
                val ctx = LocalVaultStore.localVaultContextForDrive(driveId)
                runCatching {
                    if (gateway.vaultVerifyUnlock(env, password, ctx, isRecovery = false)) ctx else null
                }.getOrNull()
            }
            if (ok != null) {
                lockVaultInternal()
                unlockedVault = VaultUnlockedSession(driveId, ok, password.toCharArray(), isRecovery = false)
                controller.updateVaultState { it.copy(busy = false, unlocked = true, errorMessage = null) }
                loadProtectedItemsForUnlockedVault()
            } else {
                controller.updateVaultState { it.copy(busy = false, errorMessage = strings.vaultUnlockFailed) }
            }
        }
    }

    fun unlockVaultWithRecoveryJson(rawJson: String) {
        val driveId = uiState.value.vault.driveId ?: return
        val strings = stringsFor(uiState.value.language)
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val unlocked = withContext(Dispatchers.IO) {
                val ctx = LocalVaultStore.localVaultContextForDrive(driveId)
                runCatching {
                    val secret = gateway.vaultReadRecoveryKit(rawJson, ctx)
                    val env = vaultStore.loadEnvelope(driveId) ?: LocalVaultStore.decodeRecoveryKitEnvelope(rawJson)
                    if (gateway.vaultVerifyUnlock(env, secret, ctx, isRecovery = true)) {
                        vaultStore.saveEnvelope(driveId, env)
                        ctx to secret
                    } else {
                        null
                    }
                }.getOrNull()
            }
            if (unlocked != null) {
                val (ctx, secret) = unlocked
                lockVaultInternal()
                unlockedVault = VaultUnlockedSession(driveId, ctx, secret.toCharArray(), isRecovery = true)
                controller.updateVaultState { it.copy(busy = false, hasVault = true, unlocked = true, errorMessage = null) }
                loadProtectedItemsForUnlockedVault()
            } else {
                controller.updateVaultState { it.copy(busy = false, errorMessage = strings.vaultUnlockFailed) }
            }
        }
    }

    fun encryptFileIntoVault(uri: Uri) {
        val session = unlockedVault ?: return
        val strings = stringsFor(uiState.value.language)
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val env = vaultStore.loadEnvelope(session.driveId) ?: error("Vault envelope missing")
                    gateway.importEncryptedDocumentUri(
                        context = appContext,
                        uri = uri,
                        driveId = session.driveId,
                        folderId = null,
                        envelope = env,
                        credential = session.credentialString(),
                        isRecovery = session.isRecovery,
                        vaultContext = session.context,
                    )
                }
            }
            res.fold(
                onSuccess = {
                    controller.updateVaultState { it.copy(busy = false) }
                    controller.postSnackbar(strings.vaultFileEncrypted)
                    loadProtectedItemsForUnlockedVault()
                    controller.refreshCatalogState()
                },
                onFailure = { err ->
                    controller.updateVaultState { it.copy(busy = false, errorMessage = err.message) }
                },
            )
        }
    }

    fun prepareDecryptExport(item: ItemSummary): String {
        pendingDecryptItem = item
        val display = uiState.value.vault.protectedItems.firstOrNull { it.item.id == item.id }?.decryptedName ?: item.name
        return display.removeSuffix(".roxif")
    }

    fun executeDecryptExportToUri(destUri: Uri) {
        val item = pendingDecryptItem ?: return
        pendingDecryptItem = null
        val session = unlockedVault ?: return
        val strings = stringsFor(uiState.value.language)
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val env = vaultStore.loadEnvelope(session.driveId) ?: error("Vault envelope missing")
                    gateway.exportDecryptedItemToUri(
                        context = appContext,
                        item = item,
                        destUri = destUri,
                        envelope = env,
                        credential = session.credentialString(),
                        isRecovery = session.isRecovery,
                        vaultContext = session.context,
                    )
                }
            }
            res.fold(
                onSuccess = {
                    controller.updateVaultState { it.copy(busy = false) }
                    controller.postSnackbar(strings.vaultFileDecrypted)
                },
                onFailure = { err ->
                    controller.updateVaultState { it.copy(busy = false, errorMessage = err.message) }
                },
            )
        }
    }

    fun exportRecoveryKit() {
        val session = unlockedVault ?: return
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val env = vaultStore.loadEnvelope(session.driveId) ?: error("Vault envelope missing")
                    val (rotatedEnv, json) = gateway.vaultCreateRecoveryKitJson(
                        env,
                        session.credentialString(),
                        session.context,
                        session.isRecovery,
                    )
                    vaultStore.saveEnvelope(session.driveId, rotatedEnv)
                    val newSecret = if (session.isRecovery) {
                        gateway.vaultReadRecoveryKit(json, session.context)
                    } else {
                        null
                    }
                    json to newSecret
                }
            }
            res.fold(
                onSuccess = { (json, newSecret) ->
                    if (newSecret != null) {
                        lockVaultInternal()
                        unlockedVault = VaultUnlockedSession(session.driveId, session.context, newSecret.toCharArray(), isRecovery = true)
                    }
                    controller.updateVaultState { it.copy(busy = false, pendingRecoveryKitJson = json) }
                },
                onFailure = { err ->
                    controller.updateVaultState { it.copy(busy = false, errorMessage = err.message) }
                },
            )
        }
    }

    fun copyRecoveryKitToClipboard(json: String) {
        val strings = stringsFor(uiState.value.language)
        val cm = appContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        cm?.setPrimaryClip(ClipData.newPlainText("RoxiFile Recovery Kit", json))
        controller.postSnackbar(strings.vaultRecoveryCopied)
    }

    fun prepareSaveRecoveryKit(json: String) {
        pendingRecoveryKitToSave = json
    }

    fun writePendingRecoveryKitToUri(uri: Uri) {
        val json = pendingRecoveryKitToSave ?: return
        pendingRecoveryKitToSave = null
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                appContext.contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(json.toByteArray(Charsets.UTF_8))
                    out.flush()
                }
            }
        }
    }

    fun dismissRecoveryKitPreview() {
        controller.updateVaultState { it.copy(pendingRecoveryKitJson = null) }
    }

    fun changeVaultPassword(newPassword: String) {
        val session = unlockedVault ?: return
        val strings = stringsFor(uiState.value.language)
        controller.updateVaultState { it.copy(busy = true, errorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val env = vaultStore.loadEnvelope(session.driveId) ?: error("Vault envelope missing")
                    val rotated = gateway.vaultChangePassword(
                        env,
                        session.credentialString(),
                        newPassword,
                        session.context,
                        session.isRecovery,
                    )
                    vaultStore.saveEnvelope(session.driveId, rotated)
                }
            }
            res.fold(
                onSuccess = {
                    lockVaultInternal()
                    unlockedVault = VaultUnlockedSession(session.driveId, session.context, newPassword.toCharArray(), isRecovery = false)
                    controller.updateVaultState { it.copy(busy = false) }
                    controller.postSnackbar(strings.vaultPasswordChanged)
                },
                onFailure = { err ->
                    controller.updateVaultState { it.copy(busy = false, errorMessage = err.message) }
                },
            )
        }
    }

    private fun loadProtectedItemsForUnlockedVault() {
        val session = unlockedVault ?: return
        viewModelScope.launch {
            val list = withContext(Dispatchers.IO) {
                val env = vaultStore.loadEnvelope(session.driveId) ?: return@withContext emptyList()
                gateway.listProtectedItems(session.driveId).map { item ->
                    val metaEnv = gateway.decodeProtectedMetadataJson(item.protectedMetadataJson)
                    val decrypted = if (metaEnv != null) {
                        runCatching {
                            gateway.vaultDecryptMetadata(
                                env,
                                session.credentialString(),
                                session.context,
                                session.isRecovery,
                                item.id,
                                metaEnv,
                            )
                        }.getOrNull()
                    } else {
                        null
                    }
                    ProtectedItemDisplay(
                        item = item,
                        decryptedName = decrypted?.name ?: item.name,
                        decryptedTags = decrypted?.tags.orEmpty(),
                        decryptedDescription = decrypted?.description.orEmpty(),
                    )
                }
            }
            controller.updateVaultState { it.copy(protectedItems = list) }
        }
    }

    // --- Mesh P2P Agent integration (preserves ROXI-21B.16 behavior) ---

    fun refreshMeshState() {
        val power = DevicePowerReader.snapshot(appContext)
        val devName = meshPrefs.getString(MeshPowerWorker.KEY_DEVICE_NAME, null).orEmpty()
        val srv = meshPrefs.getString(MeshPowerWorker.KEY_SERVER_URL, null).orEmpty()
        val tok = meshPrefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, null).orEmpty()
        val wifiOnly = meshPrefs.getBoolean(MeshPowerWorker.KEY_WIFI_ONLY, true)
        val treeUri = meshPrefs.getString(MeshPowerWorker.KEY_SHARED_TREE_URI, null)
        val connected = devName.isNotBlank() && srv.isNotBlank() && tok.isNotBlank()
        controller.updateMeshState {
            it.copy(
                connected = connected,
                deviceName = devName,
                serverUrl = srv,
                serverInput = it.serverInput.ifBlank { srv },
                deviceNameInput = it.deviceNameInput.ifBlank { devName.ifBlank { Build.MODEL } },
                showConnectCard = if (connected) it.showConnectCard && it.showManualSetup else true,
                wifiOnly = wifiOnly,
                sharedTreeUri = treeUri,
                sharedFolderLabel = treeUri?.let { u -> SafStorageBridge.friendlyTreeLabel(u) }.orEmpty(),
                onWifi = power.onWifi,
                batteryPercent = power.batteryPercent,
                charging = power.charging,
                badgeTone = if (connected) MeshBadgeTone.OK else MeshBadgeTone.WARN,
            )
        }
    }

    fun copyChannelReferenceLink(peer: String, messageId: Long, title: String?) {
        val strings = stringsFor(uiState.value.language)
        gateway.buildChannelReferenceUri(peer, messageId, title).fold(
            onSuccess = { uri ->
                val cm = appContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                cm?.setPrimaryClip(ClipData.newPlainText("RoxiFile Channel Reference", uri))
                controller.postSnackbar(strings.shareChannelLinkCopied)
            },
            onFailure = {
                controller.postSnackbar(strings.shareChannelInvalid)
            },
        )
    }

    fun handoffItemToDirectLan() {
        controller.dismissShareItem()
        controller.selectTab(AppDestination.DRIVES)
        controller.selectDrivesSubTab(DrivesSubTab.MESH)
    }

    fun computeLocalWrapped(period: String): com.roxifile.mobile.core.ListeningWrappedSummary {
        val now = java.time.Instant.now().atZone(java.time.ZoneOffset.UTC)
        val locale = if (uiState.value.language == AppLanguage.FA) "fa" else "en"
        val month = if (period == "monthly") now.monthValue else null
        return gateway.computeListeningWrapped(period, now.year, month, locale)
    }

    fun handleIncomingPairingUri(raw: String?) {
        val plgLink = com.roxifile.mobile.plg.PlgDeepLinkParser.parse(raw)
        if (plgLink != null) {
            val strings = stringsFor(uiState.value.language)
            controller.completeOnboardingStandalone()
            when (plgLink) {
                is com.roxifile.mobile.plg.PlgDeepLink.Share -> {
                    controller.selectTab(AppDestination.FILES)
                    controller.postSnackbar("${strings.plgShareLinkOpened} (${plgLink.token.take(8)}…)")
                }
                is com.roxifile.mobile.plg.PlgDeepLink.Playlist -> {
                    controller.selectTab(AppDestination.MUSIC)
                    controller.postSnackbar("${strings.plgPlaylistOpened} #${plgLink.playlistId}")
                }
                is com.roxifile.mobile.plg.PlgDeepLink.Curator -> {
                    controller.selectTab(AppDestination.MUSIC)
                    controller.discoverPublicPlaylists(plgLink.handle)
                    controller.postSnackbar("${strings.plgCuratorOpened} @${plgLink.handle}")
                }
            }
            return
        }
        if (!raw.isNullOrBlank() && raw.trim().startsWith("roxifile://channel?")) {
            val strings = stringsFor(uiState.value.language)
            gateway.parseChannelReferenceUri(raw).fold(
                onSuccess = { target ->
                    controller.completeOnboardingStandalone()
                    controller.selectTab(AppDestination.MUSIC)
                    controller.postSnackbar("${strings.shareChannelOpened}: ${target.peer} #${target.messageId}")
                },
                onFailure = {
                    controller.postSnackbar(strings.shareChannelInvalid)
                },
            )
            return
        }
        val lanParsed = LanTransferLinkParser.parse(raw)
        if (lanParsed != null) {
            controller.completeOnboardingStandalone()
            controller.selectTab(AppDestination.DRIVES)
            controller.selectDrivesSubTab(DrivesSubTab.MESH)
            controller.updateDirectLanState {
                it.copy(peerLinkInput = raw.orEmpty().trim(), lastStatus = "LAN peer ready: ${lanParsed.peerAddr}")
            }
            return
        }
        val parsed = PairingLinkParser.parse(raw) ?: return
        controller.completeOnboardingStandalone()
        controller.selectTab(AppDestination.DRIVES)
        controller.selectDrivesSubTab(DrivesSubTab.MESH)
        applyParsedPairing(parsed, autoSubmit = false)
    }

    fun handleQrScanResult(raw: String?) {
        val strings = stringsFor(uiState.value.language)
        if (raw.isNullOrBlank()) {
            appendMeshLog("QR scan cancelled.")
            return
        }
        val lanParsed = LanTransferLinkParser.parse(raw)
        if (lanParsed != null) {
            controller.updateDirectLanState {
                it.copy(peerLinkInput = raw.trim(), lastStatus = "LAN peer ready: ${lanParsed.peerAddr}")
            }
            appendMeshLog("Loaded LAN QR: ${LanTransferLinkParser.redactForLog(raw)}")
            return
        }
        val parsed = PairingLinkParser.parse(raw)
        if (parsed == null) {
            controller.updateMeshState {
                it.copy(badgeText = "Invalid QR", badgeTone = MeshBadgeTone.ERR, bannerMessage = strings.msgInvalidQr)
            }
            appendMeshLog("Rejected QR payload: not a roxifile://pair link.")
            return
        }
        applyParsedPairing(parsed, autoSubmit = true)
    }

    fun applyMeshLinkText(raw: String) {
        val strings = stringsFor(uiState.value.language)
        val parsed = PairingLinkParser.parse(raw)
        if (parsed == null) {
            controller.updateMeshState {
                it.copy(badgeText = "Invalid Link", badgeTone = MeshBadgeTone.ERR, bannerMessage = strings.msgInvalidPairingLink)
            }
            return
        }
        applyParsedPairing(parsed, autoSubmit = true)
    }

    private fun applyParsedPairing(parsed: ParsedPairingLink, autoSubmit: Boolean) {
        val devName = parsed.deviceName
            ?: uiState.value.mesh.deviceNameInput.trim().takeIf { it.isNotEmpty() }
            ?: Build.MODEL
        controller.updateMeshState {
            it.copy(
                serverInput = parsed.serverUrl,
                pairingCodeInput = parsed.pairingCode,
                deviceNameInput = devName,
                showConnectCard = true,
                showManualSetup = !autoSubmit,
                bannerMessage = if (!autoSubmit) {
                    "Pairing link loaded for ${PairingLinkParser.friendlyServerHost(parsed.serverUrl)}."
                } else {
                    it.bannerMessage
                },
            )
        }
        if (autoSubmit) performMeshPair(parsed.serverUrl, parsed.pairingCode, devName)
    }

    fun pairMeshFromInputs() {
        val strings = stringsFor(uiState.value.language)
        val mesh = uiState.value.mesh
        val srv = mesh.serverInput.trim().trimEnd('/')
        val code = mesh.pairingCodeInput.trim()
        val devName = mesh.deviceNameInput.trim().ifEmpty { Build.MODEL }
        if (srv.isEmpty() || code.isEmpty()) {
            controller.updateMeshState {
                it.copy(badgeText = "Missing Fields", badgeTone = MeshBadgeTone.ERR, bannerMessage = strings.msgMissingFields)
            }
            return
        }
        performMeshPair(srv, code, devName)
    }

    private fun performMeshPair(serverUrl: String, pairingCode: String, deviceName: String) {
        viewModelScope.launch {
            controller.updateMeshState {
                it.copy(busy = true, bannerMessage = "Connecting to ${PairingLinkParser.friendlyServerHost(serverUrl)} …")
            }
            appendMeshLog("POST $serverUrl/api/v1/mesh/pair (device=$deviceName)")
            val res = withContext(Dispatchers.IO) { NativeMeshBridge.pair(serverUrl, pairingCode, deviceName) }
            if (res.ok && res.authToken != null) {
                meshPrefs.edit()
                    .putString(MeshPowerWorker.KEY_SERVER_URL, serverUrl)
                    .putString(MeshPowerWorker.KEY_AUTH_TOKEN, res.authToken)
                    .putString(MeshPowerWorker.KEY_DEVICE_NAME, res.deviceName ?: deviceName)
                    .apply()
                MeshPowerWorker.schedule(appContext, uiState.value.mesh.wifiOnly)
                controller.updateMeshState {
                    it.copy(
                        busy = false,
                        connected = true,
                        deviceName = res.deviceName ?: deviceName,
                        serverUrl = serverUrl,
                        pairingCodeInput = "",
                        showManualSetup = false,
                        showConnectCard = false,
                        badgeText = "Connected",
                        badgeTone = MeshBadgeTone.OK,
                        bannerMessage = "Connected as ${res.deviceName ?: deviceName}.",
                    )
                }
                appendMeshLog("Paired OK: device_id=${res.deviceId}")
            } else {
                controller.updateMeshState {
                    it.copy(
                        busy = false,
                        badgeText = "Pair Failed",
                        badgeTone = MeshBadgeTone.ERR,
                        bannerMessage = "Connection failed: ${res.error ?: "check URL and pairing code"}",
                    )
                }
                appendMeshLog("Pair failed: ${res.error ?: "unknown error"}")
            }
        }
    }

    fun probeMeshServer(srv: String) {
        if (srv.isEmpty()) {
            controller.updateMeshState {
                it.copy(badgeText = "Missing URL", badgeTone = MeshBadgeTone.ERR, bannerMessage = "Enter Server URL first.")
            }
            return
        }
        viewModelScope.launch {
            controller.updateMeshState {
                it.copy(busy = true, bannerMessage = "Testing ${PairingLinkParser.friendlyServerHost(srv)} …")
            }
            appendMeshLog("GET $srv/up …")
            val probe = withContext(Dispatchers.IO) { probeServerHealth(srv) }
            controller.updateMeshState {
                it.copy(
                    busy = false,
                    badgeText = if (probe.ok) {
                        if (it.connected) "Connected" else "Ready"
                    } else {
                        "Unreachable"
                    },
                    badgeTone = if (probe.ok) {
                        if (it.connected) MeshBadgeTone.OK else MeshBadgeTone.WARN
                    } else {
                        MeshBadgeTone.ERR
                    },
                    bannerMessage = if (probe.ok) {
                        "Server reachable (HTTP ${probe.statusCode}) in ${probe.elapsedMs} ms."
                    } else {
                        "Server unreachable: ${probe.message}"
                    },
                    logExpanded = if (!probe.ok) true else it.logExpanded,
                )
            }
            appendMeshLog(if (probe.ok) "OK HTTP ${probe.statusCode} in ${probe.elapsedMs} ms" else "FAILED: ${probe.message}")
        }
    }

    fun onMeshSharedFolderPicked(uri: Uri) {
        meshPrefs.edit().putString(MeshPowerWorker.KEY_SHARED_TREE_URI, uri.toString()).apply()
        val label = SafStorageBridge.friendlyTreeLabel(uri.toString())
        controller.updateMeshState { it.copy(sharedTreeUri = uri.toString(), sharedFolderLabel = label) }
        appendMeshLog("Selected SAF folder: $label")
    }

    fun setMeshWifiOnly(checked: Boolean) {
        meshPrefs.edit().putBoolean(MeshPowerWorker.KEY_WIFI_ONLY, checked).apply()
        NativeMeshBridge.init(meshPrefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20), checked)
        MeshPowerWorker.schedule(appContext, checked)
        controller.updateMeshState { it.copy(wifiOnly = checked) }
        appendMeshLog("Updated Wi-Fi-only bulk sync: $checked")
    }

    fun runMeshSyncNow() {
        val srv = meshPrefs.getString(MeshPowerWorker.KEY_SERVER_URL, "").orEmpty()
        val tok = meshPrefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, "").orEmpty()
        if (srv.isEmpty() || tok.isEmpty()) {
            controller.updateMeshState {
                it.copy(badgeText = "Not Paired", badgeTone = MeshBadgeTone.WARN, bannerMessage = "Pair this device first.")
            }
            return
        }
        viewModelScope.launch {
            val power = DevicePowerReader.snapshot(appContext)
            controller.updateMeshState {
                it.copy(
                    busy = true,
                    onWifi = power.onWifi,
                    batteryPercent = power.batteryPercent,
                    charging = power.charging,
                    bannerMessage = "Syncing with ${PairingLinkParser.friendlyServerHost(srv)} …",
                )
            }
            appendMeshLog("Sync (wifi=${power.onWifi}, battery=${power.batteryPercent}%, charging=${power.charging})")
            val res = withContext(Dispatchers.IO) { NativeMeshBridge.syncCycle(appContext, srv, tok, power) }
            var syncedSummary = ""
            if (res.ok) {
                val treeUri = meshPrefs.getString(MeshPowerWorker.KEY_SHARED_TREE_URI, null)
                if (treeUri != null) {
                    val policyManifest = withContext(Dispatchers.IO) {
                        NativeMeshBridge.photoBackupPolicy(appContext, srv, tok)
                    }
                    if (policyManifest.ok && policyManifest.policies.isNotEmpty()) {
                        val entries = withContext(Dispatchers.IO) {
                            SafStorageBridge.walkIndexedEntries(appContext, treeUri)
                        }
                        var totalUpserted = 0
                        for (policy in policyManifest.policies) {
                            val powerOk = policy.enabled &&
                                (!policy.wifiOnly || power.onWifi) &&
                                (!policy.chargingOnly || power.charging) &&
                                power.batteryPercent >= policy.minBatteryPercent
                            if (powerOk && entries.isNotEmpty()) {
                                val idxRes = withContext(Dispatchers.IO) {
                                    NativeMeshBridge.syncIndex(appContext, srv, tok, policy.sourceRootId, entries)
                                }
                                if (idxRes.ok) totalUpserted += idxRes.upserted
                            }
                        }
                        syncedSummary = " · ${policyManifest.policies.size} backup rules · $totalUpserted indexed"
                        appendMeshLog("Policies=${policyManifest.policies.size}, SAF indexed=$totalUpserted")
                    }
                }
            }
            controller.updateMeshState {
                it.copy(
                    busy = false,
                    badgeText = if (res.ok) "Online" else "Sync Skipped",
                    badgeTone = if (res.ok) MeshBadgeTone.OK else MeshBadgeTone.WARN,
                    bannerMessage = if (res.ok) {
                        "Synced OK · transfers: ${res.activeTransfers}$syncedSummary"
                    } else {
                        "Sync skipped: ${res.error}"
                    },
                )
            }
            appendMeshLog(if (res.ok) "Sync OK: active=${res.activeTransfers}, sleep=${res.dozeSleepSecs}s" else "Sync skipped: ${res.error}")
            if (NativeMeshBridge.shouldHoldForeground(res.activeTransfers)) {
                MeshTransferForegroundService.startForActiveTransfers(appContext)
            }
        }
    }

    fun appendMeshLog(line: String) {
        val stamp = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
        controller.updateMeshState { it.copy(logs = (it.logs + "[$stamp] $line").takeLast(60)) }
    }

    fun clearMeshLogs() {
        controller.updateMeshState { it.copy(logs = emptyList()) }
    }

    private data class ProbeResult(val ok: Boolean, val statusCode: Int, val elapsedMs: Long, val message: String)

    private fun probeServerHealth(baseUrl: String): ProbeResult {
        val start = System.currentTimeMillis()
        return try {
            val target = URL("$baseUrl/up")
            val host = target.host.lowercase(Locale.US)
            val isLanOrLocal = host == "localhost" || host == "127.0.0.1" || host.endsWith(".local") ||
                host.startsWith("192.168.") || host.startsWith("10.") || host.startsWith("172.")
            val conn = (if (isLanOrLocal) target.openConnection(Proxy.NO_PROXY) else target.openConnection()) as HttpURLConnection
            conn.connectTimeout = 5000
            conn.readTimeout = 5000
            conn.requestMethod = "GET"
            val code = conn.responseCode
            conn.disconnect()
            ProbeResult(code in 200..299, code, System.currentTimeMillis() - start, "HTTP $code")
        } catch (err: Exception) {
            ProbeResult(false, 0, System.currentTimeMillis() - start, "${err.javaClass.simpleName}: ${err.message ?: "connection error"}")
        }
    }

    companion object {
        private const val UI_PREFS_NAME = "roxifile_mobile_ui_prefs"
        private const val KEY_LANGUAGE = "language"
        private const val KEY_THEME = "theme_mode"
        private const val KEY_ONBOARDING_DONE = "onboarding_completed"
        const val MODE_B_TOKEN_ALIAS = "roxi_mode_b_api_token"
    }
}

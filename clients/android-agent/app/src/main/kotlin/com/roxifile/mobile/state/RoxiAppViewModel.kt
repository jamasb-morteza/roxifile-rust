package com.roxifile.mobile.state

import android.app.Application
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
import com.roxifile.mobile.core.MediaPlayerFoundation
import com.roxifile.mobile.core.MobileCoreGateway
import com.roxifile.mobile.core.ProxyCheckResult
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppThemeMode
import com.roxifile.mobile.i18n.stringsFor
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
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
    private val saveSecret: (String, ByteArray) -> Unit = { _, _ -> },
    private val deleteSecret: (String) -> Unit = {},
    private val persistPreferences: (AppLanguage, AppThemeMode, Boolean) -> Unit = { _, _, _ -> },
    initialLanguage: AppLanguage = AppLanguage.EN,
    initialThemeMode: AppThemeMode = AppThemeMode.SYSTEM,
    initialOnboardingCompleted: Boolean = false,
) {
    private val _uiState = MutableStateFlow(
        RoxiAppUiState(
            language = initialLanguage,
            themeMode = initialThemeMode,
            onboardingCompleted = initialOnboardingCompleted,
        ),
    )
    val uiState: StateFlow<RoxiAppUiState> = _uiState.asStateFlow()

    fun bootstrap(onWifi: Boolean = true, batteryPercent: Int = 80, charging: Boolean = false) {
        scope.launch {
            val loaded = withContext(ioDispatcher) {
                val model = gateway.mobileDeviceModel()
                val drives = gateway.listDrives()
                val secrets = drives.filter { hasSecret(it.keystoreAlias) }.map { it.id }.toSet()
                val usage = gateway.cacheUsage()
                val link = gateway.loadServerLink()
                val playlists = gateway.listPlaylists()
                val wakeSecs = gateway.recommendedWakeIntervalSecs(onWifi, batteryPercent, charging)
                val selectedId = _uiState.value.selectedDriveId?.takeIf { id -> drives.any { it.id == id } }
                    ?: drives.firstOrNull()?.id
                val folders = if (selectedId != null) gateway.listFolders(selectedId, null) else emptyList()
                val items = if (selectedId != null) gateway.listItems(selectedId, null, _uiState.value.showTrash) else emptyList()
                val audio = gateway.searchItems("", null, ItemKind.AUDIO)
                val media = gateway.searchItems("", null, ItemKind.IMAGE) + gateway.searchItems("", null, ItemKind.VIDEO)
                val doneOnboarding = _uiState.value.onboardingCompleted || drives.isNotEmpty()
                BootstrapData(model, drives, secrets, usage, link, playlists, wakeSecs, selectedId, folders, items, audio, media, doneOnboarding)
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
                    recommendedWakeSecs = loaded.wakeSecs,
                    selectedDriveId = loaded.selectedId,
                    folderStack = emptyList(),
                    folders = loaded.folders,
                    items = loaded.items,
                    allAudioItems = loaded.audio,
                    allMediaItems = loaded.media,
                    onboardingCompleted = loaded.onboardingCompleted,
                )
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
        _uiState.update {
            it.copy(
                onboardingCompleted = true,
                activeTab = AppDestination.FILES,
            )
        }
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
                onFailure = { err ->
                    postSnackbar(err.message ?: strings.addDriveProxyInvalid)
                },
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
            it.copy(
                selectedDriveId = driveId,
                folderStack = emptyList(),
                searchQuery = "",
                searchResults = emptyList(),
            )
        }
        refreshCatalogState()
    }

    fun openFolder(folder: FolderSummary) {
        _uiState.update { it.copy(folderStack = it.folderStack + FolderCrumb(folder.id, folder.name)) }
        refreshCatalogState()
    }

    fun navigateBreadcrumb(index: Int) {
        _uiState.update {
            val nextStack = if (index < 0) emptyList() else it.folderStack.take(index + 1)
            it.copy(folderStack = nextStack)
        }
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
            val found = withContext(ioDispatcher) {
                gateway.searchItems(query, driveId, null)
            }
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
            withContext(ioDispatcher) {
                gateway.deleteFolder(folder.id)
            }
            refreshCatalogState()
        }
    }

    fun toggleFavorite(item: ItemSummary) {
        scope.launch {
            withContext(ioDispatcher) {
                gateway.setItemFavorite(item.id, !item.favorite)
            }
            refreshCatalogState()
        }
    }

    fun renameItem(item: ItemSummary, newName: String) {
        scope.launch {
            withContext(ioDispatcher) {
                runCatching { gateway.renameItem(item.id, newName) }
            }.onFailure { err ->
                postSnackbar(err.message ?: "Rename failed")
            }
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
            withContext(ioDispatcher) {
                gateway.setItemTrashed(item.id, trashed)
            }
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
            val (report, usage) = withContext(ioDispatcher) {
                gateway.reconcileCache() to gateway.cacheUsage()
            }
            val removedTotal = report.removedTempFiles + report.removedOrphanBlobs + report.removedStaleRows
            _uiState.update {
                it.copy(
                    cacheUsage = usage,
                    snackbarMessage = "${strings.msgReconciled}: $removedTotal",
                )
            }
        }
    }

    fun disconnectServerLink() {
        val strings = stringsFor(_uiState.value.language)
        scope.launch {
            withContext(ioDispatcher) { gateway.disconnectServerLink() }
            _uiState.update {
                it.copy(
                    serverLink = null,
                    snackbarMessage = strings.settingsDisconnectSuccess,
                )
            }
            refreshCatalogState()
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
                val media = gateway.searchItems("", null, ItemKind.IMAGE) + gateway.searchItems("", null, ItemKind.VIDEO)
                val usage = gateway.cacheUsage()
                val link = gateway.loadServerLink()
                RefreshData(drives, secrets, selectedId, folders, items, searchResults, audio, media, usage, link)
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
                    allMediaItems = loaded.media,
                    cacheUsage = loaded.usage,
                    serverLink = loaded.link,
                )
            }
        }
    }

    fun updateMeshState(transform: (MeshUiState) -> MeshUiState) {
        _uiState.update { it.copy(mesh = transform(it.mesh)) }
    }

    fun updateMiniPlayer(transform: (com.roxifile.mobile.core.MiniPlayerState) -> com.roxifile.mobile.core.MiniPlayerState) {
        _uiState.update { it.copy(miniPlayer = transform(it.miniPlayer)) }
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
        val playlists: List<com.roxifile.mobile.core.PlaylistSummary>,
        val wakeSecs: Long,
        val selectedId: String?,
        val folders: List<FolderSummary>,
        val items: List<ItemSummary>,
        val audio: List<ItemSummary>,
        val media: List<ItemSummary>,
        val onboardingCompleted: Boolean,
    )

    private data class RefreshData(
        val drives: List<DriveSummary>,
        val secrets: Set<String>,
        val selectedId: String?,
        val folders: List<FolderSummary>,
        val items: List<ItemSummary>,
        val searchResults: List<ItemSummary>,
        val audio: List<ItemSummary>,
        val media: List<ItemSummary>,
        val usage: com.roxifile.mobile.core.CacheSummary,
        val link: com.roxifile.mobile.core.ServerLinkSummary?,
    )
}

class RoxiAppViewModel(application: Application) : AndroidViewModel(application) {
    private val appContext = application.applicationContext
    private val uiPrefs = appContext.getSharedPreferences(UI_PREFS_NAME, Context.MODE_PRIVATE)
    private val meshPrefs = appContext.getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
    private val keystore = AndroidSecretKeystore(appContext)
    private val gateway = UniFfiMobileCoreGateway.openForApp(appContext)
    private val mediaPlayer = MediaPlayerFoundation(appContext)

    val controller = RoxiAppController(
        gateway = gateway,
        scope = viewModelScope,
        hasSecret = { alias -> keystore.hasSecret(alias) },
        saveSecret = { alias, bytes -> keystore.saveSecret(alias, bytes) },
        deleteSecret = { alias -> keystore.deleteSecret(alias) },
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
    )

    val uiState: StateFlow<RoxiAppUiState> = controller.uiState

    init {
        val minBattery = meshPrefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20)
        val wifiOnly = meshPrefs.getBoolean(MeshPowerWorker.KEY_WIFI_ONLY, true)
        NativeMeshBridge.init(minBattery, wifiOnly)

        val power = DevicePowerReader.snapshot(appContext)
        controller.bootstrap(power.onWifi, power.batteryPercent, power.charging)
        refreshMeshState()

        viewModelScope.launch {
            mediaPlayer.state.collect { playerState ->
                controller.updateMiniPlayer { playerState }
            }
        }
    }

    override fun onCleared() {
        mediaPlayer.release()
        super.onCleared()
    }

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
                onFailure = { err ->
                    controller.postSnackbar(err.message ?: "Import failed")
                },
            )
        }
    }

    fun indexSafFolderIntoSelectedDrive(uri: Uri) {
        val driveId = uiState.value.selectedDriveId ?: return
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val count = withContext(Dispatchers.IO) {
                runCatching { gateway.indexSafFolderIntoDrive(appContext, uri.toString(), driveId) }.getOrNull()
            }
            if (count != null) {
                controller.postSnackbar("${strings.msgSafIndexed}: $count")
                controller.refreshCatalogState()
            } else {
                controller.postSnackbar("SAF indexing failed")
            }
        }
    }

    fun playAudioItem(item: ItemSummary) {
        val strings = stringsFor(uiState.value.language)
        viewModelScope.launch {
            val path = withContext(Dispatchers.IO) {
                gateway.verifyOfflineFile(UniFfiMobileCoreGateway.OFFLINE_SCOPE_LOCAL, item.id)
            }
            if (path == null) {
                controller.postSnackbar(strings.msgAudioNotCached)
            } else {
                mediaPlayer.playLocalFile(item.id, item.name, path)
            }
        }
    }

    fun togglePlayPause() = mediaPlayer.togglePlayPause()

    fun stopAudio() = mediaPlayer.stop()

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

    fun handleIncomingPairingUri(raw: String?) {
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
        val parsed = PairingLinkParser.parse(raw)
        if (parsed == null) {
            controller.updateMeshState {
                it.copy(
                    badgeText = "Invalid QR",
                    badgeTone = MeshBadgeTone.ERR,
                    bannerMessage = strings.msgInvalidQr,
                )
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
                it.copy(
                    badgeText = "Invalid Link",
                    badgeTone = MeshBadgeTone.ERR,
                    bannerMessage = strings.msgInvalidPairingLink,
                )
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
        if (autoSubmit) {
            performMeshPair(parsed.serverUrl, parsed.pairingCode, devName)
        }
    }

    fun pairMeshFromInputs() {
        val strings = stringsFor(uiState.value.language)
        val mesh = uiState.value.mesh
        val srv = mesh.serverInput.trim().trimEnd('/')
        val code = mesh.pairingCodeInput.trim()
        val devName = mesh.deviceNameInput.trim().ifEmpty { Build.MODEL }
        if (srv.isEmpty() || code.isEmpty()) {
            controller.updateMeshState {
                it.copy(
                    badgeText = "Missing Fields",
                    badgeTone = MeshBadgeTone.ERR,
                    bannerMessage = strings.msgMissingFields,
                )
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
        controller.updateMeshState {
            val next = (it.logs + "[$stamp] $line").takeLast(60)
            it.copy(logs = next)
        }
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
            ProbeResult(
                false,
                0,
                System.currentTimeMillis() - start,
                "${err.javaClass.simpleName}: ${err.message ?: "connection error"}",
            )
        }
    }

    companion object {
        private const val UI_PREFS_NAME = "roxifile_mobile_ui_prefs"
        private const val KEY_LANGUAGE = "language"
        private const val KEY_THEME = "theme_mode"
        private const val KEY_ONBOARDING_DONE = "onboarding_completed"
    }
}

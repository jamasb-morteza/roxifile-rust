package com.roxifile.mesh

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import com.roxifile.mobile.state.RoxiAppViewModel
import com.roxifile.mobile.ui.RoxiFileApp

/**
 * Standalone local-first RoxiFile Android shell (Kotlin + Jetpack Compose + Material 3 + Media3)
 * backed by `crates/roxifile-mobile-core` UniFFI bindings while preserving all existing
 * Mesh P2P agent flows (`roxifile://pair`, QR scan, SAF confinement, WorkManager, ForegroundService).
 */
class MainActivity : AppCompatActivity() {

    private val viewModel: RoxiAppViewModel by viewModels()

    private val qrScannerLauncher = registerForActivityResult(ScanContract()) { result ->
        viewModel.handleQrScanResult(result.contents)
    }

    private val pickMeshFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            contentResolver.takePersistableUriPermission(uri, flags)
            viewModel.onMeshSharedFolderPicked(uri)
        }
    }

    private val pickCatalogSafFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            viewModel.indexSafFolderIntoSelectedDrive(uri)
        }
    }

    private val pickAudioSafFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            viewModel.syncAudioFolderSaf(uri)
        }
    }

    private val pickCameraBackupFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            viewModel.onCameraBackupFolderPicked(uri)
        }
    }

    private val importDocumentLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            viewModel.importDocumentUri(uri)
        }
    }

    private val encryptVaultFileLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            viewModel.encryptFileIntoVault(uri)
        }
    }

    private val saveRecoveryKitLauncher = registerForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri: Uri? ->
        if (uri != null) {
            viewModel.writePendingRecoveryKitToUri(uri)
        }
    }

    private val exportDecryptedVaultFileLauncher = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri: Uri? ->
        if (uri != null) {
            viewModel.executeDecryptExportToUri(uri)
        }
    }

    private val sendLanFileLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            viewModel.sendDocumentOverDirectLan(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        viewModel.handleIncomingPairingUri(intent?.data?.toString())

        setContent {
            val state by viewModel.uiState.collectAsState()
            RoxiFileApp(
                state = state,
                thumbnailLoader = viewModel.thumbnailLoader,
                onToggleLanguage = { viewModel.controller.toggleLanguage() },
                onSelectLanguage = { viewModel.controller.selectLanguage(it) },
                onSelectTheme = { viewModel.controller.selectTheme(it) },
                onCompleteOnboardingStandalone = { viewModel.controller.completeOnboardingStandalone() },
                onOnboardingAddTelegramDrive = { viewModel.controller.onboardingAddTelegramDrive() },
                onOnboardingCreateLocalWorkspace = { viewModel.controller.onboardingCreateLocalWorkspace() },
                onSelectTab = { viewModel.controller.selectTab(it) },
                onSelectDrivesSubTab = { viewModel.controller.selectDrivesSubTab(it) },
                onConsumeOpenAddDrive = { viewModel.controller.consumeOpenAddDrive() },
                onSelectDrive = { viewModel.controller.selectDrive(it) },
                onSearchQueryChange = { viewModel.controller.updateSearchQuery(it) },
                onToggleTrash = { viewModel.controller.toggleTrash() },
                onOpenFolder = { viewModel.controller.openFolder(it) },
                onNavigateBreadcrumb = { viewModel.controller.navigateBreadcrumb(it) },
                onCreateFolder = { viewModel.controller.createFolder(it) },
                onDeleteFolder = { viewModel.controller.deleteFolder(it) },
                onRequestImportFile = { importDocumentLauncher.launch(arrayOf("*/*")) },
                onRequestScanSaf = { pickCatalogSafFolderLauncher.launch(null) },
                onToggleFavorite = { viewModel.controller.toggleFavorite(it) },
                onSetRating = { item, rating -> viewModel.controller.setItemRating(item, rating) },
                onRenameItem = { item, newName -> viewModel.controller.renameItem(item, newName) },
                onLoadItemTags = { viewModel.controller.loadItemTags(it) },
                onSaveItemTags = { item, tags -> viewModel.controller.saveItemTags(item, tags) },
                onSetItemOfflinePinned = { item, pinned -> viewModel.controller.setItemOfflinePinned(item, pinned) },
                onPlayAudio = { viewModel.playAudioItem(it) },
                onPlayQueue = { items, idx -> viewModel.playQueue(items, idx) },
                onTogglePlayPause = { viewModel.togglePlayPause() },
                onSkipNext = { viewModel.skipNext() },
                onSkipPrevious = { viewModel.skipPrevious() },
                onSeekTo = { viewModel.seekTo(it) },
                onToggleShuffle = { viewModel.toggleShuffle() },
                onCycleRepeat = { viewModel.cycleRepeatMode() },
                onSetPlaybackSpeed = { viewModel.setPlaybackSpeed(it) },
                onSetCrossfadeSecs = { viewModel.setCrossfadeSecs(it) },
                onSetEqEnabled = { viewModel.setEqEnabled(it) },
                onApplyEqPreset = { viewModel.applyEqPreset(it) },
                onSetEqBandLevel = { idx, level -> viewModel.setEqBandLevel(idx, level) },
                onAddToQueue = { viewModel.addToQueue(it) },
                onRemoveFromQueue = { viewModel.removeFromQueue(it) },
                onMoveQueueItem = { from, to -> viewModel.moveQueueItem(from, to) },
                onClearQueue = { viewModel.clearQueue() },
                onStopAudio = { viewModel.stopAudio() },
                onRequestSyncAudioFolder = { pickAudioSafFolderLauncher.launch(null) },
                onCreatePlaylist = { name, desc, ids -> viewModel.controller.createPlaylist(name, desc, ids) },
                onDeletePlaylist = { viewModel.controller.deletePlaylist(it) },
                onAddTrackToPlaylist = { pl, track -> viewModel.controller.addTrackToPlaylist(pl, track) },
                onPlayPlaylist = { viewModel.playPlaylist(it) },
                onPinPlaylistOffline = { viewModel.pinPlaylistOffline(it) },
                onUpdateCameraBackup = { viewModel.updateCameraBackupPolicy(it) },
                onPickCameraFolder = { pickCameraBackupFolderLauncher.launch(null) },
                onRunCameraBackupNow = { viewModel.runCameraBackupNow() },
                onOpenVaultForDrive = { viewModel.openVaultForDrive(it) },
                onCloseVault = { viewModel.closeVault() },
                onCreateVault = { viewModel.createVault(it) },
                onUnlockVaultWithPassword = { viewModel.unlockVaultWithPassword(it) },
                onUnlockVaultWithRecoveryJson = { viewModel.unlockVaultWithRecoveryJson(it) },
                onLockVault = { viewModel.lockVault() },
                onRequestEncryptFileIntoVault = { encryptVaultFileLauncher.launch(arrayOf("*/*")) },
                onRequestDecryptExportItem = { item ->
                    val suggested = viewModel.prepareDecryptExport(item)
                    exportDecryptedVaultFileLauncher.launch(suggested)
                },
                onExportRecoveryKit = { viewModel.exportRecoveryKit() },
                onCopyRecoveryKit = { viewModel.copyRecoveryKitToClipboard(it) },
                onSaveRecoveryKitFile = { json ->
                    viewModel.prepareSaveRecoveryKit(json)
                    saveRecoveryKitLauncher.launch("roxifile-recovery-kit.json")
                },
                onDismissRecoveryKitPreview = { viewModel.dismissRecoveryKitPreview() },
                onChangeVaultPassword = { viewModel.changeVaultPassword(it) },
                onSetItemTrashed = { item, trashed -> viewModel.controller.setItemTrashed(item, trashed) },
                onDeleteItemPermanently = { viewModel.controller.deleteItemPermanently(it) },
                onValidateProxy = { viewModel.controller.validateProxy(it) },
                onAddDrive = { kind, label, peerId, botToken, proxyUrl ->
                    viewModel.controller.addDrive(kind, label, peerId, botToken, proxyUrl)
                },
                onToggleDriveEnabled = { drive, enabled -> viewModel.controller.toggleDriveEnabled(drive, enabled) },
                onDeleteDrive = { viewModel.controller.deleteDrive(it) },
                onReconcileCache = { viewModel.controller.reconcileCache() },
                onConnectServer = { url, token -> viewModel.connectModeBServer(url, token) },
                onRefreshServerSnapshot = { viewModel.refreshModeBSnapshot() },
                onDisconnectServerLink = { viewModel.controller.disconnectServerLink() },
                onSyncCrossDeviceNow = { viewModel.controller.syncCrossDeviceNow(android.os.Build.MODEL) },
                onSelectBillingMarket = { viewModel.controller.selectBillingMarket(it) },
                onRefreshBilling = { viewModel.controller.refreshBilling() },
                onShareItem = { viewModel.controller.openShareItem(it) },
                onDismissShareItem = { viewModel.controller.dismissShareItem() },
                onToggleShareRecipientOffline = { offline ->
                    viewModel.controller.updateShareOptions(
                        offline24x7 = offline,
                        hasApp = viewModel.uiState.value.shareItem.recipientHasRoxifileApp,
                    )
                },
                onToggleShareRecipientHasApp = { hasApp ->
                    viewModel.controller.updateShareOptions(
                        offline24x7 = viewModel.uiState.value.shareItem.recipientOffline24x7,
                        hasApp = hasApp,
                    )
                },
                onCopyChannelReference = { peer, msgId, title ->
                    viewModel.copyChannelReferenceLink(peer, msgId, title)
                },
                onShareSendViaDirectLan = { viewModel.handoffItemToDirectLan() },
                onOpenSharingHub = { viewModel.controller.openSharingHub() },
                onCloseSharingHub = { viewModel.controller.closeSharingHub() },
                onRefreshSharingHub = { viewModel.controller.refreshSharingHub() },
                onCreateShareLink = { fileId, audience, recipientId ->
                    viewModel.controller.createShareLink(fileId, audience, recipientId)
                },
                onRevokeShareLink = { viewModel.controller.revokeShareLink(it) },
                onSaveIncomingShare = { id, name -> viewModel.controller.saveIncomingShare(id, name) },
                onCreateFileRequest = { name, maxSubs -> viewModel.controller.createFileRequest(name, maxSubs) },
                onRevokeFileRequest = { viewModel.controller.revokeFileRequest(it) },
                onRevokeEncryptedGrant = { viewModel.controller.revokeEncryptedGrant(it) },
                onCreateWorkspace = { viewModel.controller.createWorkspace(it) },
                onSelectWorkspace = { viewModel.controller.selectWorkspace(it) },
                onInviteWorkspaceMember = { wsId, email, role ->
                    viewModel.controller.inviteWorkspaceMember(wsId, email, role)
                },
                onAcceptWorkspaceInvitation = { viewModel.controller.acceptWorkspaceInvitation(it) },
                onPostWorkspaceComment = { wsId, body -> viewModel.controller.postWorkspaceComment(wsId, body) },
                onMarkWorkspaceRead = { viewModel.controller.markWorkspaceRead(it) },
                onRefreshCloudMusic = { viewModel.controller.refreshCloudMusic() },
                onDiscoverPlaylistsQuery = { viewModel.controller.discoverPublicPlaylists(it) },
                onCreateCloudPlaylist = { name, vis, collab ->
                    viewModel.controller.createCloudPlaylist(name, vis, collab)
                },
                onToggleFollowPlaylist = { viewModel.controller.toggleCloudPlaylistFollow(it) },
                onToggleLikePlaylist = { viewModel.controller.toggleCloudPlaylistLike(it) },
                onAddPlaylistCollaborator = { plId, email ->
                    viewModel.controller.upsertCloudPlaylistCollaborator(plId, email)
                },
                onRefreshOnDeviceMixes = { viewModel.controller.refreshOnDeviceMixes() },
                onPlayRecommendedMix = { mix ->
                    val current = viewModel.uiState.value
                    val lookup = current.allAudioItems.filter { it.id in current.cachedItemIds }.associateBy { it.id }
                    val items = mix.tracks.mapNotNull { lookup[it.itemId] }
                    if (items.isNotEmpty()) {
                        viewModel.playQueue(items, 0)
                    }
                },
                onSyncTasteSignals = { viewModel.controller.syncOptInTasteSignals() },
                onWithdrawTasteSignals = { viewModel.controller.withdrawOptInTasteSignals() },
                onComputeWrapped = { period -> viewModel.computeLocalWrapped(period) },
                onConsumeSnackbar = { viewModel.controller.consumeSnackbar() },
                onLanStartReceive = { viewModel.startDirectLanReceive() },
                onLanStopReceive = { viewModel.stopDirectLanReceive() },
                onLanCopyShareLink = { viewModel.copyLanShareLink(it) },
                onLanPeerLinkChange = { value ->
                    viewModel.controller.updateDirectLanState { it.copy(peerLinkInput = value) }
                },
                onLanRequestSendFile = { sendLanFileLauncher.launch(arrayOf("*/*")) },
                onLanImportReceived = { viewModel.importLanReceivedFile(it) },
                onMeshScanQr = { launchQrScanner() },
                onMeshApplyLink = { viewModel.applyMeshLinkText(it) },
                onMeshToggleManual = {
                    viewModel.controller.updateMeshState { it.copy(showManualSetup = !it.showManualSetup) }
                },
                onMeshToggleConnectCard = {
                    viewModel.controller.updateMeshState { it.copy(showConnectCard = !it.showConnectCard) }
                },
                onMeshServerInputChange = { value ->
                    viewModel.controller.updateMeshState { it.copy(serverInput = value) }
                },
                onMeshCodeInputChange = { value ->
                    viewModel.controller.updateMeshState { it.copy(pairingCodeInput = value) }
                },
                onMeshNameInputChange = { value ->
                    viewModel.controller.updateMeshState { it.copy(deviceNameInput = value) }
                },
                onMeshProbeServer = { viewModel.probeMeshServer(it) },
                onMeshPair = { viewModel.pairMeshFromInputs() },
                onMeshPickFolder = { pickMeshFolderLauncher.launch(null) },
                onMeshWifiOnlyChange = { viewModel.setMeshWifiOnly(it) },
                onMeshSyncNow = { viewModel.runMeshSyncNow() },
                onMeshToggleLog = {
                    viewModel.controller.updateMeshState { it.copy(logExpanded = !it.logExpanded) }
                },
                onMeshClearLog = { viewModel.clearMeshLogs() },
            )
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        viewModel.handleIncomingPairingUri(intent.data?.toString())
    }

    private fun launchQrScanner() {
        val opts = ScanOptions().apply {
            setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            setPrompt("Point your camera at the RoxiFile pairing QR code")
            setBeepEnabled(false)
            setOrientationLocked(true)
        }
        qrScannerLauncher.launch(opts)
    }
}

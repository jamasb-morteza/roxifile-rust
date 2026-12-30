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
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION
            contentResolver.takePersistableUriPermission(uri, flags)
            viewModel.indexSafFolderIntoSelectedDrive(uri)
        }
    }

    private val importDocumentLauncher = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            viewModel.importDocumentUri(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        viewModel.handleIncomingPairingUri(intent?.data?.toString())

        setContent {
            val state by viewModel.uiState.collectAsState()
            RoxiFileApp(
                state = state,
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
                onRenameItem = { item, newName -> viewModel.controller.renameItem(item, newName) },
                onLoadItemTags = { viewModel.controller.loadItemTags(it) },
                onSaveItemTags = { item, tags -> viewModel.controller.saveItemTags(item, tags) },
                onSetItemOfflinePinned = { item, pinned -> viewModel.controller.setItemOfflinePinned(item, pinned) },
                onPlayAudio = { viewModel.playAudioItem(it) },
                onTogglePlayPause = { viewModel.togglePlayPause() },
                onStopAudio = { viewModel.stopAudio() },
                onSetItemTrashed = { item, trashed -> viewModel.controller.setItemTrashed(item, trashed) },
                onDeleteItemPermanently = { viewModel.controller.deleteItemPermanently(it) },
                onValidateProxy = { viewModel.controller.validateProxy(it) },
                onAddDrive = { kind, label, peerId, botToken, proxyUrl ->
                    viewModel.controller.addDrive(kind, label, peerId, botToken, proxyUrl)
                },
                onToggleDriveEnabled = { drive, enabled -> viewModel.controller.toggleDriveEnabled(drive, enabled) },
                onDeleteDrive = { viewModel.controller.deleteDrive(it) },
                onReconcileCache = { viewModel.controller.reconcileCache() },
                onDisconnectServerLink = { viewModel.controller.disconnectServerLink() },
                onConsumeSnackbar = { viewModel.controller.consumeSnackbar() },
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

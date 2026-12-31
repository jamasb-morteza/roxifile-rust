package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.Pause
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.SkipNext
import androidx.compose.material.icons.outlined.SkipPrevious
import androidx.compose.material.icons.outlined.Storage
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.FolderSummary
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.OnDeviceMixSummary
import com.roxifile.mobile.core.PlaylistSummary
import com.roxifile.mobile.core.ProxyCheckResult
import com.roxifile.mobile.gallery.CameraBackupPolicy
import com.roxifile.mobile.gallery.LocalThumbnailLoader
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppThemeMode
import com.roxifile.mobile.i18n.stringsFor
import com.roxifile.mobile.media.EqPreset
import com.roxifile.mobile.state.AppDestination
import com.roxifile.mobile.state.DrivesSubTab
import com.roxifile.mobile.state.RoxiAppUiState
import com.roxifile.mobile.ui.theme.RoxiTheme

@Composable
fun RoxiFileApp(
    state: RoxiAppUiState,
    thumbnailLoader: LocalThumbnailLoader?,
    onToggleLanguage: () -> Unit,
    onSelectLanguage: (AppLanguage) -> Unit,
    onSelectTheme: (AppThemeMode) -> Unit,
    onCompleteOnboardingStandalone: () -> Unit,
    onOnboardingAddTelegramDrive: () -> Unit,
    onOnboardingCreateLocalWorkspace: () -> Unit,
    onSelectTab: (AppDestination) -> Unit,
    onSelectDrivesSubTab: (DrivesSubTab) -> Unit,
    onConsumeOpenAddDrive: () -> Unit,
    onSelectDrive: (String) -> Unit,
    onSearchQueryChange: (String) -> Unit,
    onToggleTrash: () -> Unit,
    onOpenFolder: (FolderSummary) -> Unit,
    onNavigateBreadcrumb: (Int) -> Unit,
    onCreateFolder: (String) -> Unit,
    onDeleteFolder: (FolderSummary) -> Unit,
    onRequestImportFile: () -> Unit,
    onRequestScanSaf: () -> Unit,
    onToggleFavorite: (ItemSummary) -> Unit,
    onSetRating: (ItemSummary, Int?) -> Unit,
    onRenameItem: (ItemSummary, String) -> Unit,
    onLoadItemTags: (String) -> Unit,
    onSaveItemTags: (ItemSummary, List<String>) -> Unit,
    onSetItemOfflinePinned: (ItemSummary, Boolean) -> Unit,
    onPlayAudio: (ItemSummary) -> Unit,
    onPlayQueue: (List<ItemSummary>, Int) -> Unit,
    onTogglePlayPause: () -> Unit,
    onSkipNext: () -> Unit,
    onSkipPrevious: () -> Unit,
    onSeekTo: (Long) -> Unit,
    onToggleShuffle: () -> Unit,
    onCycleRepeat: () -> Unit,
    onSetPlaybackSpeed: (Float) -> Unit,
    onSetCrossfadeSecs: (Int) -> Unit,
    onSetEqEnabled: (Boolean) -> Unit,
    onApplyEqPreset: (EqPreset) -> Unit,
    onSetEqBandLevel: (Int, Int) -> Unit,
    onAddToQueue: (ItemSummary) -> Unit,
    onRemoveFromQueue: (Int) -> Unit,
    onMoveQueueItem: (Int, Int) -> Unit,
    onClearQueue: () -> Unit,
    onStopAudio: () -> Unit,
    onRequestSyncAudioFolder: () -> Unit,
    onCreatePlaylist: (String, String, List<String>) -> Unit,
    onDeletePlaylist: (PlaylistSummary) -> Unit,
    onAddTrackToPlaylist: (PlaylistSummary, ItemSummary) -> Unit,
    onPlayPlaylist: (PlaylistSummary) -> Unit,
    onPinPlaylistOffline: (PlaylistSummary) -> Unit,
    onUpdateCameraBackup: (CameraBackupPolicy) -> Unit,
    onPickCameraFolder: () -> Unit,
    onRunCameraBackupNow: () -> Unit,
    onOpenVaultForDrive: (String?) -> Unit,
    onCloseVault: () -> Unit,
    onCreateVault: (String) -> Unit,
    onUnlockVaultWithPassword: (String) -> Unit,
    onUnlockVaultWithRecoveryJson: (String) -> Unit,
    onLockVault: () -> Unit,
    onRequestEncryptFileIntoVault: () -> Unit,
    onRequestDecryptExportItem: (ItemSummary) -> Unit,
    onExportRecoveryKit: () -> Unit,
    onCopyRecoveryKit: (String) -> Unit,
    onSaveRecoveryKitFile: (String) -> Unit,
    onDismissRecoveryKitPreview: () -> Unit,
    onChangeVaultPassword: (String) -> Unit,
    onSetItemTrashed: (ItemSummary, Boolean) -> Unit,
    onDeleteItemPermanently: (ItemSummary) -> Unit,
    onValidateProxy: (String) -> Result<ProxyCheckResult>,
    onAddDrive: (DriveKind, String, String?, String?, String?) -> Unit,
    onToggleDriveEnabled: (DriveSummary, Boolean) -> Unit,
    onDeleteDrive: (DriveSummary) -> Unit,
    onReconcileCache: () -> Unit,
    onConnectServer: (String, String) -> Unit,
    onRefreshServerSnapshot: () -> Unit,
    onDisconnectServerLink: () -> Unit,
    onSyncCrossDeviceNow: () -> Unit,
    onSelectBillingMarket: (String) -> Unit,
    onRefreshBilling: () -> Unit,
    onShareItem: (ItemSummary) -> Unit,
    onDismissShareItem: () -> Unit,
    onToggleShareRecipientOffline: (Boolean) -> Unit,
    onToggleShareRecipientHasApp: (Boolean) -> Unit,
    onCopyChannelReference: (String, Long, String?) -> Unit,
    onShareSendViaDirectLan: () -> Unit,
    onOpenSharingHub: () -> Unit,
    onCloseSharingHub: () -> Unit,
    onRefreshSharingHub: () -> Unit,
    onCreateShareLink: (Long, String, Long?) -> Unit,
    onRevokeShareLink: (String) -> Unit,
    onSaveIncomingShare: (String, String) -> Unit,
    onCreateFileRequest: (String, Int?) -> Unit,
    onRevokeFileRequest: (String) -> Unit,
    onRevokeEncryptedGrant: (String) -> Unit,
    onCreateWorkspace: (String) -> Unit,
    onSelectWorkspace: (String) -> Unit,
    onInviteWorkspaceMember: (String, String, String) -> Unit,
    onAcceptWorkspaceInvitation: (String) -> Unit,
    onPostWorkspaceComment: (String, String) -> Unit,
    onMarkWorkspaceRead: (String) -> Unit,
    onRefreshCloudMusic: () -> Unit,
    onDiscoverPlaylistsQuery: (String) -> Unit,
    onCreateCloudPlaylist: (String, String, Boolean) -> Unit,
    onToggleFollowPlaylist: (String) -> Unit,
    onToggleLikePlaylist: (String) -> Unit,
    onAddPlaylistCollaborator: (String, String) -> Unit,
    onRefreshOnDeviceMixes: () -> Unit,
    onPlayRecommendedMix: (OnDeviceMixSummary) -> Unit,
    onSyncTasteSignals: () -> Unit,
    onWithdrawTasteSignals: () -> Unit,
    onComputeWrapped: (String) -> com.roxifile.mobile.core.ListeningWrappedSummary,
    onConsumeSnackbar: () -> Unit,
    onLanStartReceive: () -> Unit,
    onLanStopReceive: () -> Unit,
    onLanCopyShareLink: (String) -> Unit,
    onLanPeerLinkChange: (String) -> Unit,
    onLanRequestSendFile: () -> Unit,
    onLanImportReceived: (String) -> Unit,
    onMeshScanQr: () -> Unit,
    onMeshApplyLink: (String) -> Unit,
    onMeshToggleManual: () -> Unit,
    onMeshToggleConnectCard: () -> Unit,
    onMeshServerInputChange: (String) -> Unit,
    onMeshCodeInputChange: (String) -> Unit,
    onMeshNameInputChange: (String) -> Unit,
    onMeshProbeServer: (String) -> Unit,
    onMeshPair: () -> Unit,
    onMeshPickFolder: () -> Unit,
    onMeshWifiOnlyChange: (Boolean) -> Unit,
    onMeshSyncNow: () -> Unit,
    onMeshToggleLog: () -> Unit,
    onMeshClearLog: () -> Unit,
) {
    val strings = stringsFor(state.language)
    val snackbarHostState = remember { SnackbarHostState() }
    var showNowPlaying by remember { mutableStateOf(false) }

    LaunchedEffect(state.snackbarMessage) {
        val message = state.snackbarMessage
        if (!message.isNullOrBlank()) {
            snackbarHostState.showSnackbar(message)
            onConsumeSnackbar()
        }
    }

    RoxiTheme(language = state.language, themeMode = state.themeMode) {
        if (!state.onboardingCompleted) {
            Scaffold(
                snackbarHost = { SnackbarHost(snackbarHostState) },
            ) { innerPadding ->
                OnboardingScreen(
                    strings = strings,
                    onToggleLanguage = onToggleLanguage,
                    onAddTelegramDrive = onOnboardingAddTelegramDrive,
                    onCreateLocalWorkspace = onOnboardingCreateLocalWorkspace,
                    onContinueStandalone = onCompleteOnboardingStandalone,
                    modifier = Modifier.padding(innerPadding),
                )
            }
        } else {
            val player = state.musicPlayer
            val activeTrack = player.currentItem
            Scaffold(
                snackbarHost = { SnackbarHost(snackbarHostState) },
                bottomBar = {
                    Column {
                        if (activeTrack != null) {
                            val progress = if (player.durationMs > 0L) {
                                (player.positionMs.toFloat() / player.durationMs.toFloat()).coerceIn(0f, 1f)
                            } else {
                                0f
                            }
                            Surface(
                                onClick = { showNowPlaying = true },
                                color = MaterialTheme.colorScheme.surfaceVariant,
                                shape = RoundedCornerShape(topStart = 12.dp, topEnd = 12.dp),
                                tonalElevation = 3.dp,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Column {
                                    LinearProgressIndicator(
                                        progress = { progress },
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .height(2.dp),
                                    )
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 12.dp, vertical = 4.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                                    ) {
                                        Icon(
                                            imageVector = Icons.Outlined.LibraryMusic,
                                            contentDescription = null,
                                            tint = MaterialTheme.colorScheme.primary,
                                            modifier = Modifier.size(18.dp),
                                        )
                                        Column(
                                            modifier = Modifier
                                                .weight(1f)
                                                .padding(horizontal = 6.dp),
                                        ) {
                                            Text(
                                                text = activeTrack.name,
                                                style = MaterialTheme.typography.labelMedium,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            Text(
                                                text = player.error
                                                    ?: if (player.isPlaying) strings.miniPlayerPlaying else strings.miniPlayerPaused,
                                                style = MaterialTheme.typography.labelSmall,
                                                color = if (player.error != null) {
                                                    MaterialTheme.colorScheme.error
                                                } else {
                                                    MaterialTheme.colorScheme.onSurfaceVariant
                                                },
                                            )
                                        }
                                        IconButton(onClick = onSkipPrevious, modifier = Modifier.size(34.dp)) {
                                            Icon(Icons.Outlined.SkipPrevious, contentDescription = null, modifier = Modifier.size(20.dp))
                                        }
                                        IconButton(onClick = onTogglePlayPause, modifier = Modifier.size(36.dp)) {
                                            Icon(
                                                imageVector = if (player.isPlaying) Icons.Outlined.Pause else Icons.Outlined.PlayArrow,
                                                contentDescription = strings.actionPlayAudio,
                                            )
                                        }
                                        IconButton(onClick = onSkipNext, modifier = Modifier.size(34.dp)) {
                                            Icon(Icons.Outlined.SkipNext, contentDescription = null, modifier = Modifier.size(20.dp))
                                        }
                                        IconButton(onClick = onStopAudio, modifier = Modifier.size(32.dp)) {
                                            Icon(Icons.Outlined.Close, contentDescription = strings.actionClose, modifier = Modifier.size(18.dp))
                                        }
                                    }
                                }
                            }
                        }

                        NavigationBar {
                            NavigationBarItem(
                                selected = state.activeTab == AppDestination.FILES,
                                onClick = { onSelectTab(AppDestination.FILES) },
                                icon = { Icon(Icons.Outlined.Folder, contentDescription = null) },
                                label = { Text(strings.navFiles, maxLines = 1) },
                            )
                            NavigationBarItem(
                                selected = state.activeTab == AppDestination.MUSIC,
                                onClick = { onSelectTab(AppDestination.MUSIC) },
                                icon = { Icon(Icons.Outlined.LibraryMusic, contentDescription = null) },
                                label = { Text(strings.navMusic, maxLines = 1) },
                            )
                            NavigationBarItem(
                                selected = state.activeTab == AppDestination.GALLERY,
                                onClick = { onSelectTab(AppDestination.GALLERY) },
                                icon = { Icon(Icons.Outlined.PhotoLibrary, contentDescription = null) },
                                label = { Text(strings.navGallery, maxLines = 1) },
                            )
                            NavigationBarItem(
                                selected = state.activeTab == AppDestination.DRIVES,
                                onClick = { onSelectTab(AppDestination.DRIVES) },
                                icon = { Icon(Icons.Outlined.Storage, contentDescription = null) },
                                label = { Text(strings.navDrives, maxLines = 1) },
                            )
                            NavigationBarItem(
                                selected = state.activeTab == AppDestination.SETTINGS,
                                onClick = { onSelectTab(AppDestination.SETTINGS) },
                                icon = { Icon(Icons.Outlined.Settings, contentDescription = null) },
                                label = { Text(strings.navSettings, maxLines = 1) },
                            )
                        }
                    }
                },
            ) { innerPadding ->
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                ) {
                    when (state.activeTab) {
                        AppDestination.FILES -> FilesScreen(
                            state = state,
                            strings = strings,
                            onSelectDrive = onSelectDrive,
                            onGoToDrives = {
                                onSelectDrivesSubTab(DrivesSubTab.DIRECT)
                                onSelectTab(AppDestination.DRIVES)
                            },
                            onSearchQueryChange = onSearchQueryChange,
                            onToggleTrash = onToggleTrash,
                            onOpenFolder = onOpenFolder,
                            onNavigateBreadcrumb = onNavigateBreadcrumb,
                            onCreateFolder = onCreateFolder,
                            onDeleteFolder = onDeleteFolder,
                            onRequestImportFile = onRequestImportFile,
                            onRequestScanSaf = onRequestScanSaf,
                            onOpenVault = { onOpenVaultForDrive(state.selectedDriveId) },
                            onToggleFavorite = onToggleFavorite,
                            onRenameItem = onRenameItem,
                            onLoadItemTags = onLoadItemTags,
                            onSaveItemTags = onSaveItemTags,
                            onSetItemOfflinePinned = onSetItemOfflinePinned,
                            onPlayAudio = onPlayAudio,
                            onShareItem = onShareItem,
                            onOpenSharingHub = onOpenSharingHub,
                            onSetItemTrashed = onSetItemTrashed,
                            onDeleteItemPermanently = onDeleteItemPermanently,
                        )
                        AppDestination.MUSIC -> MusicScreen(
                            state = state,
                            strings = strings,
                            onPlayQueue = onPlayQueue,
                            onTogglePlayPause = onTogglePlayPause,
                            onAddToQueue = onAddToQueue,
                            onRemoveFromQueue = onRemoveFromQueue,
                            onMoveQueueItem = onMoveQueueItem,
                            onClearQueue = onClearQueue,
                            onToggleFavorite = onToggleFavorite,
                            onSetRating = onSetRating,
                            onRequestSyncAudioFolder = onRequestSyncAudioFolder,
                            onCreatePlaylist = onCreatePlaylist,
                            onDeletePlaylist = onDeletePlaylist,
                            onAddTrackToPlaylist = onAddTrackToPlaylist,
                            onPlayPlaylist = onPlayPlaylist,
                            onPinPlaylistOffline = onPinPlaylistOffline,
                            onShareItem = onShareItem,
                            onRefreshCloudMusic = onRefreshCloudMusic,
                            onDiscoverPlaylistsQuery = onDiscoverPlaylistsQuery,
                            onCreateCloudPlaylist = onCreateCloudPlaylist,
                            onToggleFollowPlaylist = onToggleFollowPlaylist,
                            onToggleLikePlaylist = onToggleLikePlaylist,
                            onAddPlaylistCollaborator = onAddPlaylistCollaborator,
                            onRefreshOnDeviceMixes = onRefreshOnDeviceMixes,
                            onPlayRecommendedMix = onPlayRecommendedMix,
                            onSyncTasteSignals = onSyncTasteSignals,
                            onWithdrawTasteSignals = onWithdrawTasteSignals,
                            onComputeWrapped = onComputeWrapped,
                        )
                        AppDestination.GALLERY -> GalleryScreen(
                            state = state,
                            strings = strings,
                            thumbnailLoader = thumbnailLoader,
                            onToggleFavorite = onToggleFavorite,
                            onUpdateCameraBackup = onUpdateCameraBackup,
                            onPickCameraFolder = onPickCameraFolder,
                            onRunCameraBackupNow = onRunCameraBackupNow,
                            onOpenVaultForDrive = { driveId -> onOpenVaultForDrive(driveId) },
                        )
                        AppDestination.DRIVES -> DrivesScreen(
                            state = state,
                            strings = strings,
                            onSelectSubTab = onSelectDrivesSubTab,
                            onConsumeOpenAddDrive = onConsumeOpenAddDrive,
                            onValidateProxy = onValidateProxy,
                            onAddDrive = onAddDrive,
                            onToggleDriveEnabled = onToggleDriveEnabled,
                            onDeleteDrive = onDeleteDrive,
                            onOpenVaultForDrive = { drive -> onOpenVaultForDrive(drive.id) },
                            onLanStartReceive = onLanStartReceive,
                            onLanStopReceive = onLanStopReceive,
                            onLanCopyShareLink = onLanCopyShareLink,
                            onLanPeerLinkChange = onLanPeerLinkChange,
                            onLanRequestSendFile = onLanRequestSendFile,
                            onLanImportReceived = onLanImportReceived,
                            onMeshScanQr = onMeshScanQr,
                            onMeshApplyLink = onMeshApplyLink,
                            onMeshToggleManual = onMeshToggleManual,
                            onMeshToggleConnectCard = onMeshToggleConnectCard,
                            onMeshServerInputChange = onMeshServerInputChange,
                            onMeshCodeInputChange = onMeshCodeInputChange,
                            onMeshNameInputChange = onMeshNameInputChange,
                            onMeshProbeServer = onMeshProbeServer,
                            onMeshPair = onMeshPair,
                            onMeshPickFolder = onMeshPickFolder,
                            onMeshWifiOnlyChange = onMeshWifiOnlyChange,
                            onMeshSyncNow = onMeshSyncNow,
                            onMeshToggleLog = onMeshToggleLog,
                            onMeshClearLog = onMeshClearLog,
                        )
                        AppDestination.SETTINGS -> SettingsScreen(
                            state = state,
                            strings = strings,
                            onSelectLanguage = onSelectLanguage,
                            onSelectTheme = onSelectTheme,
                            onReconcileCache = onReconcileCache,
                            onConnectServer = onConnectServer,
                            onRefreshServerSnapshot = onRefreshServerSnapshot,
                            onDisconnectServerLink = onDisconnectServerLink,
                            onSyncCrossDeviceNow = onSyncCrossDeviceNow,
                            onOpenSharingHub = onOpenSharingHub,
                            onSelectBillingMarket = onSelectBillingMarket,
                            onRefreshBilling = onRefreshBilling,
                        )
                    }
                }
            }

            if (showNowPlaying && activeTrack != null) {
                NowPlayingSheet(
                    player = player,
                    strings = strings,
                    onDismiss = { showNowPlaying = false },
                    onTogglePlayPause = onTogglePlayPause,
                    onSkipNext = onSkipNext,
                    onSkipPrevious = onSkipPrevious,
                    onSeekTo = onSeekTo,
                    onToggleShuffle = onToggleShuffle,
                    onCycleRepeat = onCycleRepeat,
                    onSetSpeed = onSetPlaybackSpeed,
                    onSetCrossfade = onSetCrossfadeSecs,
                    onSetEqEnabled = onSetEqEnabled,
                    onApplyEqPreset = onApplyEqPreset,
                    onSetEqBand = onSetEqBandLevel,
                    onSetRating = onSetRating,
                    onToggleFavorite = onToggleFavorite,
                )
            }

            if (state.shareItem.open) {
                ShareItemSheet(
                    shareState = state.shareItem,
                    strings = strings,
                    onDismiss = onDismissShareItem,
                    onToggleRecipientOffline = onToggleShareRecipientOffline,
                    onToggleRecipientHasApp = onToggleShareRecipientHasApp,
                    onCopyChannelReference = onCopyChannelReference,
                    onSendViaDirectLan = onShareSendViaDirectLan,
                    onOpenSharingHub = {
                        onDismissShareItem()
                        onOpenSharingHub()
                    },
                )
            }

            if (state.sharingHub.open) {
                SharingWorkspacesSheet(
                    state = state,
                    strings = strings,
                    onDismiss = onCloseSharingHub,
                    onRefresh = onRefreshSharingHub,
                    onCreateShareLink = onCreateShareLink,
                    onRevokeShareLink = onRevokeShareLink,
                    onSaveIncomingShare = onSaveIncomingShare,
                    onCreateFileRequest = onCreateFileRequest,
                    onRevokeFileRequest = onRevokeFileRequest,
                    onRevokeEncryptedGrant = onRevokeEncryptedGrant,
                    onCreateWorkspace = onCreateWorkspace,
                    onSelectWorkspace = onSelectWorkspace,
                    onInviteWorkspaceMember = onInviteWorkspaceMember,
                    onAcceptWorkspaceInvitation = onAcceptWorkspaceInvitation,
                    onPostWorkspaceComment = onPostWorkspaceComment,
                    onMarkWorkspaceRead = onMarkWorkspaceRead,
                )
            }

            if (state.vault.open) {
                VaultSheet(
                    vault = state.vault,
                    language = state.language,
                    strings = strings,
                    onDismiss = onCloseVault,
                    onCreateVault = onCreateVault,
                    onUnlockWithPassword = onUnlockVaultWithPassword,
                    onUnlockWithRecoveryJson = onUnlockVaultWithRecoveryJson,
                    onLockVault = onLockVault,
                    onRequestEncryptFile = onRequestEncryptFileIntoVault,
                    onRequestDecryptExport = onRequestDecryptExportItem,
                    onExportRecoveryKit = onExportRecoveryKit,
                    onCopyRecoveryKit = onCopyRecoveryKit,
                    onSaveRecoveryKitFile = onSaveRecoveryKitFile,
                    onDismissRecoveryKitPreview = onDismissRecoveryKitPreview,
                    onChangePassword = onChangeVaultPassword,
                )
            }
        }
    }
}

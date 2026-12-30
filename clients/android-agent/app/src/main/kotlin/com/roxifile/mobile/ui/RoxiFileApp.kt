package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.material.icons.outlined.Storage
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.FolderSummary
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.ProxyCheckResult
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppThemeMode
import com.roxifile.mobile.i18n.stringsFor
import com.roxifile.mobile.state.AppDestination
import com.roxifile.mobile.state.DrivesSubTab
import com.roxifile.mobile.state.RoxiAppUiState
import com.roxifile.mobile.ui.theme.RoxiTheme

@Composable
fun RoxiFileApp(
    state: RoxiAppUiState,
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
    onRenameItem: (ItemSummary, String) -> Unit,
    onLoadItemTags: (String) -> Unit,
    onSaveItemTags: (ItemSummary, List<String>) -> Unit,
    onSetItemOfflinePinned: (ItemSummary, Boolean) -> Unit,
    onPlayAudio: (ItemSummary) -> Unit,
    onTogglePlayPause: () -> Unit,
    onStopAudio: () -> Unit,
    onSetItemTrashed: (ItemSummary, Boolean) -> Unit,
    onDeleteItemPermanently: (ItemSummary) -> Unit,
    onValidateProxy: (String) -> Result<ProxyCheckResult>,
    onAddDrive: (DriveKind, String, String?, String?, String?) -> Unit,
    onToggleDriveEnabled: (DriveSummary, Boolean) -> Unit,
    onDeleteDrive: (DriveSummary) -> Unit,
    onReconcileCache: () -> Unit,
    onDisconnectServerLink: () -> Unit,
    onConsumeSnackbar: () -> Unit,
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
            Scaffold(
                snackbarHost = { SnackbarHost(snackbarHostState) },
                bottomBar = {
                    Column {
                        if (state.miniPlayer.itemId != null) {
                            Surface(
                                color = MaterialTheme.colorScheme.surfaceVariant,
                                shape = RoundedCornerShape(topStart = 12.dp, topEnd = 12.dp),
                                tonalElevation = 3.dp,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 14.dp, vertical = 6.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.LibraryMusic,
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.primary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = state.miniPlayer.title,
                                            style = MaterialTheme.typography.labelMedium,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            text = state.miniPlayer.error
                                                ?: if (state.miniPlayer.isPlaying) {
                                                    strings.miniPlayerPlaying
                                                } else {
                                                    strings.miniPlayerPaused
                                                },
                                            style = MaterialTheme.typography.labelSmall,
                                            color = if (state.miniPlayer.error != null) {
                                                MaterialTheme.colorScheme.error
                                            } else {
                                                MaterialTheme.colorScheme.onSurfaceVariant
                                            },
                                        )
                                    }
                                    IconButton(onClick = onTogglePlayPause) {
                                        Icon(
                                            imageVector = if (state.miniPlayer.isPlaying) {
                                                Icons.Outlined.Pause
                                            } else {
                                                Icons.Outlined.PlayArrow
                                            },
                                            contentDescription = strings.actionPlayAudio,
                                        )
                                    }
                                    IconButton(onClick = onStopAudio) {
                                        Icon(
                                            imageVector = Icons.Outlined.Close,
                                            contentDescription = strings.actionClose,
                                        )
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
                            onToggleFavorite = onToggleFavorite,
                            onRenameItem = onRenameItem,
                            onLoadItemTags = onLoadItemTags,
                            onSaveItemTags = onSaveItemTags,
                            onSetItemOfflinePinned = onSetItemOfflinePinned,
                            onPlayAudio = onPlayAudio,
                            onSetItemTrashed = onSetItemTrashed,
                            onDeleteItemPermanently = onDeleteItemPermanently,
                        )
                        AppDestination.MUSIC -> MusicScreen(
                            state = state,
                            strings = strings,
                            onPlayTrack = onPlayAudio,
                            onTogglePlayPause = onTogglePlayPause,
                        )
                        AppDestination.GALLERY -> GalleryScreen(
                            state = state,
                            strings = strings,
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
                            onDisconnectServerLink = onDisconnectServerLink,
                        )
                    }
                }
            }
        }
    }
}

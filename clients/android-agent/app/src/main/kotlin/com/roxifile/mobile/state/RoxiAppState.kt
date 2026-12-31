package com.roxifile.mobile.state

import com.roxifile.mobile.core.BillingEntitlementCacheSummary
import com.roxifile.mobile.core.CacheSummary
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.FolderSummary
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.OnDeviceMixSummary
import com.roxifile.mobile.core.PlaylistSummary
import com.roxifile.mobile.core.ServerLinkSummary
import com.roxifile.mobile.core.ShareDeliveryPlanSummary
import com.roxifile.mobile.gallery.CameraBackupPolicy
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppThemeMode
import com.roxifile.mobile.media.MusicPlayerUiState
import com.roxifile.mobile.server.BillingCatalogResponse
import com.roxifile.mobile.server.CloudPlaylistSummary
import com.roxifile.mobile.server.CloudRecommendationsResponse
import com.roxifile.mobile.server.EncryptedGrantLists
import com.roxifile.mobile.server.FileRequestSummary
import com.roxifile.mobile.server.IncomingShareSummary
import com.roxifile.mobile.server.ServerCloudSnapshot
import com.roxifile.mobile.server.ShareLinkSummary
import com.roxifile.mobile.server.TrustedRecipientSummary
import com.roxifile.mobile.server.WorkspaceDetail
import com.roxifile.mobile.server.WorkspaceSummary

enum class AppDestination {
    FILES,
    MUSIC,
    GALLERY,
    DRIVES,
    SETTINGS,
}

enum class DrivesSubTab {
    DIRECT,
    MESH,
}

enum class MeshBadgeTone {
    OK,
    WARN,
    ERR,
}

data class MeshUiState(
    val connected: Boolean = false,
    val deviceName: String = "",
    val serverUrl: String = "",
    val serverInput: String = "",
    val pairingCodeInput: String = "",
    val deviceNameInput: String = "",
    val showManualSetup: Boolean = false,
    val showConnectCard: Boolean = true,
    val wifiOnly: Boolean = true,
    val sharedTreeUri: String? = null,
    val sharedFolderLabel: String = "",
    val onWifi: Boolean = false,
    val batteryPercent: Int = 100,
    val charging: Boolean = false,
    val badgeText: String = "",
    val badgeTone: MeshBadgeTone = MeshBadgeTone.WARN,
    val bannerMessage: String? = null,
    val logs: List<String> = emptyList(),
    val logExpanded: Boolean = false,
    val busy: Boolean = false,
)

data class ProtectedItemDisplay(
    val item: ItemSummary,
    val decryptedName: String,
    val decryptedTags: List<String> = emptyList(),
    val decryptedDescription: String = "",
)

data class VaultUiState(
    val open: Boolean = false,
    val busy: Boolean = false,
    val driveId: String? = null,
    val driveLabel: String? = null,
    val hasVault: Boolean = false,
    val unlocked: Boolean = false,
    val pendingRecoveryKitJson: String? = null,
    val protectedItems: List<ProtectedItemDisplay> = emptyList(),
    val errorMessage: String? = null,
)

data class FolderCrumb(
    val id: String,
    val name: String,
)

data class DirectLanUiState(
    val receiving: Boolean = false,
    val shareLink: String? = null,
    val ipHint: String = "",
    val port: Int = 0,
    val receivedFiles: List<String> = emptyList(),
    val peerLinkInput: String = "",
    val busy: Boolean = false,
    val lastStatus: String? = null,
)

data class ServerCloudUiState(
    val connecting: Boolean = false,
    val snapshot: ServerCloudSnapshot? = null,
    val errorMessage: String? = null,
)

data class ShareItemUiState(
    val open: Boolean = false,
    val item: ItemSummary? = null,
    val recipientOffline24x7: Boolean = false,
    val recipientHasRoxifileApp: Boolean = true,
    val plan: ShareDeliveryPlanSummary? = null,
)

data class SharingHubUiState(
    val open: Boolean = false,
    val busy: Boolean = false,
    val outgoingLinks: List<ShareLinkSummary> = emptyList(),
    val incomingShares: List<IncomingShareSummary> = emptyList(),
    val fileRequests: List<FileRequestSummary> = emptyList(),
    val encryptedGrants: EncryptedGrantLists = EncryptedGrantLists(emptyList(), emptyList()),
    val trustedRecipients: List<TrustedRecipientSummary> = emptyList(),
    val workspaces: List<WorkspaceSummary> = emptyList(),
    val selectedWorkspace: WorkspaceDetail? = null,
    val lastCreatedToken: String? = null,
    val errorMessage: String? = null,
)

data class CloudMusicUiState(
    val busy: Boolean = false,
    val cloudPlaylists: List<CloudPlaylistSummary> = emptyList(),
    val discoveredPlaylists: List<CloudPlaylistSummary> = emptyList(),
    val verifiedCurators: List<com.roxifile.mobile.server.VerifiedCuratorModel> = emptyList(),
    val discoverQuery: String = "",
    val followedIds: Set<String> = emptySet(),
    val likedIds: Set<String> = emptySet(),
    val errorMessage: String? = null,
)

data class CrossDeviceSyncUiState(
    val syncing: Boolean = false,
    val catalogCursorUnix: Long = 0L,
    val mirroredItemCount: Int = 0,
    val playbackRevision: Long = 0L,
    val lastDeviceLabel: String = "",
    val lastSyncedAtUnix: Long = 0L,
    val lastStatus: String? = null,
)

data class RecommendationsUiState(
    val loading: Boolean = false,
    val syncingTaste: Boolean = false,
    val onDeviceMixes: List<OnDeviceMixSummary> = emptyList(),
    val cloudRecommendations: CloudRecommendationsResponse? = null,
    val lastStatus: String? = null,
)

data class BillingUiState(
    val loading: Boolean = false,
    val market: String = "international",
    val distributionChannel: String = "android_direct_apk",
    val allowsExternalWebCheckout: Boolean = true,
    val allowedRails: List<String> = emptyList(),
    val cachedEntitlements: BillingEntitlementCacheSummary = BillingEntitlementCacheSummary(
        planTier = "free",
        subscriptionStatus = null,
        s3EdgeStorageBytes = 0L,
        aiCreditsBalance = 0L,
        musicProFeatures = false,
        alwaysOnCloudShareBridge = false,
        crossDeviceSync = false,
        managedWanMeshRelay = false,
        workspacesRbacAndEncrypted = false,
        hostedAiAndMcp = false,
        gatesEnforced = false,
        zeroPrivacyPenaltyGuaranteed = true,
        updatedAtUnix = 0L,
    ),
    val catalog: BillingCatalogResponse? = null,
    val errorMessage: String? = null,
)

data class RoxiAppUiState(
    val initialized: Boolean = false,
    val busy: Boolean = false,
    val language: AppLanguage = AppLanguage.EN,
    val themeMode: AppThemeMode = AppThemeMode.SYSTEM,
    val onboardingCompleted: Boolean = false,
    val activeTab: AppDestination = AppDestination.FILES,
    val drivesSubTab: DrivesSubTab = DrivesSubTab.DIRECT,
    val openAddDriveOnEntry: Boolean = false,
    val drives: List<DriveSummary> = emptyList(),
    val secretSavedDriveIds: Set<String> = emptySet(),
    val selectedDriveId: String? = null,
    val folderStack: List<FolderCrumb> = emptyList(),
    val folders: List<FolderSummary> = emptyList(),
    val items: List<ItemSummary> = emptyList(),
    val allAudioItems: List<ItemSummary> = emptyList(),
    val allMediaItems: List<ItemSummary> = emptyList(),
    val cachedItemIds: Set<String> = emptySet(),
    val playlists: List<PlaylistSummary> = emptyList(),
    val playlistTrackCounts: Map<String, Int> = emptyMap(),
    val itemTags: Map<String, List<String>> = emptyMap(),
    val searchQuery: String = "",
    val searchResults: List<ItemSummary> = emptyList(),
    val showTrash: Boolean = false,
    val cacheUsage: CacheSummary = CacheSummary(0L, 0L, 256L * 1024L * 1024L, 0L),
    val serverLink: ServerLinkSummary? = null,
    val deviceModel: String = "RoxiFile Mobile",
    val recommendedWakeSecs: Long = 180L,
    val mesh: MeshUiState = MeshUiState(),
    val directLan: DirectLanUiState = DirectLanUiState(),
    val serverCloud: ServerCloudUiState = ServerCloudUiState(),
    val shareItem: ShareItemUiState = ShareItemUiState(),
    val sharingHub: SharingHubUiState = SharingHubUiState(),
    val cloudMusic: CloudMusicUiState = CloudMusicUiState(),
    val crossDeviceSync: CrossDeviceSyncUiState = CrossDeviceSyncUiState(),
    val recommendations: RecommendationsUiState = RecommendationsUiState(),
    val billing: BillingUiState = BillingUiState(),
    val musicPlayer: MusicPlayerUiState = MusicPlayerUiState(),
    val cameraBackup: CameraBackupPolicy = CameraBackupPolicy(),
    val vault: VaultUiState = VaultUiState(),
    val snackbarMessage: String? = null,
) {
    val currentFolderId: String?
        get() = folderStack.lastOrNull()?.id

    val selectedDrive: DriveSummary?
        get() = drives.firstOrNull { it.id == selectedDriveId }
}

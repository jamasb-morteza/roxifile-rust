package com.roxifile.mobile.i18n

enum class AppLanguage {
    EN,
    FA,
    ;

    val isRtl: Boolean
        get() = this == FA

    val code: String
        get() = when (this) {
            EN -> "en"
            FA -> "fa"
        }

    companion object {
        fun fromCode(raw: String?): AppLanguage =
            if (raw.equals("fa", ignoreCase = true)) FA else EN
    }
}

enum class AppThemeMode {
    SYSTEM,
    LIGHT,
    DARK,
    ;

    companion object {
        fun fromName(raw: String?): AppThemeMode =
            entries.firstOrNull { it.name.equals(raw, ignoreCase = true) } ?: SYSTEM
    }
}

interface AppStrings {
    val appName: String
    val standaloneBadge: String
    val connectedBadge: String
    val languageToggleLabel: String

    // Navigation
    val navFiles: String
    val navMusic: String
    val navGallery: String
    val navDrives: String
    val navSettings: String

    // Onboarding
    val onboardingTitle: String
    val onboardingSubtitle: String
    val onboardingCardNoAccountTitle: String
    val onboardingCardNoAccountBody: String
    val onboardingCardKeystoreTitle: String
    val onboardingCardKeystoreBody: String
    val onboardingCardVaultTitle: String
    val onboardingCardVaultBody: String
    val onboardingAddTelegramDrive: String
    val onboardingCreateLocalWorkspace: String
    val onboardingContinueStandalone: String

    // Files
    val filesTitle: String
    val filesSearchHint: String
    val filesSearchPrivacyNote: String
    val filesRootBreadcrumb: String
    val filesTrashToggle: String
    val filesImportAction: String
    val filesNewFolderAction: String
    val filesScanSafAction: String
    val filesNoDrivesTitle: String
    val filesNoDrivesBody: String
    val filesEmptyFolderTitle: String
    val filesEmptyFolderBody: String
    val filesEmptySearchTitle: String
    val filesEmptyTrashTitle: String
    val badgeProtected: String
    val badgeStandard: String
    val actionRename: String
    val actionTags: String
    val actionFavorite: String
    val actionUnfavorite: String
    val actionPinOffline: String
    val actionUnpinOffline: String
    val actionPlayAudio: String
    val actionMoveToTrash: String
    val actionRestore: String
    val actionDeletePermanently: String
    val actionDeleteFolder: String
    val actionCancel: String
    val actionSave: String
    val actionCreate: String
    val actionAdd: String
    val actionDelete: String
    val actionClose: String
    val dialogNewFolderTitle: String
    val dialogFolderNameLabel: String
    val dialogRenameTitle: String
    val dialogTagsTitle: String
    val dialogTagsHint: String
    val dialogConfirmDeleteTitle: String
    val dialogConfirmDeleteBody: String
    val itemInspectorDetails: String
    val itemInspectorSha: String
    val itemInspectorDrive: String
    val itemInspectorSize: String
    val itemInspectorMime: String

    // Music & Gallery
    val musicTitle: String
    val musicTabTracks: String
    val musicTabPlaylists: String
    val musicTabQueue: String
    val musicEmptyTitle: String
    val musicEmptyBody: String
    val musicPlaylistsLabel: String
    val musicPlaylistsEmpty: String
    val musicQueueEmpty: String
    val musicSyncFolderAction: String
    val musicCreatePlaylistAction: String
    val musicPlaylistNameLabel: String
    val musicPlaylistDescLabel: String
    val musicPlayPlaylist: String
    val musicPinPlaylistOffline: String
    val musicAddToQueue: String
    val musicAddToPlaylist: String
    val musicClearQueue: String
    val musicSaveQueueAsPlaylist: String
    val musicCrossfadeLabel: String
    val musicEqualizerLabel: String
    val musicEqUnsupported: String
    val musicSpeedLabel: String
    val musicShuffleLabel: String
    val musicRepeatLabel: String
    val musicPlaysSuffix: String
    val musicCachedBadge: String
    val musicRatingLabel: String
    val musicEqFlat: String
    val musicEqBassBoost: String
    val musicEqVocal: String
    val musicEqAcoustic: String
    val musicEqLateNight: String
    val galleryTitle: String
    val galleryFilterAll: String
    val galleryFilterPhotos: String
    val galleryFilterVideos: String
    val galleryFilterProtected: String
    val galleryEmptyTitle: String
    val galleryEmptyBody: String
    val galleryBackupTitle: String
    val galleryBackupEnabled: String
    val galleryBackupPickFolder: String
    val galleryBackupWifiOnly: String
    val galleryBackupChargingOnly: String
    val galleryBackupIncludeVideos: String
    val galleryBackupMinBattery: String
    val galleryBackupRunNow: String
    val galleryBackupNoFolder: String
    val galleryBackupOffHint: String
    val galleryProtectedPreviewBlocked: String
    val miniPlayerPlaying: String
    val miniPlayerPaused: String

    // ROXIF001 Vault
    val vaultTitle: String
    val vaultActionOpen: String
    val vaultWarningTitle: String
    val vaultWarningBody: String
    val vaultCreateTitle: String
    val vaultPasswordLabel: String
    val vaultConfirmPasswordLabel: String
    val vaultPasswordMismatch: String
    val vaultPasswordTooShort: String
    val vaultCreateButton: String
    val vaultRecoveryKitTitle: String
    val vaultRecoveryKitHint: String
    val vaultSaveRecoveryKit: String
    val vaultCopyRecoveryKit: String
    val vaultUnlockTitle: String
    val vaultUnlockWithPassword: String
    val vaultUnlockWithRecovery: String
    val vaultRecoveryJsonLabel: String
    val vaultUnlockButton: String
    val vaultUnlockedBadge: String
    val vaultLockButton: String
    val vaultEncryptFileButton: String
    val vaultDecryptExportButton: String
    val vaultExportRecoveryButton: String
    val vaultChangePasswordButton: String
    val vaultNewPasswordLabel: String
    val vaultEmptyProtected: String
    val vaultFileEncrypted: String
    val vaultFileDecrypted: String
    val vaultPasswordChanged: String
    val vaultUnlockFailed: String
    val vaultRecoveryCopied: String

    // Drives & Mesh
    val drivesTabDirect: String
    val drivesTabMesh: String
    val drivesDisclosureTitle: String
    val drivesDisclosureBody: String
    val drivesAddButton: String
    val drivesEmptyTitle: String
    val drivesEmptyBody: String
    val driveKindLocalFolder: String
    val driveKindPrivateChannel: String
    val driveKindBotToken: String
    val driveKindPersonalAccount: String
    val driveKindMeshPeer: String
    val driveKindLocalFolderDesc: String
    val driveKindPrivateChannelDesc: String
    val driveKindBotTokenDesc: String
    val driveKindPersonalAccountDesc: String
    val driveEnabledLabel: String
    val driveDisabledLabel: String
    val driveKeystorePrefix: String
    val driveProxyPrefix: String
    val driveProxyNone: String
    val driveSecretSavedBadge: String
    val addDriveDialogTitle: String
    val addDriveLabelField: String
    val addDriveChannelPeerField: String
    val addDriveBotTokenField: String
    val addDriveProxyField: String
    val addDriveProxyHint: String
    val addDriveValidateProxy: String
    val addDriveProxyValid: String
    val addDriveProxyInvalid: String
    val addDriveMtprotoNotice: String
    val addDriveSessionIdentityLabel: String
    val deleteDriveTitle: String
    val deleteDriveBody: String

    // Mesh P2P Agent
    val meshHeaderTitle: String
    val meshHeaderSubtitle: String
    val meshConnectedAs: String
    val meshStatusReady: String
    val meshStatusConnected: String
    val meshScanQr: String
    val meshPasteLink: String
    val meshManualSetup: String
    val meshSwitchServer: String
    val meshServerUrlLabel: String
    val meshPairingCodeLabel: String
    val meshDeviceNameLabel: String
    val meshTestButton: String
    val meshPairButton: String
    val meshSharedFolderTitle: String
    val meshNoFolderSelected: String
    val meshChooseFolder: String
    val meshWifiOnlyLabel: String
    val meshSyncNow: String
    val meshActivityLog: String
    val meshShowLog: String
    val meshHideLog: String
    val meshClearLog: String
    val meshNoActivity: String
    val meshPasteDialogTitle: String
    val meshPasteDialogBody: String
    val meshConnectButton: String

    // Direct LAN P2P & Platform Scope
    val lanDirectTitle: String
    val lanDirectBody: String
    val lanPlatformScopeNote: String
    val lanStartReceive: String
    val lanStopReceive: String
    val lanListeningAt: String
    val lanCopyLink: String
    val lanLinkCopied: String
    val lanPeerLinkLabel: String
    val lanPeerLinkHint: String
    val lanScanQrButton: String
    val lanSendFileButton: String
    val lanReceivedTitle: String
    val lanReceivedEmpty: String
    val lanImportToDrive: String
    val lanInvalidLink: String
    val lanTransferSuccess: String

    // Settings
    val settingsTitle: String
    val settingsLanguageSection: String
    val settingsThemeSection: String
    val settingsThemeSystem: String
    val settingsThemeLight: String
    val settingsThemeDark: String
    val settingsCacheSection: String
    val settingsCacheUsed: String
    val settingsCachePinned: String
    val settingsCacheEntries: String
    val settingsReconcileCache: String
    val settingsPowerSection: String
    val settingsWakeInterval: String
    val settingsServerLinkSection: String
    val settingsStandaloneStatus: String
    val settingsStandaloneHint: String
    val settingsServerUrlLabel: String
    val settingsApiTokenLabel: String
    val settingsApiTokenHint: String
    val settingsConnectServer: String
    val settingsRefreshSnapshot: String
    val settingsGrantedScopes: String
    val settingsDeniedScopes: String
    val settingsCloudSummary: String
    val settingsConnectedSuccess: String
    val settingsDisconnectServer: String
    val settingsDisconnectSuccess: String
    val settingsIdentityLabel: String
    val settingsVersionLabel: String

    // Billing & Entitlements (ROXI-MOBILE.15)
    val billingSectionTitle: String
    val billingTierLabel: String
    val billingMarketIran: String
    val billingMarketIntl: String
    val billingChannelDirectApk: String
    val billingChannelGooglePlay: String
    val billingS3EdgeLabel: String
    val billingAiCreditsLabel: String
    val billingAllowedRailsLabel: String
    val billingRefreshAction: String
    val billingZeroPrivacyNote: String
    val billingStandaloneNote: String
    val billingAwaitingPspBadge: String
    val billingFreeLaunchBadge: String
    val billingFreeLaunchNote: String
    val billingGatesEnforcedNote: String

    // PLG deep links & Listening Wrapped (ROXI-MOBILE.17)
    val plgShareLinkOpened: String
    val plgPlaylistOpened: String
    val wrappedActionLabel: String
    val wrappedTitle: String
    val wrappedMonthly: String
    val wrappedYearly: String
    val wrappedShareTextAction: String
    val wrappedClose: String
    val wrappedExcludedNote: String
    val plgCuratorOpened: String
    val musicVerifiedCuratorsTitle: String
    val musicCuratorVerifiedBadge: String
    val musicCuratorSupportsFans: String

    // Four-Path Sharing Delivery, Mode B Sharing/Workspaces, Discover & Sync (ROXI-MOBILE.11-.13)
    val shareSheetTitle: String
    val shareSheetSubtitle: String
    val shareRecommendedBadge: String
    val sharePathChannelRef: String
    val sharePathMeshP2p: String
    val sharePathCloudBridge: String
    val sharePathWebSession: String
    val shareBandwidthZero: String
    val shareBandwidthSignaling: String
    val shareBandwidthMetered: String
    val shareBandwidthProxy: String
    val shareE2eePreserved: String
    val shareOptInRequired: String
    val shareCopyChannelUri: String
    val shareChannelPeerLabel: String
    val shareChannelMsgIdLabel: String
    val shareSendViaLan: String
    val shareOpenCloudHub: String
    val shareRecipientOfflineToggle: String
    val shareRecipientHasAppToggle: String
    val shareChannelLinkCopied: String
    val shareChannelOpened: String
    val shareChannelInvalid: String

    val hubTitle: String
    val hubTabLinks: String
    val hubTabRequests: String
    val hubTabWorkspaces: String
    val hubTabGrants: String
    val hubNotConnectedTitle: String
    val hubNotConnectedBody: String
    val hubOutgoingTitle: String
    val hubIncomingTitle: String
    val hubCreateLinkTitle: String
    val hubTargetFileIdLabel: String
    val hubAudienceLabel: String
    val hubRecipientIdLabel: String
    val hubCreateButton: String
    val hubRevokeButton: String
    val hubSaveToLibraryButton: String
    val hubSavedCopiedLabel: String
    val hubRequestsEmpty: String
    val hubRequestNameLabel: String
    val hubMaxSubmissionsLabel: String
    val hubWorkspacesEmpty: String
    val hubWorkspaceNameLabel: String
    val hubInviteEmailLabel: String
    val hubInviteTokenLabel: String
    val hubInviteButton: String
    val hubAcceptInviteButton: String
    val hubCommentHint: String
    val hubPostCommentButton: String
    val hubMarkReadButton: String
    val hubMembersLabel: String
    val hubCommentsLabel: String
    val hubGrantsEmpty: String
    val hubTrustedRecipientsLabel: String
    val hubTokenCreatedLabel: String

    val musicTabDiscover: String
    val musicCloudPlaylistsTitle: String
    val musicCloudPlaylistCreate: String
    val musicVisibilityLabel: String
    val musicCollaborativeLabel: String
    val musicDiscoverSearchHint: String
    val musicDiscoverEmpty: String
    val musicFollowAction: String
    val musicUnfollowAction: String
    val musicLikeAction: String
    val musicUnlikeAction: String
    val musicCopyAuthorizedBadge: String
    val musicCollaboratorEmailHint: String
    val musicAddCollaborator: String
    val musicShareTrack: String

    val syncSectionTitle: String
    val syncCatalogCursorLabel: String
    val syncMirroredItemsLabel: String
    val syncPlaybackRevLabel: String
    val syncNowAction: String
    val syncOpenSharingHub: String
    val syncDoneMessage: String
    val syncConflictMessage: String

    // Three-Layer Music Recommendations (ROXI-MOBILE.14)
    val recOnDeviceTitle: String
    val recOnDeviceBadge: String
    val recPlayMixAction: String
    val recTasteGraphTitle: String
    val recTasteConsentOn: String
    val recTasteConsentOff: String
    val recTasteUnknown: String
    val recConsentRequired: String
    val recNoSignals: String
    val recTasteDisclosure: String
    val recSyncTasteAction: String
    val recWithdrawTasteAction: String
    val recCuratedTitle: String
    val recCuratorPrefix: String
    val recMatchScorePrefix: String
    val recTasteSyncedMsg: String
    val recTasteWithdrawnMsg: String
    val recNoLocalMixesHint: String

    // Feedback
    val msgImported: String
    val msgSafIndexed: String
    val msgDriveAdded: String
    val msgDriveDeleted: String
    val msgReconciled: String
    val msgPinnedOffline: String
    val msgUnpinnedOffline: String
    val msgAudioNotCached: String
    val msgMissingFields: String
    val msgInvalidQr: String
    val msgInvalidPairingLink: String
}

object EnStrings : AppStrings {
    override val appName = "RoxiFile"
    override val standaloneBadge = "Standalone Mode"
    override val connectedBadge = "Server Linked"
    override val languageToggleLabel = "فارسی"

    override val navFiles = "Files"
    override val navMusic = "Music"
    override val navGallery = "Gallery"
    override val navDrives = "Drives"
    override val navSettings = "Settings"

    override val onboardingTitle = "Your private cloud, on your phone"
    override val onboardingSubtitle = "Use RoxiFile completely standalone with zero web account required. Connect to a RoxiFile server later only if you want sharing or workspaces."
    override val onboardingCardNoAccountTitle = "Zero-account local workspace"
    override val onboardingCardNoAccountBody = "Organize local folders, media, playlists, and direct Telegram drives right from this device with no central signup."
    override val onboardingCardKeystoreTitle = "Isolated device identity (RoxiFile Mobile)"
    override val onboardingCardKeystoreBody = "Credentials are sealed in Android Keystore with cloud backups disabled — never reused from RoxiFile Web (prevents AUTH_KEY_DUPLICATED)."
    override val onboardingCardVaultTitle = "Wire-compatible ROXIF001 Vault"
    override val onboardingCardVaultBody = "Native Rust encryption compatible with web Vault files and Recovery Kits, keeping protected items out of plaintext search."
    override val onboardingAddTelegramDrive = "Add Direct Telegram Drive"
    override val onboardingCreateLocalWorkspace = "Create Local Workspace"
    override val onboardingContinueStandalone = "Continue Standalone"

    override val filesTitle = "Files"
    override val filesSearchHint = "Search standard files, artists, tags…"
    override val filesSearchPrivacyNote = "ROXIF001 Protected items are excluded from plaintext search."
    override val filesRootBreadcrumb = "Root"
    override val filesTrashToggle = "Trash"
    override val filesImportAction = "Import"
    override val filesNewFolderAction = "New folder"
    override val filesScanSafAction = "Scan SAF"
    override val filesNoDrivesTitle = "No drives configured yet"
    override val filesNoDrivesBody = "Add a Local Folder or Direct Telegram Drive to start organizing files offline."
    override val filesEmptyFolderTitle = "This folder is empty"
    override val filesEmptyFolderBody = "Import a file from your device or create a subfolder."
    override val filesEmptySearchTitle = "No matching standard items"
    override val filesEmptyTrashTitle = "Trash is empty"
    override val badgeProtected = "Protected (E2EE)"
    override val badgeStandard = "Standard"
    override val actionRename = "Rename"
    override val actionTags = "Edit tags"
    override val actionFavorite = "Favorite"
    override val actionUnfavorite = "Unfavorite"
    override val actionPinOffline = "Pin offline"
    override val actionUnpinOffline = "Unpin"
    override val actionPlayAudio = "Play"
    override val actionMoveToTrash = "Move to trash"
    override val actionRestore = "Restore"
    override val actionDeletePermanently = "Delete permanently"
    override val actionDeleteFolder = "Delete folder"
    override val actionCancel = "Cancel"
    override val actionSave = "Save"
    override val actionCreate = "Create"
    override val actionAdd = "Add"
    override val actionDelete = "Delete"
    override val actionClose = "Close"
    override val dialogNewFolderTitle = "New folder"
    override val dialogFolderNameLabel = "Folder name"
    override val dialogRenameTitle = "Rename item"
    override val dialogTagsTitle = "Edit tags"
    override val dialogTagsHint = "Comma-separated tags"
    override val dialogConfirmDeleteTitle = "Delete permanently?"
    override val dialogConfirmDeleteBody = "This removes the catalog record and any local cached copy."
    override val itemInspectorDetails = "Details"
    override val itemInspectorSha = "SHA-256"
    override val itemInspectorDrive = "Drive"
    override val itemInspectorSize = "Size"
    override val itemInspectorMime = "MIME"

    override val musicTitle = "Music"
    override val musicTabTracks = "Tracks"
    override val musicTabPlaylists = "Playlists"
    override val musicTabQueue = "Queue"
    override val musicEmptyTitle = "No audio tracks yet"
    override val musicEmptyBody = "Import audio files in Files or tap Sync Folder to index local music."
    override val musicPlaylistsLabel = "Playlists"
    override val musicPlaylistsEmpty = "No playlists yet. Create one to organize tracks offline."
    override val musicQueueEmpty = "Playback queue is empty."
    override val musicSyncFolderAction = "Sync folder"
    override val musicCreatePlaylistAction = "New playlist"
    override val musicPlaylistNameLabel = "Playlist name"
    override val musicPlaylistDescLabel = "Description (optional)"
    override val musicPlayPlaylist = "Play"
    override val musicPinPlaylistOffline = "Pin offline"
    override val musicAddToQueue = "Add to queue"
    override val musicAddToPlaylist = "Add to playlist"
    override val musicClearQueue = "Clear queue"
    override val musicSaveQueueAsPlaylist = "Save as playlist"
    override val musicCrossfadeLabel = "Crossfade"
    override val musicEqualizerLabel = "5-Band Equalizer"
    override val musicEqUnsupported = "Hardware equalizer unavailable on this device."
    override val musicSpeedLabel = "Speed"
    override val musicShuffleLabel = "Shuffle"
    override val musicRepeatLabel = "Repeat"
    override val musicPlaysSuffix = "plays"
    override val musicCachedBadge = "Offline"
    override val musicRatingLabel = "Rating"
    override val musicEqFlat = "Flat"
    override val musicEqBassBoost = "Bass"
    override val musicEqVocal = "Vocal"
    override val musicEqAcoustic = "Acoustic"
    override val musicEqLateNight = "Night"
    override val galleryTitle = "Gallery"
    override val galleryFilterAll = "All"
    override val galleryFilterPhotos = "Photos"
    override val galleryFilterVideos = "Videos"
    override val galleryFilterProtected = "Protected"
    override val galleryEmptyTitle = "No photos or videos yet"
    override val galleryEmptyBody = "Import media in Files or enable automatic camera backup below."
    override val galleryBackupTitle = "Automatic Camera Backup"
    override val galleryBackupEnabled = "Enable background camera backup (opt-in)"
    override val galleryBackupPickFolder = "Choose camera folder"
    override val galleryBackupWifiOnly = "Wi-Fi only"
    override val galleryBackupChargingOnly = "Charging only"
    override val galleryBackupIncludeVideos = "Include videos"
    override val galleryBackupMinBattery = "Min battery"
    override val galleryBackupRunNow = "Backup now"
    override val galleryBackupNoFolder = "No camera folder selected"
    override val galleryBackupOffHint = "Off by default. Backups run via WorkManager only under your power and Wi-Fi rules."
    override val galleryProtectedPreviewBlocked = "Encrypted (unlock Vault to decrypt)"
    override val miniPlayerPlaying = "Playing"
    override val miniPlayerPaused = "Paused"

    override val vaultTitle = "ROXIF001 Vault"
    override val vaultActionOpen = "Vault"
    override val vaultWarningTitle = "Irreversible loss warning"
    override val vaultWarningBody = "If you lose both your Vault password and your roxifile-recovery-v1 Recovery Kit, encrypted files cannot be recovered by anyone."
    override val vaultCreateTitle = "Create local Vault"
    override val vaultPasswordLabel = "Vault password (min 12 chars)"
    override val vaultConfirmPasswordLabel = "Confirm password"
    override val vaultPasswordMismatch = "Passwords do not match"
    override val vaultPasswordTooShort = "Use at least 12 characters"
    override val vaultCreateButton = "Create Vault"
    override val vaultRecoveryKitTitle = "Save your Recovery Kit"
    override val vaultRecoveryKitHint = "Store this roxifile-recovery-v1 JSON safely offline before closing."
    override val vaultSaveRecoveryKit = "Save .json"
    override val vaultCopyRecoveryKit = "Copy JSON"
    override val vaultUnlockTitle = "Unlock Vault"
    override val vaultUnlockWithPassword = "Password"
    override val vaultUnlockWithRecovery = "Recovery Kit"
    override val vaultRecoveryJsonLabel = "Paste roxifile-recovery-v1 JSON"
    override val vaultUnlockButton = "Unlock"
    override val vaultUnlockedBadge = "Unlocked"
    override val vaultLockButton = "Lock"
    override val vaultEncryptFileButton = "Encrypt file"
    override val vaultDecryptExportButton = "Decrypt & export"
    override val vaultExportRecoveryButton = "Export Recovery Kit"
    override val vaultChangePasswordButton = "Change password"
    override val vaultNewPasswordLabel = "New password (min 12 chars)"
    override val vaultEmptyProtected = "No encrypted files in this drive yet."
    override val vaultFileEncrypted = "File encrypted and stored in local Vault cache"
    override val vaultFileDecrypted = "File decrypted and exported"
    override val vaultPasswordChanged = "Vault password updated"
    override val vaultUnlockFailed = "Invalid password or Recovery Kit"
    override val vaultRecoveryCopied = "Recovery Kit copied to clipboard"

    override val drivesTabDirect = "Direct Drives"
    override val drivesTabMesh = "Mesh P2P"
    override val drivesDisclosureTitle = "On-device trust & session isolation"
    override val drivesDisclosureBody = "Drives stay strictly on this phone under Android Keystore (allowBackup=false) with session identity \"RoxiFile Mobile\". Never shared with RoxiFile Web."
    override val drivesAddButton = "Add Drive"
    override val drivesEmptyTitle = "No local or Telegram drives"
    override val drivesEmptyBody = "Start least-privilege with a Local Folder, Private Channel, Bot Token, or Personal MTProto drive."
    override val driveKindLocalFolder = "Local Folder (SAF)"
    override val driveKindPrivateChannel = "Private Channel Drive"
    override val driveKindBotToken = "Personal Bot Token"
    override val driveKindPersonalAccount = "Personal Account (MTProto)"
    override val driveKindMeshPeer = "Mesh Peer"
    override val driveKindLocalFolderDesc = "Lowest access · confined to folders you explicitly pick on this device."
    override val driveKindPrivateChannelDesc = "Scoped to a single private Telegram channel ID."
    override val driveKindBotTokenDesc = "Scoped bot credentials sealed in Android Keystore."
    override val driveKindPersonalAccountDesc = "Direct on-device grammers-client session (never uploaded to RoxiFile Web)."
    override val driveEnabledLabel = "Enabled"
    override val driveDisabledLabel = "Paused"
    override val driveKeystorePrefix = "Keystore alias"
    override val driveProxyPrefix = "Proxy"
    override val driveProxyNone = "Direct / System VPN"
    override val driveSecretSavedBadge = "Keystore sealed"
    override val addDriveDialogTitle = "Add direct drive"
    override val addDriveLabelField = "Drive label"
    override val addDriveChannelPeerField = "Telegram channel / peer ID"
    override val addDriveBotTokenField = "Bot token (sealed in Android Keystore)"
    override val addDriveProxyField = "Optional proxy URL"
    override val addDriveProxyHint = "socks5://, socks5h://, or http://host:port"
    override val addDriveValidateProxy = "Validate"
    override val addDriveProxyValid = "Valid proxy route"
    override val addDriveProxyInvalid = "Invalid proxy URL"
    override val addDriveMtprotoNotice = "Live Telegram MTProto authentication runs on-device via the bundled Rust grammers-client engine once API credentials and interactive phone/QR sign-in are completed on device."
    override val addDriveSessionIdentityLabel = "Session identity"
    override val deleteDriveTitle = "Remove drive?"
    override val deleteDriveBody = "Deletes its local catalog entries and wipes its Android Keystore secret entry."

    override val meshHeaderTitle = "Mesh P2P Storage Agent"
    override val meshHeaderSubtitle = "Direct LAN/Wi-Fi transfers with zero central payload relay."
    override val meshConnectedAs = "Connected as"
    override val meshStatusReady = "Ready"
    override val meshStatusConnected = "Connected"
    override val meshScanQr = "Scan QR Code"
    override val meshPasteLink = "Paste Link"
    override val meshManualSetup = "Manual"
    override val meshSwitchServer = "Switch"
    override val meshServerUrlLabel = "Server URL"
    override val meshPairingCodeLabel = "Pairing code (rxp_…)"
    override val meshDeviceNameLabel = "Device name"
    override val meshTestButton = "Test"
    override val meshPairButton = "Pair Device"
    override val meshSharedFolderTitle = "Shared SAF Folder"
    override val meshNoFolderSelected = "No folder selected yet"
    override val meshChooseFolder = "Choose Folder"
    override val meshWifiOnlyLabel = "Sync only on Wi-Fi"
    override val meshSyncNow = "Sync Now"
    override val meshActivityLog = "Activity Log"
    override val meshShowLog = "Show"
    override val meshHideLog = "Hide"
    override val meshClearLog = "Clear"
    override val meshNoActivity = "No activity yet."
    override val meshPasteDialogTitle = "Paste Pairing Link"
    override val meshPasteDialogBody = "Copy the Pairing Link from Storage Network on the web (roxifile://pair?...) and paste it below."
    override val meshConnectButton = "Connect"

    override val lanDirectTitle = "Direct Encrypted LAN P2P"
    override val lanDirectBody = "Exchange files directly over Wi-Fi/LAN with zero central server payload relay."
    override val lanPlatformScopeNote = "Android supports Doze-safe WorkManager + scoped foreground transfers. iOS runs LAN P2P in foreground/charging windows only."
    override val lanStartReceive = "Receive over LAN"
    override val lanStopReceive = "Stop receiving"
    override val lanListeningAt = "Listening"
    override val lanCopyLink = "Copy LAN link"
    override val lanLinkCopied = "Direct LAN link copied"
    override val lanPeerLinkLabel = "Peer LAN link"
    override val lanPeerLinkHint = "roxifile://lan?addr=host:port&id=...&secret=..."
    override val lanScanQrButton = "Scan LAN QR"
    override val lanSendFileButton = "Send file over LAN"
    override val lanReceivedTitle = "Received inbox"
    override val lanReceivedEmpty = "No files received yet."
    override val lanImportToDrive = "Import"
    override val lanInvalidLink = "Invalid LAN link (expected roxifile://lan?addr=...&id=...&secret=...)"
    override val lanTransferSuccess = "Direct LAN transfer verified"

    override val settingsTitle = "Settings"
    override val settingsLanguageSection = "Language & Direction"
    override val settingsThemeSection = "Appearance"
    override val settingsThemeSystem = "System"
    override val settingsThemeLight = "Light"
    override val settingsThemeDark = "Dark"
    override val settingsCacheSection = "Offline Cache"
    override val settingsCacheUsed = "Used"
    override val settingsCachePinned = "Pinned"
    override val settingsCacheEntries = "Entries"
    override val settingsReconcileCache = "Reconcile Cache"
    override val settingsPowerSection = "Battery & Doze Policy"
    override val settingsWakeInterval = "Recommended wake interval"
    override val settingsServerLinkSection = "Optional RoxiFile Server (Mode B)"
    override val settingsStandaloneStatus = "Running standalone (Mode A)"
    override val settingsStandaloneHint = "Create a scoped, revocable token (rxk_…) under Settings → API Tokens on the web to connect optionally."
    override val settingsServerUrlLabel = "RoxiFile server URL (https://…)"
    override val settingsApiTokenLabel = "Personal API token (rxk_…)"
    override val settingsApiTokenHint = "Token is sealed in Android Keystore and never uploaded to SQLite."
    override val settingsConnectServer = "Verify & Connect"
    override val settingsRefreshSnapshot = "Refresh"
    override val settingsGrantedScopes = "Granted scopes"
    override val settingsDeniedScopes = "Not granted"
    override val settingsCloudSummary = "Cloud snapshot"
    override val settingsConnectedSuccess = "Connected to RoxiFile server (Mode B)"
    override val settingsDisconnectServer = "Disconnect to Standalone"
    override val settingsDisconnectSuccess = "Server link cleared. All local drives and files remain intact."
    override val settingsIdentityLabel = "Telegram session identity"
    override val settingsVersionLabel = "App version"

    override val billingSectionTitle = "Plan & Add-ons"
    override val billingTierLabel = "Current tier"
    override val billingMarketIran = "Iran (Toman)"
    override val billingMarketIntl = "International (USD)"
    override val billingChannelDirectApk = "Direct Signed APK"
    override val billingChannelGooglePlay = "Google Play"
    override val billingS3EdgeLabel = "S3 Edge storage"
    override val billingAiCreditsLabel = "AI credits"
    override val billingAllowedRailsLabel = "Allowed payment rails"
    override val billingRefreshAction = "Refresh Plan"
    override val billingZeroPrivacyNote = "Core local Telegram drives, on-device music player, ROXIF001 Vault, and LAN Mesh P2P stay free with zero privacy penalty."
    override val billingStandaloneNote = "Standalone Free mode — connect an optional server in Mode B to sync Plus/Pro, Workspaces, S3 Edge packs, or AI credits."
    override val billingAwaitingPspBadge = "Gateway pending setup"
    override val billingFreeLaunchBadge = "Free Launch Mode"
    override val billingFreeLaunchNote = "Free Launch Mode: all cloud & Pro features are currently unlocked."
    override val billingGatesEnforcedNote = "Plan limits apply to paid cloud features; local drives & privacy rights remain free."

    override val plgShareLinkOpened = "Shared link received"
    override val plgPlaylistOpened = "Opened shared playlist"
    override val wrappedActionLabel = "Wrapped"
    override val wrappedTitle = "Listening Wrapped"
    override val wrappedMonthly = "Monthly"
    override val wrappedYearly = "Yearly"
    override val wrappedShareTextAction = "Share summary"
    override val wrappedClose = "Close"
    override val wrappedExcludedNote = "ROXIF001 protected plays excluded"
    override val plgCuratorOpened = "Opened curator profile"
    override val musicVerifiedCuratorsTitle = "Verified Curators"
    override val musicCuratorVerifiedBadge = "Verified"
    override val musicCuratorSupportsFans = "Fan support open"

    override val shareSheetTitle = "Share Delivery"
    override val shareSheetSubtitle = "Choose the best delivery path without forcing central server payload relay."
    override val shareRecommendedBadge = "Recommended"
    override val sharePathChannelRef = "Channel Reference"
    override val sharePathMeshP2p = "Direct Mesh P2P"
    override val sharePathCloudBridge = "Cloud Share Bridge (Opt-In)"
    override val sharePathWebSession = "Connected Web Session"
    override val shareBandwidthZero = "0 server bytes"
    override val shareBandwidthSignaling = "Signaling only"
    override val shareBandwidthMetered = "Metered TTL"
    override val shareBandwidthProxy = "Standard proxy"
    override val shareE2eePreserved = "E2EE ciphertext preserved"
    override val shareOptInRequired = "Explicit opt-in required"
    override val shareCopyChannelUri = "Copy channel link"
    override val shareChannelPeerLabel = "Public channel (@peer)"
    override val shareChannelMsgIdLabel = "Message ID"
    override val shareSendViaLan = "Open Direct LAN P2P"
    override val shareOpenCloudHub = "Open Sharing Hub"
    override val shareRecipientOfflineToggle = "Recipient needs 24/7 offline access"
    override val shareRecipientHasAppToggle = "Recipient has RoxiFile app"
    override val shareChannelLinkCopied = "Channel reference link copied"
    override val shareChannelOpened = "Channel reference opened"
    override val shareChannelInvalid = "Invalid channel reference link"

    override val hubTitle = "Sharing & Workspaces"
    override val hubTabLinks = "Links"
    override val hubTabRequests = "Requests"
    override val hubTabWorkspaces = "Workspaces"
    override val hubTabGrants = "E2EE"
    override val hubNotConnectedTitle = "Mode B not connected"
    override val hubNotConnectedBody = "Connect your optional RoxiFile server in Settings using a scoped rxk_* token to manage links, file requests, workspaces, and E2EE grants."
    override val hubOutgoingTitle = "Outgoing Links"
    override val hubIncomingTitle = "Shared With Me"
    override val hubCreateLinkTitle = "Create Share Link"
    override val hubTargetFileIdLabel = "Server file ID"
    override val hubAudienceLabel = "Audience (public/private/recipient)"
    override val hubRecipientIdLabel = "Recipient user ID"
    override val hubCreateButton = "Create"
    override val hubRevokeButton = "Revoke"
    override val hubSaveToLibraryButton = "Save to Library"
    override val hubSavedCopiedLabel = "Saved copy name"
    override val hubRequestsEmpty = "No active file requests."
    override val hubRequestNameLabel = "Request title"
    override val hubMaxSubmissionsLabel = "Max submissions"
    override val hubWorkspacesEmpty = "No workspaces yet."
    override val hubWorkspaceNameLabel = "Workspace name"
    override val hubInviteEmailLabel = "Invite email"
    override val hubInviteTokenLabel = "Invitation token"
    override val hubInviteButton = "Invite"
    override val hubAcceptInviteButton = "Accept"
    override val hubCommentHint = "Write a workspace comment..."
    override val hubPostCommentButton = "Post"
    override val hubMarkReadButton = "Mark read"
    override val hubMembersLabel = "Members"
    override val hubCommentsLabel = "Comments"
    override val hubGrantsEmpty = "No E2EE encrypted grants."
    override val hubTrustedRecipientsLabel = "Trusted recipient devices"
    override val hubTokenCreatedLabel = "Created token (copy now)"

    override val musicTabDiscover = "Discover"
    override val musicCloudPlaylistsTitle = "Cloud & Collaborative Playlists"
    override val musicCloudPlaylistCreate = "Create Cloud Playlist"
    override val musicVisibilityLabel = "Visibility (private/shared/public)"
    override val musicCollaborativeLabel = "Collaborative"
    override val musicDiscoverSearchHint = "Search public playlists..."
    override val musicDiscoverEmpty = "No public playlists found."
    override val musicFollowAction = "Follow"
    override val musicUnfollowAction = "Following"
    override val musicLikeAction = "Like"
    override val musicUnlikeAction = "Liked"
    override val musicCopyAuthorizedBadge = "Copy OK"
    override val musicCollaboratorEmailHint = "Collaborator email"
    override val musicAddCollaborator = "Add collaborator"
    override val musicShareTrack = "Share"

    override val syncSectionTitle = "Cross-Device Sync"
    override val syncCatalogCursorLabel = "Catalog cursor"
    override val syncMirroredItemsLabel = "Mirrored entries"
    override val syncPlaybackRevLabel = "Playback rev"
    override val syncNowAction = "Sync Now"
    override val syncOpenSharingHub = "Sharing & Workspaces"
    override val syncDoneMessage = "Cross-device sync complete"
    override val syncConflictMessage = "Playback revision conflict — pulled latest server state"

    override val recOnDeviceTitle = "On-Device Mixes"
    override val recOnDeviceBadge = "0 server bytes"
    override val recPlayMixAction = "Play Mix"
    override val recTasteGraphTitle = "Music preferences"
    override val recTasteConsentOn = "Consent: ON"
    override val recTasteConsentOff = "Consent: OFF"
    override val recTasteUnknown = "Unavailable"
    override val recConsentRequired = "Enable music taste insights in the web Consent Center first."
    override val recNoSignals = "Play tracks with artist metadata or genre tags before syncing."
    override val recTasteDisclosure = "Enable music taste insights in the web Consent Center. Sync sends artist and genre fingerprints, play counts and completion rates to this server for recommendations. Audio, protected tracks and Telegram IDs stay private. Withdraw to clear personal signals."
    override val recSyncTasteAction = "Sync Taste"
    override val recWithdrawTasteAction = "Withdraw"
    override val recCuratedTitle = "Curated Public Playlists"
    override val recCuratorPrefix = "Curator"
    override val recMatchScorePrefix = "Match"
    override val recTasteSyncedMsg = "Music preferences synced"
    override val recTasteWithdrawnMsg = "Taste consent withdrawn and personal signals cleared"
    override val recNoLocalMixesHint = "Add or play non-protected audio tracks to build private on-device mixes."

    override val msgImported = "File imported and verified in local cache"
    override val msgSafIndexed = "SAF folder indexed"
    override val msgDriveAdded = "Drive added"
    override val msgDriveDeleted = "Drive and keystore entry removed"
    override val msgReconciled = "Cache reconciled"
    override val msgPinnedOffline = "Pinned for offline access"
    override val msgUnpinnedOffline = "Unpinned from offline cache"
    override val msgAudioNotCached = "Audio file is not cached locally yet"
    override val msgMissingFields = "Enter required fields first"
    override val msgInvalidQr = "QR code is not a valid RoxiFile pairing link (roxifile://pair?...)"
    override val msgInvalidPairingLink = "Link must match roxifile://pair?server=http(s)://...&code=rxp_..."
}

object FaStrings : AppStrings {
    override val appName = "RoxiFile"
    override val standaloneBadge = "حالت مستقل"
    override val connectedBadge = "متصل به سرور"
    override val languageToggleLabel = "EN"

    override val navFiles = "فایل‌ها"
    override val navMusic = "موسیقی"
    override val navGallery = "گالری"
    override val navDrives = "درایوها"
    override val navSettings = "تنظیمات"

    override val onboardingTitle = "ابر شخصی شما، مستقیم روی گوشی"
    override val onboardingSubtitle = "از RoxiFile کاملاً مستقل و بدون نیاز به حساب وب استفاده کنید. تنها در صورت نیاز به اشتراک‌گذاری یا فضاهای کاری به سرور متصل شوید."
    override val onboardingCardNoAccountTitle = "فضای کاری محلی بدون نیاز به ثبت‌نام"
    override val onboardingCardNoAccountBody = "پوشه‌های محلی، رسانه، پلی‌لیست‌ها و درایوهای مستقیم تلگرام را بدون وابستگی به سرور مرکزی مدیریت کنید."
    override val onboardingCardKeystoreTitle = "هویت مستقل دستگاه (RoxiFile Mobile)"
    override val onboardingCardKeystoreBody = "اعتبارنامه‌ها داخل Android Keystore با غیرفعال بودن بکاپ ابری مهروموم می‌شوند و هرگز با نسخهٔ وب مشترک نیستند (جلوگیری از AUTH_KEY_DUPLICATED)."
    override val onboardingCardVaultTitle = "خزانهٔ سازگار با ROXIF001"
    override val onboardingCardVaultBody = "رمزنگاری بومی Rust سازگار با خزانهٔ وب و کیت بازیابی؛ فایل‌های محافظت‌شده از جستجوی متنی خارج می‌مانند."
    override val onboardingAddTelegramDrive = "افزودن درایو مستقیم تلگرام"
    override val onboardingCreateLocalWorkspace = "ساخت فضای کاری محلی"
    override val onboardingContinueStandalone = "ادامه در حالت مستقل"

    override val filesTitle = "فایل‌ها"
    override val filesSearchHint = "جستجو در فایل‌های استاندارد، هنرمند، برچسب…"
    override val filesSearchPrivacyNote = "فایل‌های محافظت‌شدهٔ ROXIF001 در جستجوی متنی نمایش داده نمی‌شوند."
    override val filesRootBreadcrumb = "ریشه"
    override val filesTrashToggle = "سطل زباله"
    override val filesImportAction = "وارد کردن"
    override val filesNewFolderAction = "پوشه جدید"
    override val filesScanSafAction = "اسکن SAF"
    override val filesNoDrivesTitle = "هنوز درایوی ثبت نشده است"
    override val filesNoDrivesBody = "برای شروع آفلاین، یک پوشه محلی یا درایو مستقیم تلگرام اضافه کنید."
    override val filesEmptyFolderTitle = "این پوشه خالی است"
    override val filesEmptyFolderBody = "فایلی را از دستگاه وارد کنید یا زیرپوشه جدید بسازید."
    override val filesEmptySearchTitle = "مورد استانداردی پیدا نشد"
    override val filesEmptyTrashTitle = "سطل زباله خالی است"
    override val badgeProtected = "محافظت‌شده (E2EE)"
    override val badgeStandard = "استاندارد"
    override val actionRename = "تغییر نام"
    override val actionTags = "ویرایش برچسب‌ها"
    override val actionFavorite = "علاقه‌مندی"
    override val actionUnfavorite = "حذف از علاقه‌مندی"
    override val actionPinOffline = "سنجاق آفلاین"
    override val actionUnpinOffline = "برداشتن سنجاق"
    override val actionPlayAudio = "پخش"
    override val actionMoveToTrash = "انتقال به سطل زباله"
    override val actionRestore = "بازگردانی"
    override val actionDeletePermanently = "حذف دائمی"
    override val actionDeleteFolder = "حذف پوشه"
    override val actionCancel = "انصراف"
    override val actionSave = "ذخیره"
    override val actionCreate = "ساخت"
    override val actionAdd = "افزودن"
    override val actionDelete = "حذف"
    override val actionClose = "بستن"
    override val dialogNewFolderTitle = "پوشه جدید"
    override val dialogFolderNameLabel = "نام پوشه"
    override val dialogRenameTitle = "تغییر نام فایل"
    override val dialogTagsTitle = "ویرایش برچسب‌ها"
    override val dialogTagsHint = "برچسب‌های جداشده با کاما"
    override val dialogConfirmDeleteTitle = "حذف دائمی؟"
    override val dialogConfirmDeleteBody = "این عمل رکورد کاتالوگ و نسخهٔ کش محلی را حذف می‌کند."
    override val itemInspectorDetails = "جزئیات"
    override val itemInspectorSha = "SHA-256"
    override val itemInspectorDrive = "درایو"
    override val itemInspectorSize = "حجم"
    override val itemInspectorMime = "نوع MIME"

    override val musicTitle = "موسیقی"
    override val musicTabTracks = "آهنگ‌ها"
    override val musicTabPlaylists = "پلی‌لیست‌ها"
    override val musicTabQueue = "صف پخش"
    override val musicEmptyTitle = "هنوز آهنگی اضافه نشده"
    override val musicEmptyBody = "فایل‌های صوتی را از بخش فایل‌ها وارد کنید یا یک پوشهٔ موسیقی را همگام کنید."
    override val musicPlaylistsLabel = "پلی‌لیست‌ها"
    override val musicPlaylistsEmpty = "هنوز پلی‌لیستی ندارید. برای دسته‌بندی آفلاین یکی بسازید."
    override val musicQueueEmpty = "صف پخش خالی است."
    override val musicSyncFolderAction = "همگام‌سازی پوشه"
    override val musicCreatePlaylistAction = "پلی‌لیست جدید"
    override val musicPlaylistNameLabel = "نام پلی‌لیست"
    override val musicPlaylistDescLabel = "توضیحات (اختیاری)"
    override val musicPlayPlaylist = "پخش"
    override val musicPinPlaylistOffline = "سنجاق آفلاین"
    override val musicAddToQueue = "افزودن به صف"
    override val musicAddToPlaylist = "افزودن به پلی‌لیست"
    override val musicClearQueue = "پاک کردن صف"
    override val musicSaveQueueAsPlaylist = "ذخیره به‌عنوان پلی‌لیست"
    override val musicCrossfadeLabel = "کراس‌فید"
    override val musicEqualizerLabel = "اکولایزر ۵ بانده"
    override val musicEqUnsupported = "اکولایزر سخت‌افزاری روی این دستگاه در دسترس نیست."
    override val musicSpeedLabel = "سرعت"
    override val musicShuffleLabel = "پخش تصادفی"
    override val musicRepeatLabel = "تکرار"
    override val musicPlaysSuffix = "پخش"
    override val musicCachedBadge = "آفلاین"
    override val musicRatingLabel = "امتیاز"
    override val musicEqFlat = "یکسان"
    override val musicEqBassBoost = "بیس"
    override val musicEqVocal = "وکال"
    override val musicEqAcoustic = "آکوستیک"
    override val musicEqLateNight = "شبانه"
    override val galleryTitle = "گالری"
    override val galleryFilterAll = "همه"
    override val galleryFilterPhotos = "عکس‌ها"
    override val galleryFilterVideos = "ویدیوها"
    override val galleryFilterProtected = "محافظت‌شده"
    override val galleryEmptyTitle = "هنوز عکس یا ویدیویی نیست"
    override val galleryEmptyBody = "تصاویر را از بخش فایل‌ها وارد کنید یا بکاپ خودکار دوربین را فعال کنید."
    override val galleryBackupTitle = "بکاپ خودکار دوربین"
    override val galleryBackupEnabled = "فعال‌سازی بکاپ پس‌زمینه (اختیاری)"
    override val galleryBackupPickFolder = "انتخاب پوشهٔ دوربین"
    override val galleryBackupWifiOnly = "فقط روی Wi-Fi"
    override val galleryBackupChargingOnly = "فقط هنگام شارژ"
    override val galleryBackupIncludeVideos = "شامل ویدیوها"
    override val galleryBackupMinBattery = "حداقل باتری"
    override val galleryBackupRunNow = "بکاپ اکنون"
    override val galleryBackupNoFolder = "پوشهٔ دوربین انتخاب نشده"
    override val galleryBackupOffHint = "به‌صورت پیش‌فرض خاموش است و فقط با قوانین Wi-Fi و باتری شما اجرا می‌شود."
    override val galleryProtectedPreviewBlocked = "رمزنگاری‌شده (برای مشاهده خزانه را باز کنید)"
    override val miniPlayerPlaying = "در حال پخش"
    override val miniPlayerPaused = "متوقف"

    override val vaultTitle = "خزانهٔ ROXIF001"
    override val vaultActionOpen = "خزانه"
    override val vaultWarningTitle = "هشدار از دست رفتن دائمی"
    override val vaultWarningBody = "در صورت گم کردن همزمان رمز خزانه و کیت بازیابی roxifile-recovery-v1، فایل‌های رمزنگاری‌شده توسط هیچ‌کس قابل بازیابی نیستند."
    override val vaultCreateTitle = "ساخت خزانهٔ محلی"
    override val vaultPasswordLabel = "رمز خزانه (حداقل ۱۲ نویسه)"
    override val vaultConfirmPasswordLabel = "تکرار رمز"
    override val vaultPasswordMismatch = "رمزها مطابقت ندارند"
    override val vaultPasswordTooShort = "حداقل ۱۲ نویسه وارد کنید"
    override val vaultCreateButton = "ساخت خزانه"
    override val vaultRecoveryKitTitle = "ذخیرهٔ کیت بازیابی"
    override val vaultRecoveryKitHint = "پیش از بستن، این فایل roxifile-recovery-v1 را در جای امن آفلاین ذخیره کنید."
    override val vaultSaveRecoveryKit = "ذخیره .json"
    override val vaultCopyRecoveryKit = "کپی JSON"
    override val vaultUnlockTitle = "باز کردن خزانه"
    override val vaultUnlockWithPassword = "رمز عبور"
    override val vaultUnlockWithRecovery = "کیت بازیابی"
    override val vaultRecoveryJsonLabel = "چسباندن JSON کیت roxifile-recovery-v1"
    override val vaultUnlockButton = "باز کردن"
    override val vaultUnlockedBadge = "باز است"
    override val vaultLockButton = "قفل کردن"
    override val vaultEncryptFileButton = "رمزنگاری فایل"
    override val vaultDecryptExportButton = "رمزگشایی و خروجی"
    override val vaultExportRecoveryButton = "خروجی کیت بازیابی"
    override val vaultChangePasswordButton = "تغییر رمز"
    override val vaultNewPasswordLabel = "رمز جدید (حداقل ۱۲ نویسه)"
    override val vaultEmptyProtected = "هنوز فایل رمزنگاری‌شده‌ای در این درایو نیست."
    override val vaultFileEncrypted = "فایل رمزنگاری و در کش محلی ذخیره شد"
    override val vaultFileDecrypted = "فایل رمزگشایی و ذخیره شد"
    override val vaultPasswordChanged = "رمز خزانه به‌روزرسانی شد"
    override val vaultUnlockFailed = "رمز عبور یا کیت بازیابی نامعتبر است"
    override val vaultRecoveryCopied = "کیت بازیابی در کلیپ‌بورد کپی شد"

    override val drivesTabDirect = "درایوهای مستقیم"
    override val drivesTabMesh = "Mesh همتا‌به‌همتا"
    override val drivesDisclosureTitle = "شفافیت محلی و ایزوله‌سازی نشست"
    override val drivesDisclosureBody = "درایوها فقط روی این گوشی و زیر Android Keystore (allowBackup=false) با شناسهٔ «RoxiFile Mobile» نگهداری می‌شوند و با نسخهٔ وب مشترک نیستند."
    override val drivesAddButton = "افزودن درایو"
    override val drivesEmptyTitle = "هیچ درایو محلی یا تلگرامی ثبت نشده"
    override val drivesEmptyBody = "با کمترین سطح دسترسی شروع کنید: پوشه محلی، کانال خصوصی، توکن ربات یا حساب شخصی MTProto."
    override val driveKindLocalFolder = "پوشه محلی (SAF)"
    override val driveKindPrivateChannel = "درایو کانال خصوصی"
    override val driveKindBotToken = "توکن ربات شخصی"
    override val driveKindPersonalAccount = "حساب شخصی (MTProto)"
    override val driveKindMeshPeer = "همتای Mesh"
    override val driveKindLocalFolderDesc = "کمترین دسترسی · محدود به پوشه‌هایی که خودتان انتخاب می‌کنید."
    override val driveKindPrivateChannelDesc = "محدود به شناسهٔ یک کانال خصوصی تلگرام."
    override val driveKindBotTokenDesc = "توکن ربات محدود و مهروموم‌شده در Android Keystore."
    override val driveKindPersonalAccountDesc = "نشست مستقیم grammers-client روی دستگاه (هرگز به وب ارسال نمی‌شود)."
    override val driveEnabledLabel = "فعال"
    override val driveDisabledLabel = "متوقف"
    override val driveKeystorePrefix = "کلید Keystore"
    override val driveProxyPrefix = "پروکسی"
    override val driveProxyNone = "مستقیم / VPN سیستم"
    override val driveSecretSavedBadge = "مهروموم در Keystore"
    override val addDriveDialogTitle = "افزودن درایو مستقیم"
    override val addDriveLabelField = "نام نمایشی درایو"
    override val addDriveChannelPeerField = "شناسهٔ کانال / همتای تلگرام"
    override val addDriveBotTokenField = "توکن ربات (ذخیره در Android Keystore)"
    override val addDriveProxyField = "آدرس پروکسی اختیاری"
    override val addDriveProxyHint = "socks5://, socks5h://, or http://host:port"
    override val addDriveValidateProxy = "بررسی"
    override val addDriveProxyValid = "پروکسی معتبر است"
    override val addDriveProxyInvalid = "آدرس پروکسی نامعتبر است"
    override val addDriveMtprotoNotice = "احراز هویت زندهٔ MTProto روی دستگاه از طریق موتور Rust grammers-client پس از وارد کردن مشخصات API و ورود تعاملی با شماره یا QR انجام می‌شود."
    override val addDriveSessionIdentityLabel = "هویت نشست"
    override val deleteDriveTitle = "حذف درایو؟"
    override val deleteDriveBody = "رکوردهای محلی این درایو و کلید مهروموم‌شدهٔ آن در Android Keystore حذف می‌شوند."

    override val meshHeaderTitle = "عامل ذخیره‌سازی Mesh همتا‌به‌همتا"
    override val meshHeaderSubtitle = "انتقال مستقیم LAN/Wi-Fi بدون عبور فایل‌ها از سرور مرکزی."
    override val meshConnectedAs = "متصل با نام"
    override val meshStatusReady = "آماده"
    override val meshStatusConnected = "متصل"
    override val meshScanQr = "اسکن QR"
    override val meshPasteLink = "چسباندن لینک"
    override val meshManualSetup = "دستی"
    override val meshSwitchServer = "تغییر سرور"
    override val meshServerUrlLabel = "آدرس سرور"
    override val meshPairingCodeLabel = "کد جفت‌سازی (rxp_…)"
    override val meshDeviceNameLabel = "نام دستگاه"
    override val meshTestButton = "تست"
    override val meshPairButton = "جفت‌سازی دستگاه"
    override val meshSharedFolderTitle = "پوشهٔ اشتراکی SAF"
    override val meshNoFolderSelected = "هنوز پوشه‌ای انتخاب نشده"
    override val meshChooseFolder = "انتخاب پوشه"
    override val meshWifiOnlyLabel = "همگام‌سازی فقط روی Wi-Fi"
    override val meshSyncNow = "همگام‌سازی اکنون"
    override val meshActivityLog = "گزارش فعالیت"
    override val meshShowLog = "نمایش"
    override val meshHideLog = "پنهان"
    override val meshClearLog = "پاک‌سازی"
    override val meshNoActivity = "هنوز فعالیتی ثبت نشده است."
    override val meshPasteDialogTitle = "چسباندن لینک جفت‌سازی"
    override val meshPasteDialogBody = "لینک جفت‌سازی را از بخش Storage Network در وب کپی کرده و اینجا وارد کنید."
    override val meshConnectButton = "اتصال"

    override val lanDirectTitle = "انتقال مستقیم رمزنگاری‌شدهٔ LAN همتا‌به‌همتا"
    override val lanDirectBody = "تبادل مستقیم فایل روی Wi-Fi/LAN بدون عبور داده از سرور مرکزی."
    override val lanPlatformScopeNote = "اندروید از WorkManager و سرویس پیش‌زمینهٔ محدود پشتیبانی می‌کند. در iOS انتقال LAN فقط در پیش‌زمینه یا هنگام شارژ انجام می‌شود."
    override val lanStartReceive = "دریافت روی LAN"
    override val lanStopReceive = "توقف دریافت"
    override val lanListeningAt = "در حال شنود"
    override val lanCopyLink = "کپی لینک LAN"
    override val lanLinkCopied = "لینک مستقیم LAN کپی شد"
    override val lanPeerLinkLabel = "لینک LAN مقصد"
    override val lanPeerLinkHint = "roxifile://lan?addr=host:port&id=...&secret=..."
    override val lanScanQrButton = "اسکن QR شبکه"
    override val lanSendFileButton = "ارسال فایل روی LAN"
    override val lanReceivedTitle = "فایل‌های دریافت‌شده"
    override val lanReceivedEmpty = "هنوز فایلی دریافت نشده است."
    override val lanImportToDrive = "وارد کردن"
    override val lanInvalidLink = "لینک LAN نامعتبر است (قالب صحیح: roxifile://lan?addr=...&id=...&secret=...)"
    override val lanTransferSuccess = "انتقال مستقیم LAN تأیید شد"

    override val settingsTitle = "تنظیمات"
    override val settingsLanguageSection = "زبان و جهت نمایش"
    override val settingsThemeSection = "پوسته"
    override val settingsThemeSystem = "سیستم"
    override val settingsThemeLight = "روشن"
    override val settingsThemeDark = "تاریک"
    override val settingsCacheSection = "کش آفلاین"
    override val settingsCacheUsed = "مصرف‌شده"
    override val settingsCachePinned = "سنجاق‌شده"
    override val settingsCacheEntries = "تعداد موارد"
    override val settingsReconcileCache = "بازبینی و پاک‌سازی کش"
    override val settingsPowerSection = "سیاست باتری و Doze"
    override val settingsWakeInterval = "بازهٔ پیشنهادی بیداری"
    override val settingsServerLinkSection = "اتصال اختیاری به سرور RoxiFile (حالت B)"
    override val settingsStandaloneStatus = "در حال اجرا به‌صورت مستقل (حالت A)"
    override val settingsStandaloneHint = "برای اتصال اختیاری، یک توکن محدود و قابل‌لغو (rxk_…) از بخش Settings → API Tokens وب بسازید."
    override val settingsServerUrlLabel = "آدرس سرور RoxiFile (https://…)"
    override val settingsApiTokenLabel = "توکن شخصی API (rxk_…)"
    override val settingsApiTokenHint = "توکن در Android Keystore مهروموم می‌شود و در SQLite ذخیره نمی‌شود."
    override val settingsConnectServer = "بررسی و اتصال"
    override val settingsRefreshSnapshot = "به‌روزرسانی"
    override val settingsGrantedScopes = "دسترسی‌های تأییدشده"
    override val settingsDeniedScopes = "بدون دسترسی"
    override val settingsCloudSummary = "نمای ابری"
    override val settingsConnectedSuccess = "اتصال به سرور RoxiFile (حالت B) برقرار شد"
    override val settingsDisconnectServer = "قطع اتصال و بازگشت به حالت مستقل"
    override val settingsDisconnectSuccess = "اتصال سرور قطع شد. تمام درایوها و فایل‌های محلی دست‌نخورده باقی ماندند."
    override val settingsIdentityLabel = "هویت نشست تلگرام"
    override val settingsVersionLabel = "نسخهٔ اپلیکیشن"

    override val billingSectionTitle = "پلن و افزونه‌ها"
    override val billingTierLabel = "سطح فعلی"
    override val billingMarketIran = "ایران (تومان)"
    override val billingMarketIntl = "بین‌المللی (دلار)"
    override val billingChannelDirectApk = "APK مستقیم امضاشده"
    override val billingChannelGooglePlay = "گوگل پلی"
    override val billingS3EdgeLabel = "فضای S3 Edge"
    override val billingAiCreditsLabel = "اعتبار هوش مصنوعی"
    override val billingAllowedRailsLabel = "روش‌های پرداخت مجاز"
    override val billingRefreshAction = "بروزرسانی پلن"
    override val billingZeroPrivacyNote = "درایوهای محلی تلگرام، پخش‌کننده موسیقی، خزانه ROXIF001 و انتقال LAN Mesh بدون هیچ جریمهٔ حریم خصوصی رایگان می‌مانند."
    override val billingStandaloneNote = "حالت مستقل رایگان — برای همگام‌سازی Plus/Pro، فضاهای کاری، بسته‌های S3 Edge یا اعتبار هوش مصنوعی می‌توانید به سرور متصل شوید."
    override val billingAwaitingPspBadge = "در انتظار تنظیم درگاه"
    override val billingFreeLaunchBadge = "حالت انتشار رایگان"
    override val billingFreeLaunchNote = "حالت انتشار رایگان: در حال حاضر همهٔ امکانات ابری و حرفه‌ای رایگان و فعال هستند."
    override val billingGatesEnforcedNote = "محدودیت پلن روی امکانات ابری اعمال می‌شود؛ درایوهای محلی و حقوق حریم خصوصی رایگان می‌مانند."

    override val plgShareLinkOpened = "لینک اشتراکی دریافت شد"
    override val plgPlaylistOpened = "پلی‌لیست اشتراکی باز شد"
    override val wrappedActionLabel = "مرور شنیداری"
    override val wrappedTitle = "کارت مرور شنیداری"
    override val wrappedMonthly = "ماهانه"
    override val wrappedYearly = "سالانه"
    override val wrappedShareTextAction = "اشتراک‌گذاری خلاصه"
    override val wrappedClose = "بستن"
    override val wrappedExcludedNote = "پخش‌های محافظت‌شده ROXIF001 حذف شدند"
    override val plgCuratorOpened = "پروفایل کیوریتور باز شد"
    override val musicVerifiedCuratorsTitle = "کیوریتورهای تأییدشده"
    override val musicCuratorVerifiedBadge = "تأییدشده"
    override val musicCuratorSupportsFans = "حمایت فعال"

    override val shareSheetTitle = "ارسال و اشتراک‌گذاری"
    override val shareSheetSubtitle = "بهترین مسیر انتقال را بدون تحمیل مصرف پهنای باند سرور انتخاب کنید."
    override val shareRecommendedBadge = "پیشنهادی"
    override val sharePathChannelRef = "ارجاع مستقیم کانال"
    override val sharePathMeshP2p = "انتقال مستقیم Mesh P2P"
    override val sharePathCloudBridge = "پل ابری همیشه‌فعال (اختیاری)"
    override val sharePathWebSession = "نشست وب متصل"
    override val shareBandwidthZero = "۰ بایت سرور"
    override val shareBandwidthSignaling = "فقط سیگنالینگ"
    override val shareBandwidthMetered = "مصرف‌محور با TTL"
    override val shareBandwidthProxy = "پروکسی استاندارد"
    override val shareE2eePreserved = "رمزنگاری سرتاسری E2EE حفظ می‌شود"
    override val shareOptInRequired = "نیازمند تأیید صریح کاربر"
    override val shareCopyChannelUri = "کپی لینک کانال"
    override val shareChannelPeerLabel = "کانال عمومی (@peer)"
    override val shareChannelMsgIdLabel = "شناسهٔ پیام"
    override val shareSendViaLan = "ارسال مستقیم LAN P2P"
    override val shareOpenCloudHub = "مرکز اشتراک‌گذاری"
    override val shareRecipientOfflineToggle = "گیرنده نیاز به دسترسی ۲۴/۷ آفلاین دارد"
    override val shareRecipientHasAppToggle = "گیرنده اپ RoxiFile دارد"
    override val shareChannelLinkCopied = "لینک ارجاع کانال کپی شد"
    override val shareChannelOpened = "ارجاع کانال باز شد"
    override val shareChannelInvalid = "لینک ارجاع کانال نامعتبر است"

    override val hubTitle = "اشتراک‌گذاری و فضاهای کاری"
    override val hubTabLinks = "لینک‌ها"
    override val hubTabRequests = "درخواست‌ها"
    override val hubTabWorkspaces = "فضاهای کاری"
    override val hubTabGrants = "E2EE"
    override val hubNotConnectedTitle = "حالت B متصل نیست"
    override val hubNotConnectedBody = "برای مدیریت لینک‌ها، درخواست فایل، فضاهای کاری و مجوزهای E2EE، در تنظیمات با توکن محدود rxk_* به سرور RoxiFile متصل شوید."
    override val hubOutgoingTitle = "لینک‌های خروجی"
    override val hubIncomingTitle = "اشتراک‌های دریافتی"
    override val hubCreateLinkTitle = "ایجاد لینک اشتراک"
    override val hubTargetFileIdLabel = "شناسهٔ فایل سرور"
    override val hubAudienceLabel = "مخاطب (public/private/recipient)"
    override val hubRecipientIdLabel = "شناسهٔ کاربر گیرنده"
    override val hubCreateButton = "ایجاد"
    override val hubRevokeButton = "لغو"
    override val hubSaveToLibraryButton = "ذخیره در کتابخانه"
    override val hubSavedCopiedLabel = "نام نسخهٔ ذخیره‌شده"
    override val hubRequestsEmpty = "هیچ درخواست فایلی فعال نیست."
    override val hubRequestNameLabel = "عنوان درخواست"
    override val hubMaxSubmissionsLabel = "سقف ارسال"
    override val hubWorkspacesEmpty = "هنوز فضای کاری وجود ندارد."
    override val hubWorkspaceNameLabel = "نام فضای کاری"
    override val hubInviteEmailLabel = "ایمیل دعوت‌شونده"
    override val hubInviteTokenLabel = "توکن دعوت‌نامه"
    override val hubInviteButton = "دعوت"
    override val hubAcceptInviteButton = "پذیرش"
    override val hubCommentHint = "یادداشت یا نظر خود را بنویسید..."
    override val hubPostCommentButton = "ارسال"
    override val hubMarkReadButton = "علامت خوانده‌شده"
    override val hubMembersLabel = "اعضا"
    override val hubCommentsLabel = "نظرات"
    override val hubGrantsEmpty = "هیچ مجوز رمزنگاری‌شدهٔ E2EE نیست."
    override val hubTrustedRecipientsLabel = "دستگاه‌های گیرندهٔ مورد اعتماد"
    override val hubTokenCreatedLabel = "توکن ساخته‌شده (الان کپی کنید)"

    override val musicTabDiscover = "کشف"
    override val musicCloudPlaylistsTitle = "پلی‌لیست‌های ابری و مشارکتی"
    override val musicCloudPlaylistCreate = "ایجاد پلی‌لیست ابری"
    override val musicVisibilityLabel = "نمایش (private/shared/public)"
    override val musicCollaborativeLabel = "مشارکتی"
    override val musicDiscoverSearchHint = "جستجوی پلی‌لیست‌های عمومی..."
    override val musicDiscoverEmpty = "پلی‌لیست عمومی یافت نشد."
    override val musicFollowAction = "دنبال کردن"
    override val musicUnfollowAction = "دنبال‌شده"
    override val musicLikeAction = "پسندیدن"
    override val musicUnlikeAction = "پسندیده"
    override val musicCopyAuthorizedBadge = "مجاز به کپی"
    override val musicCollaboratorEmailHint = "ایمیل همکار"
    override val musicAddCollaborator = "افزودن همکار"
    override val musicShareTrack = "اشتراک"

    override val syncSectionTitle = "همگام‌سازی بین دستگاه‌ها"
    override val syncCatalogCursorLabel = "نشانگر کاتالوگ"
    override val syncMirroredItemsLabel = "اقلام آینه‌شده"
    override val syncPlaybackRevLabel = "نسخهٔ پخش"
    override val syncNowAction = "همگام‌سازی"
    override val syncOpenSharingHub = "اشتراک و فضاهای کاری"
    override val syncDoneMessage = "همگام‌سازی بین دستگاه‌ها کامل شد"
    override val syncConflictMessage = "تعارض نسخهٔ پخش — آخرین وضعیت سرور دریافت شد"

    override val recOnDeviceTitle = "میکس‌های محلی روی دستگاه"
    override val recOnDeviceBadge = "۰ بایت سرور"
    override val recPlayMixAction = "پخش میکس"
    override val recTasteGraphTitle = "سلیقهٔ موسیقی"
    override val recTasteConsentOn = "رضایت: فعال"
    override val recTasteConsentOff = "رضایت: غیرفعال"
    override val recTasteUnknown = "نامشخص"
    override val recConsentRequired = "ابتدا در مرکز رضایت نسخهٔ وب، اشتراک‌گذاری سلیقهٔ موسیقی را فعال کنید."
    override val recNoSignals = "برای همگام‌سازی، آهنگ‌هایی با نام هنرمند یا برچسب سبک پخش کنید."
    override val recTasteDisclosure = "در مرکز رضایت نسخهٔ وب، اشتراک‌گذاری سلیقه را فعال کنید. با همگام‌سازی، اثرانگشت هنرمند و سبک، تعداد پخش و درصد تکمیل برای پیشنهاد موسیقی به سرور می‌رود. صدا، آثار محافظت‌شده و شناسهٔ تلگرام ارسال نمی‌شوند. لغو رضایت اطلاعات شخصی سلیقه را پاک می‌کند."
    override val recSyncTasteAction = "همگام‌سازی سلیقه"
    override val recWithdrawTasteAction = "لغو رضایت"
    override val recCuratedTitle = "پلی‌لیست‌های عمومی برگزیده"
    override val recCuratorPrefix = "کیوریتور"
    override val recMatchScorePrefix = "تطبیق"
    override val recTasteSyncedMsg = "سلیقهٔ موسیقی همگام شد"
    override val recTasteWithdrawnMsg = "رضایت لغو شد و سیگنال‌های شخصی پاک گردیدند"
    override val recNoLocalMixesHint = "برای ساخت میکس‌های خصوصی روی دستگاه، چند قطعهٔ صوتی عادی اضافه یا پخش کنید."

    override val msgImported = "فایل وارد و در کش محلی تأیید شد"
    override val msgSafIndexed = "پوشهٔ SAF فهرست شد"
    override val msgDriveAdded = "درایو اضافه شد"
    override val msgDriveDeleted = "درایو و کلید Keystore حذف شدند"
    override val msgReconciled = "کش بازبینی شد"
    override val msgPinnedOffline = "برای دسترسی آفلاین سنجاق شد"
    override val msgUnpinnedOffline = "از حالت سنجاق خارج شد"
    override val msgAudioNotCached = "فایل صوتی هنوز در کش محلی موجود نیست"
    override val msgMissingFields = "ابتدا فیلدهای الزامی را وارد کنید"
    override val msgInvalidQr = "کد QR لینک معتبر جفت‌سازی RoxiFile نیست"
    override val msgInvalidPairingLink = "قالب لینک باید roxifile://pair?server=http(s)://...&code=rxp_... باشد"
}

fun stringsFor(language: AppLanguage): AppStrings =
    when (language) {
        AppLanguage.EN -> EnStrings
        AppLanguage.FA -> FaStrings
    }

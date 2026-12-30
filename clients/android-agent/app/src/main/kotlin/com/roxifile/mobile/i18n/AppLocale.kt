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
    val musicEmptyTitle: String
    val musicEmptyBody: String
    val musicPlaylistsLabel: String
    val musicFoundationNotice: String
    val galleryTitle: String
    val galleryEmptyTitle: String
    val galleryEmptyBody: String
    val galleryFoundationNotice: String
    val miniPlayerPlaying: String
    val miniPlayerPaused: String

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
    val settingsDisconnectServer: String
    val settingsDisconnectSuccess: String
    val settingsIdentityLabel: String
    val settingsVersionLabel: String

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
    override val musicEmptyTitle = "No audio tracks yet"
    override val musicEmptyBody = "Import audio files in the Files tab to build your offline library."
    override val musicPlaylistsLabel = "Playlists"
    override val musicFoundationNotice = "Media3 playback ready. Background lock-screen controls, crossfade, EQ, and channel sync arrive in M2-B (ROXI-MOBILE.07)."
    override val galleryTitle = "Gallery"
    override val galleryEmptyTitle = "No photos or videos yet"
    override val galleryEmptyBody = "Import images or videos in Files, or scan a SAF folder."
    override val galleryFoundationNotice = "Automatic camera backup and on-device ROXIF001 Vault UX arrive in M2-B (ROXI-MOBILE.08)."
    override val miniPlayerPlaying = "Playing"
    override val miniPlayerPaused = "Paused"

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
    override val settingsStandaloneHint = "No RoxiFile server account is linked. Local drives and Vault work fully offline."
    override val settingsDisconnectServer = "Disconnect to Standalone"
    override val settingsDisconnectSuccess = "Server link cleared. All local drives and files remain intact."
    override val settingsIdentityLabel = "Telegram session identity"
    override val settingsVersionLabel = "App version"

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
    override val musicEmptyTitle = "هنوز آهنگی اضافه نشده"
    override val musicEmptyBody = "برای ساخت کتابخانهٔ آفلاین، فایل‌های صوتی را از بخش فایل‌ها وارد کنید."
    override val musicPlaylistsLabel = "پلی‌لیست‌ها"
    override val musicFoundationNotice = "هستهٔ پخش Media3 آماده است. کنترل‌های قفل صفحه، کراس‌فید، اکولایزر و همگام‌سازی کانال در M2-B (ROXI-MOBILE.07) اضافه می‌شوند."
    override val galleryTitle = "گالری"
    override val galleryEmptyTitle = "هنوز عکس یا ویدیویی نیست"
    override val galleryEmptyBody = "تصاویر یا ویدیوها را در بخش فایل‌ها وارد کنید یا یک پوشهٔ SAF را اسکن کنید."
    override val galleryFoundationNotice = "بکاپ خودکار دوربین و رابط خزانهٔ ROXIF001 در M2-B (ROXI-MOBILE.08) اضافه می‌شوند."
    override val miniPlayerPlaying = "در حال پخش"
    override val miniPlayerPaused = "متوقف"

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
    override val settingsStandaloneHint = "هیچ حساب سروری متصل نیست. درایوهای محلی و خزانه کاملاً آفلاین کار می‌کنند."
    override val settingsDisconnectServer = "قطع اتصال و بازگشت به حالت مستقل"
    override val settingsDisconnectSuccess = "اتصال سرور قطع شد. تمام درایوها و فایل‌های محلی دست‌نخورده باقی ماندند."
    override val settingsIdentityLabel = "هویت نشست تلگرام"
    override val settingsVersionLabel = "نسخهٔ اپلیکیشن"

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

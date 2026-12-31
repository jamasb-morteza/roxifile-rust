package com.roxifile.mobile.server

data class ShareLinkSummary(
    val id: String,
    val targetKind: String,
    val targetId: String,
    val audience: String,
    val recipientUserId: String?,
    val hasPassword: Boolean,
    val allowDownload: Boolean,
    val maxDownloads: Int?,
    val downloadCount: Int,
    val expiresAtUnix: String?,
    val revokedAtUnix: String?,
)

data class CreatedShareLink(
    val link: ShareLinkSummary,
    val token: String,
)

data class IncomingShareSummary(
    val id: String,
    val ownerId: String,
    val targetKind: String,
    val targetId: String,
    val audience: String,
    val allowDownload: Boolean,
    val hasPassword: Boolean,
    val maxDownloads: Int?,
    val downloadCount: Int,
    val expiresAtUnix: String?,
)

data class SaveRequestSummary(
    val id: String,
    val shareLinkId: String,
    val sourceOwnerId: String,
    val sourceFileId: String,
    val destinationDirectoryId: String?,
    val copiedName: String,
    val sizeBytes: String,
    val expectedSha256: String,
    val status: String,
)

data class FileRequestSummary(
    val id: String,
    val directoryId: String?,
    val name: String,
    val hasPassword: Boolean,
    val maxSubmissions: Int?,
    val submissionCount: Int,
    val maxTotalBytes: String?,
    val usedBytes: String,
    val expiresAtUnix: String?,
    val revokedAtUnix: String?,
)

data class CreatedFileRequest(
    val request: FileRequestSummary,
    val token: String,
)

data class EncryptedGrantSummary(
    val id: String,
    val ownerId: String,
    val fileId: String,
    val recipientUserId: String,
    val recipientDeviceId: String,
    val recipientFingerprint: String,
    val expiresAtUnix: String?,
    val revokedAtUnix: String?,
    val accessCount: Int,
)

data class EncryptedGrantLists(
    val outgoing: List<EncryptedGrantSummary>,
    val incoming: List<EncryptedGrantSummary>,
)

data class TrustedRecipientSummary(
    val trustId: String,
    val recipientUserId: String,
    val recipientDeviceId: String,
    val fingerprint: String,
    val label: String,
)

data class WorkspaceSummary(
    val id: String,
    val name: String,
    val description: String,
    val encrypted: Boolean,
    val role: String,
    val unreadCount: Long,
)

data class WorkspaceMemberSummary(
    val userId: String,
    val name: String,
    val email: String,
    val role: String,
)

data class WorkspaceInvitationSummary(
    val id: String,
    val email: String,
    val role: String,
    val state: String,
    val expiresAtUnix: String,
)

data class CreatedWorkspaceInvitation(
    val invitation: WorkspaceInvitationSummary,
    val token: String,
)

data class WorkspaceItemSummary(
    val fileId: String,
    val addedByUserId: String,
    val displayName: String,
)

data class WorkspaceCommentSummary(
    val id: String,
    val fileId: String?,
    val authorUserId: String,
    val body: String,
    val createdAtUnix: String,
)

data class WorkspaceActivitySummary(
    val id: String,
    val actorUserId: String,
    val action: String,
    val summary: String,
    val createdAtUnix: String,
)

data class WorkspaceDetail(
    val id: String,
    val name: String,
    val description: String,
    val encrypted: Boolean,
    val actorId: String,
    val role: String,
    val unreadCount: Long,
    val members: List<WorkspaceMemberSummary>,
    val invitations: List<WorkspaceInvitationSummary>,
    val items: List<WorkspaceItemSummary>,
    val comments: List<WorkspaceCommentSummary>,
    val activity: List<WorkspaceActivitySummary>,
)

data class CloudPlaylistSummary(
    val id: String,
    val ownerId: String,
    val name: String,
    val description: String,
    val kind: String,
    val visibility: String,
    val collaborative: Boolean,
    val allowGuestPlayback: Boolean,
    val allowContributorCopy: Boolean,
    val encrypted: Boolean,
    val followerCount: Long,
    val likeCount: Long,
    val trackCount: Long,
    val tags: List<String>,
)

data class CloudPlaylistCollaborator(
    val userId: String,
    val name: String,
    val email: String,
    val role: String,
)

data class CloudPlaylistTrackMeta(
    val trackId: String,
    val addedByUserId: String,
    val copyAuthorized: Boolean,
)

data class CloudPlaylistDetail(
    val playlist: CloudPlaylistSummary,
    val role: String?,
    val followedByActor: Boolean,
    val likedByActor: Boolean,
    val trackMeta: List<CloudPlaylistTrackMeta>,
    val collaborators: List<CloudPlaylistCollaborator>,
)

data class ToggleResult(
    val active: Boolean,
    val count: Long,
)

data class RemoteSyncDeltaEntry(
    val kind: String,
    val id: String,
    val directoryId: String?,
    val name: String,
    val sizeBytes: String?,
    val sha256: String?,
    val metadataRevision: String?,
    val trashed: Boolean,
    val updatedAtUnix: Long,
)

data class RemoteSyncDeltaPage(
    val changes: List<RemoteSyncDeltaEntry>,
    val nextCursorUnix: Long,
    val activeDevices: Long,
    val conflictPolicy: String,
)

data class RemotePlaybackSyncState(
    val trackIdentity: String?,
    val trackId: String?,
    val playlistId: String?,
    val positionMs: Long,
    val queueIdentities: List<String>,
    val deviceLabel: String,
    val revision: Long,
    val updatedAtUnix: Long,
)

class ApiConflictException(message: String) : IllegalStateException(message)

data class TasteClusterRecommendation(
    val label: String,
    val contributorCount: Int,
)

data class CuratorPlaylistRecommendation(
    val playlist: CloudPlaylistSummary,
    val curatorName: String,
    val matchScore: Long,
    val matchedTags: List<String>,
    val copyAuthorizedTracks: Long,
)

data class CloudRecommendationsResponse(
    val tasteConsentGranted: Boolean,
    val tasteSignalCount: Long,
    val collaborativeClusters: List<TasteClusterRecommendation>,
    val curatorPlaylists: List<CuratorPlaylistRecommendation>,
    val privacyNotice: String,
)

data class TasteSignalSubmission(
    val fingerprintHex: String,
    val playWeight: Int,
    val completionRatioBp: Int,
)

data class TasteSyncStatus(
    val consentGranted: Boolean,
    val signalCount: Long,
)

data class BillingCapabilitiesModel(
    val planTier: String,
    val localTelegramDrivesUnlimited: Boolean,
    val localRoxif001Vault: Boolean,
    val directLanMeshP2p: Boolean,
    val onDeviceMusicPlayer: Boolean,
    val zeroPrivacyPenaltyGuaranteed: Boolean,
    val musicProFeatures: Boolean,
    val alwaysOnCloudShareBridge: Boolean,
    val customShareBranding: Boolean,
    val crossDeviceSync: Boolean,
    val managedWanMeshRelay: Boolean,
    val workspacesRbacAndEncrypted: Boolean,
    val hostedAiAndMcp: Boolean,
    val maxShareLinkTtlDays: Int?,
    val offlineCacheSoftCapMb: Long?,
    val workspaceSeatLimit: Int,
    val s3EdgeStorageBytes: Long,
    val aiCreditsBalance: Long,
)

data class BillingSubscriptionModel(
    val id: String,
    val planTier: String,
    val status: String,
    val market: String,
    val distributionChannel: String,
    val paymentRail: String,
    val billingPeriod: String,
    val seatCount: Int,
    val currentPeriodEndUnix: String?,
    val cancelAtPeriodEnd: Boolean,
)

data class BillingEntitlementsResponse(
    val effectiveTier: String,
    val gatesEnforced: Boolean = false,
    val freeLaunchMode: Boolean = true,
    val capabilities: BillingCapabilitiesModel,
    val subscription: BillingSubscriptionModel?,
    val activeAddonsCount: Int,
)

data class BillingRailAvailability(
    val rail: String,
    val status: String,
    val requiresStoreIapReceipt: Boolean,
)

data class BillingOfferModel(
    val sku: String,
    val kind: String,
    val planTier: String?,
    val billingPeriod: String,
    val market: String,
    val currency: String,
    val unitAmountMinor: Long,
    val formattedPrice: String,
    val edgeStorageBytes: Long,
    val aiCreditsGrant: Long,
    val seatsIncluded: Int,
)

data class BillingCatalogResponse(
    val market: String,
    val distributionChannel: String,
    val channelAllowsExternalWebCheckout: Boolean,
    val allowedRails: List<BillingRailAvailability>,
    val offers: List<BillingOfferModel>,
    val zeroPrivacyPenaltyNote: String,
)

data class BillingCheckoutOrderResponse(
    val orderId: String,
    val offerSku: String,
    val status: String,
    val market: String,
    val distributionChannel: String,
    val paymentRail: String,
    val currency: String,
    val amountMinor: Long,
    val formattedAmount: String,
    val checkoutUrl: String?,
    val idempotentReplay: Boolean,
)

data class VerifiedCuratorModel(
    val handle: String,
    val displayName: String,
    val bio: String,
    val verificationStatus: String,
    val acceptsFanSupport: Boolean,
    val publicPlaylistCount: Long,
    val followerCount: Long,
    val deepLinkUri: String?,
)

data class CreatorOfferModel(
    val id: String,
    val shareLinkId: String,
    val offerKind: String,
    val slug: String,
    val title: String,
    val market: String,
    val currency: String,
    val priceMinor: Long,
    val formattedPrice: String,
    val platformFeeBps: Int,
    val active: Boolean,
    val salesCount: Long,
    val creatorNetMinor: Long,
)

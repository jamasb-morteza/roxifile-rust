package com.roxifile.mobile.core

import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.OpenableColumns
import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.vault.LocalVaultStore
import org.json.JSONArray
import org.json.JSONObject
import uniffi.roxifile_mobile_core.FfiBillingEntitlements
import uniffi.roxifile_mobile_core.FfiDrive
import uniffi.roxifile_mobile_core.FfiDriveKind
import uniffi.roxifile_mobile_core.FfiFolder
import uniffi.roxifile_mobile_core.FfiItem
import uniffi.roxifile_mobile_core.FfiItemKind
import uniffi.roxifile_mobile_core.FfiKeyWrap
import uniffi.roxifile_mobile_core.FfiMetadataEnvelope
import uniffi.roxifile_mobile_core.FfiOfflineAssetKind
import uniffi.roxifile_mobile_core.FfiPlatform
import uniffi.roxifile_mobile_core.FfiPlaybackSyncAction
import uniffi.roxifile_mobile_core.FfiPowerState
import uniffi.roxifile_mobile_core.FfiProtectedMetadata
import uniffi.roxifile_mobile_core.FfiRemoteSyncChange
import uniffi.roxifile_mobile_core.FfiShareDeliveryContext
import uniffi.roxifile_mobile_core.FfiShareDeliveryPath
import uniffi.roxifile_mobile_core.FfiVaultContext
import uniffi.roxifile_mobile_core.FfiVaultEnvelope
import uniffi.roxifile_mobile_core.FfiVaultScope
import uniffi.roxifile_mobile_core.FfiWorkload
import uniffi.roxifile_mobile_core.MobileCoreHandle
import uniffi.roxifile_mobile_core.MobileLanReceiverHandle
import uniffi.roxifile_mobile_core.buildChannelReferenceUri as ffiBuildChannelReferenceUri
import uniffi.roxifile_mobile_core.evaluateMobileFeatureGate as ffiEvaluateMobileFeatureGate
import uniffi.roxifile_mobile_core.lanDetectIpHint as ffiLanDetectIpHint
import uniffi.roxifile_mobile_core.lanSendFileDirect as ffiLanSendFileDirect
import uniffi.roxifile_mobile_core.mobileDeviceModel as ffiMobileDeviceModel
import uniffi.roxifile_mobile_core.parseChannelReferenceUri as ffiParseChannelReferenceUri
import uniffi.roxifile_mobile_core.planFourPathShare as ffiPlanFourPathShare
import uniffi.roxifile_mobile_core.resolveMobileBillingPolicy as ffiResolveMobileBillingPolicy
import uniffi.roxifile_mobile_core.validateProxyRoute as ffiValidateProxyRoute
import uniffi.roxifile_mobile_core.vaultChangePassword as ffiVaultChangePassword
import uniffi.roxifile_mobile_core.vaultCreate as ffiVaultCreate
import uniffi.roxifile_mobile_core.vaultCreateRecoveryKit as ffiVaultCreateRecoveryKit
import uniffi.roxifile_mobile_core.vaultDecryptFilePath as ffiVaultDecryptFilePath
import uniffi.roxifile_mobile_core.vaultDecryptMetadata as ffiVaultDecryptMetadata
import uniffi.roxifile_mobile_core.vaultEncryptFilePath as ffiVaultEncryptFilePath
import uniffi.roxifile_mobile_core.vaultEncryptMetadata as ffiVaultEncryptMetadata
import uniffi.roxifile_mobile_core.vaultReadRecoveryKit as ffiVaultReadRecoveryKit
import uniffi.roxifile_mobile_core.vaultVerifyUnlock as ffiVaultVerifyUnlock
import java.io.File
import java.security.MessageDigest
import java.util.UUID

/**
 * Live JNA/UniFFI adapter backed by `crates/roxifile-mobile-core` (`libroxifile_mobile_core.so`).
 */
class UniFfiMobileCoreGateway(
    dataDir: File,
    cacheBudgetBytes: Long = DEFAULT_CACHE_BUDGET_BYTES,
    platform: FfiPlatform = FfiPlatform.ANDROID,
) : MobileCoreGateway {
    private val handle: MobileCoreHandle = MobileCoreHandle.open(
        dataDir = dataDir.absolutePath,
        cacheBudgetBytes = cacheBudgetBytes.coerceAtLeast(1024L).toULong(),
        platform = platform,
    )

    override fun mobileDeviceModel(): String = ffiMobileDeviceModel()

    override fun validateProxyRoute(rawUrl: String): Result<ProxyCheckResult> = runCatching {
        val checked = ffiValidateProxyRoute(rawUrl)
        ProxyCheckResult(
            kind = checked.kind,
            host = checked.host,
            port = checked.port.toInt(),
            hasAuth = checked.hasAuth,
        )
    }

    override fun listDrives(): List<DriveSummary> = handle.listDrives().map { it.toSummary() }

    override fun upsertDrive(drive: DriveSummary) {
        handle.upsertDrive(drive.toFfi())
    }

    override fun deleteDrive(driveId: String): Boolean = handle.deleteDrive(driveId)

    override fun listFolders(driveId: String, parentId: String?): List<FolderSummary> =
        handle.listFolders(driveId, parentId).map { it.toSummary() }

    override fun upsertFolder(folder: FolderSummary) {
        handle.upsertFolder(folder.toFfi())
    }

    override fun deleteFolder(folderId: String): Boolean = handle.deleteFolder(folderId)

    override fun listItems(driveId: String, folderId: String?, includeTrashed: Boolean): List<ItemSummary> =
        handle.listItems(driveId, folderId, includeTrashed).map { it.toSummary() }

    override fun listProtectedItems(driveId: String): List<ItemSummary> =
        handle.listProtectedItems(driveId).map { it.toSummary() }

    override fun searchItems(query: String, driveIdFilter: String?, kindFilter: ItemKind?): List<ItemSummary> =
        handle.searchItems(query, driveIdFilter, kindFilter?.toFfi()).map { it.toSummary() }

    override fun upsertItem(item: ItemSummary) {
        handle.upsertItem(item.toFfi())
    }

    override fun renameItem(itemId: String, newName: String) {
        handle.renameItem(itemId, newName)
    }

    override fun setItemFavorite(itemId: String, favorite: Boolean) {
        handle.setItemFavorite(itemId, favorite)
    }

    override fun setItemRating(itemId: String, rating: Int?) {
        handle.setItemRating(itemId, rating?.coerceIn(1, 5)?.toUByte())
    }

    override fun recordItemPlay(itemId: String): Long = handle.recordItemPlay(itemId).toLong()

    override fun setItemTrashed(itemId: String, trashed: Boolean) {
        handle.setItemTrashed(itemId, trashed)
    }

    override fun deleteItem(itemId: String): Boolean = handle.deleteItem(itemId)

    override fun listItemTags(itemId: String): List<String> = handle.listItemTags(itemId)

    override fun setItemTags(itemId: String, tags: List<String>) {
        handle.setItemTags(itemId, tags)
    }

    override fun createPlaylist(id: String, name: String, description: String): PlaylistSummary =
        handle.createPlaylist(id, name, description).let {
            PlaylistSummary(
                id = it.id,
                name = it.name,
                description = it.description,
                createdAtUnix = it.createdAtUnix,
                updatedAtUnix = it.updatedAtUnix,
            )
        }

    override fun setPlaylistItems(playlistId: String, itemIds: List<String>) {
        handle.setPlaylistItems(playlistId, itemIds)
    }

    override fun listPlaylists(): List<PlaylistSummary> = handle.listPlaylists().map {
        PlaylistSummary(
            id = it.id,
            name = it.name,
            description = it.description,
            createdAtUnix = it.createdAtUnix,
            updatedAtUnix = it.updatedAtUnix,
        )
    }

    override fun getPlaylistItems(playlistId: String): List<ItemSummary> =
        handle.getPlaylistItems(playlistId).map { it.toSummary() }

    override fun deletePlaylist(playlistId: String): Boolean = handle.deletePlaylist(playlistId)

    override fun savePlaybackState(currentItemId: String?, positionMs: Long, queueIds: List<String>) {
        handle.savePlaybackState(currentItemId, positionMs.coerceAtLeast(0L).toULong(), queueIds)
    }

    override fun loadPlaybackState(): PlaybackStateSummary? = handle.loadPlaybackState()?.let {
        PlaybackStateSummary(
            currentItemId = it.currentItemId,
            positionMs = it.positionMs.toLong(),
            queueIds = it.queue,
            updatedAtUnix = it.updatedAtUnix,
        )
    }

    override fun verifyOfflineFile(ownerScope: String, cacheKey: String): String? =
        runCatching { handle.verifyOfflineFile(ownerScope, cacheKey) }.getOrNull()

    override fun setOfflinePinned(ownerScope: String, cacheKey: String, pinned: Boolean): Boolean =
        handle.setOfflinePinned(ownerScope, cacheKey, pinned)

    override fun removeOfflineFile(ownerScope: String, cacheKey: String): Boolean =
        handle.removeOfflineFile(ownerScope, cacheKey)

    override fun cacheUsage(): CacheSummary = handle.cacheUsage().let {
        CacheSummary(
            usedBytes = it.usedBytes.toLong(),
            pinnedBytes = it.pinnedBytes.toLong(),
            budgetBytes = it.budgetBytes.toLong(),
            entryCount = it.entryCount.toLong(),
        )
    }

    override fun reconcileCache(): ReconcileSummary = handle.reconcileCache().let {
        ReconcileSummary(
            removedTempFiles = it.removedTempFiles.toLong(),
            removedOrphanBlobs = it.removedOrphanBlobs.toLong(),
            removedStaleRows = it.removedStaleRows.toLong(),
        )
    }

    override fun saveServerLink(serverUrl: String, userId: String, tokenKeystoreAlias: String) {
        handle.saveServerLink(serverUrl, userId, tokenKeystoreAlias)
    }

    override fun loadServerLink(): ServerLinkSummary? = handle.loadServerLink()?.let {
        ServerLinkSummary(
            serverUrl = it.serverUrl,
            userId = it.userId,
            tokenKeystoreAlias = it.tokenKeystoreAlias,
            connectedAtUnix = it.connectedAtUnix,
        )
    }

    override fun disconnectServerLink(): Boolean = handle.disconnectServerLink()

    override fun planFourPathShare(context: ShareDeliveryContextSummary): ShareDeliveryPlanSummary {
        val plan = ffiPlanFourPathShare(
            FfiShareDeliveryContext(
                itemKind = context.itemKind.toFfi(),
                sizeBytes = context.sizeBytes.coerceAtLeast(0L).toULong(),
                isProtected = context.isProtected,
                hasPublicChannelLocator = context.hasPublicChannelLocator,
                hasLocalCachedBlob = context.hasLocalCachedBlob,
                serverConnected = context.serverConnected,
                hasSharingWriteScope = context.hasSharingWriteScope,
                hasCloudBridgeAvailable = context.hasCloudBridgeAvailable,
                hasWebSession = context.hasWebSession,
                recipientOffline24x7 = context.recipientOffline24x7,
                recipientHasRoxifileApp = context.recipientHasRoxifileApp,
                platform = FfiPlatform.ANDROID,
            ),
        )
        return ShareDeliveryPlanSummary(
            recommended = plan.recommended.toDomain(),
            options = plan.options.map {
                SharePathOptionSummary(
                    path = it.path.toDomain(),
                    available = it.available,
                    recommended = it.recommended,
                    serverBandwidthTier = it.serverBandwidthTier,
                    reasonCode = it.reasonCode,
                    requiresExplicitOptIn = it.requiresExplicitOptIn,
                )
            },
            e2eePreserved = plan.e2eePreserved,
            honestScopeNote = plan.honestScopeNote,
        )
    }

    override fun buildChannelReferenceUri(peer: String, messageId: Long, title: String?): Result<String> =
        runCatching { ffiBuildChannelReferenceUri(peer, messageId, title) }

    override fun parseChannelReferenceUri(uri: String): Result<ChannelReferenceTargetSummary> = runCatching {
        val target = ffiParseChannelReferenceUri(uri)
        ChannelReferenceTargetSummary(
            peer = target.peer,
            messageId = target.messageId,
            title = target.title,
        )
    }

    override fun loadSyncCursor(): SyncCursorSummary = handle.loadSyncCursor().let {
        SyncCursorSummary(
            catalogCursorUnix = it.catalogCursorUnix,
            playbackRevision = it.playbackRevision,
            lastSyncedAtUnix = it.lastSyncedAtUnix,
            lastDeviceLabel = it.lastDeviceLabel,
        )
    }

    override fun applyRemoteSyncDelta(
        nextCursorUnix: Long,
        changes: List<RemoteSyncChangeSummary>,
        deviceLabel: String,
    ): SyncApplyResultSummary {
        val res = handle.applyRemoteSyncDelta(
            nextCursorUnix = nextCursorUnix,
            changes = changes.map {
                FfiRemoteSyncChange(
                    remoteId = it.remoteId,
                    kind = it.kind,
                    parentRemoteId = it.parentRemoteId,
                    name = it.name,
                    sizeBytes = it.sizeBytes,
                    sha256Hex = it.sha256Hex,
                    metadataRevision = it.metadataRevision,
                    trashed = it.trashed,
                    updatedAtUnix = it.updatedAtUnix,
                )
            },
            deviceLabel = deviceLabel,
        )
        return SyncApplyResultSummary(
            appliedCount = res.appliedCount.toLong(),
            nextCursorUnix = res.nextCursorUnix,
            mirrorTotalCount = res.mirrorTotalCount.toLong(),
        )
    }

    override fun listRemoteCatalogMirror(includeTrashed: Boolean): List<RemoteSyncChangeSummary> =
        handle.listRemoteCatalogMirror(includeTrashed).map {
            RemoteSyncChangeSummary(
                remoteId = it.remoteId,
                kind = it.kind,
                parentRemoteId = it.parentRemoteId,
                name = it.name,
                sizeBytes = it.sizeBytes,
                sha256Hex = it.sha256Hex,
                metadataRevision = it.metadataRevision,
                trashed = it.trashed,
                updatedAtUnix = it.updatedAtUnix,
            )
        }

    override fun reconcilePlaybackResume(
        remoteTrackIdentity: String?,
        remotePositionMs: Long,
        remoteQueue: List<String>,
        remoteRevision: Long,
        remoteUpdatedAtUnix: Long,
    ): PlaybackSyncDecisionSummary {
        val dec = handle.reconcilePlaybackResume(
            remoteTrackIdentity = remoteTrackIdentity,
            remotePositionMs = remotePositionMs.coerceAtLeast(0L).toULong(),
            remoteQueue = remoteQueue,
            remoteRevision = remoteRevision,
            remoteUpdatedAtUnix = remoteUpdatedAtUnix,
        )
        return PlaybackSyncDecisionSummary(
            action = when (dec.action) {
                FfiPlaybackSyncAction.ADOPTED_REMOTE -> PlaybackSyncDecisionAction.ADOPTED_REMOTE
                FfiPlaybackSyncAction.PUSH_LOCAL -> PlaybackSyncDecisionAction.PUSH_LOCAL
                FfiPlaybackSyncAction.UP_TO_DATE -> PlaybackSyncDecisionAction.UP_TO_DATE
            },
            currentItemId = dec.currentItemId,
            positionMs = dec.positionMs.toLong(),
            queueIds = dec.queue,
            revision = dec.revision,
        )
    }

    override fun markPlaybackRevision(revision: Long, deviceLabel: String) {
        handle.markPlaybackRevision(revision, deviceLabel)
    }

    override fun recordListeningEvent(
        itemId: String,
        listenedSecs: Long,
        durationSecs: Long?,
        hourOfDay: Int,
    ): ListeningEventResultSummary =
        handle.recordListeningEvent(
            itemId = itemId,
            listenedSecs = listenedSecs.coerceAtLeast(0L).toULong(),
            durationSecs = durationSecs?.coerceAtLeast(0L)?.toULong(),
            hourOfDay = hourOfDay.coerceIn(0, 23).toUByte(),
        ).let {
            ListeningEventResultSummary(
                itemId = it.itemId,
                completed = it.completed,
                skippedEarly = it.skippedEarly,
                totalPlays = it.totalPlays.toLong(),
            )
        }

    override fun computeOnDeviceMixes(currentHour: Int, limitPerMix: Int): List<OnDeviceMixSummary> =
        handle.computeOnDeviceMixes(
            currentHour = currentHour.coerceIn(0, 23).toUByte(),
            limitPerMix = limitPerMix.coerceIn(1, 50).toUInt(),
        ).map { m ->
            OnDeviceMixSummary(
                id = m.id,
                kind = m.kind,
                titleEn = m.titleEn,
                titleFa = m.titleFa,
                subtitleEn = m.subtitleEn,
                subtitleFa = m.subtitleFa,
                tracks = m.tracks.map { t ->
                    RecommendedTrackSummary(
                        itemId = t.itemId,
                        name = t.name,
                        artist = t.artist,
                        scoreBp = t.scoreBp,
                        reasonCode = t.reasonCode,
                    )
                },
            )
        }

    override fun buildPseudonymousTasteSignals(maxSignals: Int): List<PseudonymousTasteSignalSummary> =
        handle.buildPseudonymousTasteSignals(maxSignals.coerceIn(1, 50).toUInt()).map { s ->
            PseudonymousTasteSignalSummary(
                fingerprintHex = s.fingerprintHex,
                playWeight = s.playWeight.toInt(),
                completionRatioBp = s.completionRatioBp.toInt(),
            )
        }

    override fun computeListeningWrapped(
        period: String,
        year: Int,
        month: Int?,
        locale: String,
    ): ListeningWrappedSummary =
        handle.computeListeningWrapped(period, year, month?.toUInt(), locale).let { w ->
            ListeningWrappedSummary(
                periodKind = w.periodKind,
                year = w.year,
                month = w.month?.toInt(),
                periodLabel = w.periodLabel,
                totalPlays = w.totalPlays,
                totalListenedMinutes = w.totalListenedMinutes,
                uniqueTracks = w.uniqueTracks,
                completionRatePct = w.completionRatePct,
                peakHourUtc = w.peakHourUtc?.toInt(),
                excludedProtectedCount = w.excludedProtectedCount,
                topArtists = w.topArtists.map { WrappedStatItemSummary(it.label, it.sublabel, it.plays) },
                topTracks = w.topTracks.map { WrappedStatItemSummary(it.label, it.sublabel, it.plays) },
                cardSvg = w.cardSvg,
            )
        }

    override fun resolveMobileBillingPolicy(market: String, distributionChannel: String): MobileBillingPolicySummary =
        ffiResolveMobileBillingPolicy(market, distributionChannel).let { p ->
            MobileBillingPolicySummary(
                market = p.market,
                distributionChannel = p.distributionChannel,
                allowsExternalWebCheckout = p.allowsExternalWebCheckout,
                allowedRails = p.allowedRails,
                zeroPrivacyPenaltyGuaranteed = p.zeroPrivacyPenaltyGuaranteed,
            )
        }

    override fun evaluateFeatureGate(
        entitlements: BillingEntitlementCacheSummary,
        feature: String,
    ): MobileFeatureGateDecisionSummary =
        ffiEvaluateMobileFeatureGate(
            FfiBillingEntitlements(
                planTier = entitlements.planTier,
                subscriptionStatus = entitlements.subscriptionStatus,
                s3EdgeStorageBytes = entitlements.s3EdgeStorageBytes.coerceAtLeast(0L).toULong(),
                aiCreditsBalance = entitlements.aiCreditsBalance.coerceAtLeast(0L).toULong(),
                musicProFeatures = entitlements.musicProFeatures,
                alwaysOnCloudShareBridge = entitlements.alwaysOnCloudShareBridge,
                crossDeviceSync = entitlements.crossDeviceSync,
                managedWanMeshRelay = entitlements.managedWanMeshRelay,
                workspacesRbacAndEncrypted = entitlements.workspacesRbacAndEncrypted,
                hostedAiAndMcp = entitlements.hostedAiAndMcp,
                gatesEnforced = entitlements.gatesEnforced,
                zeroPrivacyPenaltyGuaranteed = entitlements.zeroPrivacyPenaltyGuaranteed,
                updatedAtUnix = entitlements.updatedAtUnix,
            ),
            feature,
        ).let { dec ->
            MobileFeatureGateDecisionSummary(
                feature = dec.feature,
                allowed = dec.allowed,
                enforced = dec.enforced,
                requiredTier = dec.requiredTier,
                reasonCode = dec.reasonCode,
            )
        }

    override fun saveCachedEntitlements(entitlements: BillingEntitlementCacheSummary) {
        handle.saveCachedEntitlements(
            FfiBillingEntitlements(
                planTier = entitlements.planTier,
                subscriptionStatus = entitlements.subscriptionStatus,
                s3EdgeStorageBytes = entitlements.s3EdgeStorageBytes.coerceAtLeast(0L).toULong(),
                aiCreditsBalance = entitlements.aiCreditsBalance.coerceAtLeast(0L).toULong(),
                musicProFeatures = entitlements.musicProFeatures,
                alwaysOnCloudShareBridge = entitlements.alwaysOnCloudShareBridge,
                crossDeviceSync = entitlements.crossDeviceSync,
                managedWanMeshRelay = entitlements.managedWanMeshRelay,
                workspacesRbacAndEncrypted = entitlements.workspacesRbacAndEncrypted,
                hostedAiAndMcp = entitlements.hostedAiAndMcp,
                gatesEnforced = entitlements.gatesEnforced,
                zeroPrivacyPenaltyGuaranteed = entitlements.zeroPrivacyPenaltyGuaranteed,
                updatedAtUnix = entitlements.updatedAtUnix,
            ),
        )
    }

    override fun loadCachedEntitlements(): BillingEntitlementCacheSummary =
        handle.loadCachedEntitlements().let { e ->
            BillingEntitlementCacheSummary(
                planTier = e.planTier,
                subscriptionStatus = e.subscriptionStatus,
                s3EdgeStorageBytes = e.s3EdgeStorageBytes.toLong(),
                aiCreditsBalance = e.aiCreditsBalance.toLong(),
                musicProFeatures = e.musicProFeatures,
                alwaysOnCloudShareBridge = e.alwaysOnCloudShareBridge,
                crossDeviceSync = e.crossDeviceSync,
                managedWanMeshRelay = e.managedWanMeshRelay,
                workspacesRbacAndEncrypted = e.workspacesRbacAndEncrypted,
                hostedAiAndMcp = e.hostedAiAndMcp,
                gatesEnforced = e.gatesEnforced,
                zeroPrivacyPenaltyGuaranteed = e.zeroPrivacyPenaltyGuaranteed,
                updatedAtUnix = e.updatedAtUnix,
            )
        }

    override fun lanDetectIpHint(): String = ffiLanDetectIpHint()

    override fun startLanReceiver(inboxDir: File, bindPort: Int): LanReceiverSession {
        val rawHandle = MobileLanReceiverHandle.start(inboxDir.absolutePath, bindPort.toUShort())
        val rawInfo = rawHandle.info()
        val infoSummary = LanReceiverInfoSummary(
            ipHint = rawInfo.ipHint,
            port = rawInfo.port.toInt(),
            transferId = rawInfo.transferId,
            ticketSecret = rawInfo.ticketSecret,
        )
        return object : LanReceiverSession {
            override val info: LanReceiverInfoSummary = infoSummary
            override fun stop() {
                rawHandle.stop()
            }
        }
    }

    override fun lanSendFileDirect(
        peerAddr: String,
        transferId: Long,
        ticketSecret: String,
        sourceDir: File,
        sourceRelPath: String,
        destRelPath: String,
        expectedSha256: String?,
    ): LanTransferOutcomeSummary {
        val out = ffiLanSendFileDirect(
            peerAddr = peerAddr,
            transferId = transferId,
            ticketSecret = ticketSecret,
            sourceDir = sourceDir.absolutePath,
            sourceRelPath = sourceRelPath,
            destRelPath = destRelPath,
            expectedSha256 = expectedSha256,
        )
        return LanTransferOutcomeSummary(
            bytesTransferred = out.bytesTransferred.toLong(),
            sha256Hex = out.sha256Hex,
        )
    }

    /**
     * Streams a user-chosen document URI into a private confined staging directory, computes
     * SHA-256, sends it directly over encrypted LAN TCP, and removes the staged file.
     */
    fun sendDocumentOverDirectLan(
        context: Context,
        uri: Uri,
        peerAddr: String,
        transferId: Long,
        ticketSecret: String,
    ): LanTransferOutcomeSummary {
        val (displayName, _) = queryDisplayMeta(context, uri)
        val safeName = displayName.replace(Regex("""[/\\:]"""), "_").ifBlank { "shared-file.bin" }
        val stageDir = File(context.cacheDir, "lan-send-stage").apply { mkdirs() }
        val stagedFile = File(stageDir, "${UUID.randomUUID()}.bin")
        return try {
            val (shaHex, _) = copyUriToTempWithSha256(context, uri, stagedFile)
            lanSendFileDirect(
                peerAddr = peerAddr,
                transferId = transferId,
                ticketSecret = ticketSecret,
                sourceDir = stageDir,
                sourceRelPath = stagedFile.name,
                destRelPath = safeName,
                expectedSha256 = shaHex,
            )
        } finally {
            stagedFile.delete()
        }
    }

    override fun checkWorkload(
        workload: WorkloadKind,
        onWifi: Boolean,
        batteryPercent: Int,
        charging: Boolean,
        activeTransfers: Int,
    ): Result<Unit> = runCatching {
        handle.checkWorkload(
            workload = workload.toFfi(),
            state = FfiPowerState(
                onWifi = onWifi,
                batteryPercent = batteryPercent.coerceIn(0, 100).toUByte(),
                charging = charging,
                activeTransfers = activeTransfers.coerceAtLeast(0).toUInt(),
            ),
        )
    }

    override fun recommendedWakeIntervalSecs(onWifi: Boolean, batteryPercent: Int, charging: Boolean): Long =
        handle.recommendedWakeIntervalSecs(
            FfiPowerState(
                onWifi = onWifi,
                batteryPercent = batteryPercent.coerceIn(0, 100).toUByte(),
                charging = charging,
                activeTransfers = 0u,
            ),
        ).toLong()

    override fun vaultCreate(password: String, context: VaultContextSummary): CreatedVaultSummary {
        val created = ffiVaultCreate(password, context.toFfi())
        return CreatedVaultSummary(
            envelope = created.envelope.toSummary(),
            recoverySecret = created.recoverySecret,
        )
    }

    override fun vaultVerifyUnlock(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
    ): Boolean = ffiVaultVerifyUnlock(envelope.toFfi(), credential, context.toFfi(), isRecovery)

    override fun vaultChangePassword(
        envelope: VaultEnvelopeSummary,
        credential: String,
        newPassword: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
    ): VaultEnvelopeSummary =
        ffiVaultChangePassword(envelope.toFfi(), credential, newPassword, context.toFfi(), isRecovery).toSummary()

    override fun vaultCreateRecoveryKitJson(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
    ): Pair<VaultEnvelopeSummary, String> {
        val kit = ffiVaultCreateRecoveryKit(envelope.toFfi(), credential, context.toFfi(), isRecovery)
        val rotatedEnvelope = kit.envelope.toSummary()
        val json = LocalVaultStore.encodeRecoveryKitJson(
            context = context,
            recoverySecret = kit.recoverySecret,
            envelope = rotatedEnvelope,
        )
        return rotatedEnvelope to json
    }

    override fun vaultReadRecoveryKit(contentsJson: String, context: VaultContextSummary): String =
        ffiVaultReadRecoveryKit(contentsJson, context.toFfi())

    override fun vaultEncryptFilePath(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        sourcePath: String,
        destPath: String,
    ): StreamEncryptedSummary =
        ffiVaultEncryptFilePath(envelope.toFfi(), credential, context.toFfi(), isRecovery, sourcePath, destPath).let {
            StreamEncryptedSummary(
                headerB64 = it.headerB64,
                expectedSha256 = it.expectedSha256,
                ciphertextSizeBytes = it.ciphertextSizeBytes.toLong(),
            )
        }

    override fun vaultDecryptFilePath(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        sourcePath: String,
        destPath: String,
    ): Long =
        ffiVaultDecryptFilePath(envelope.toFfi(), credential, context.toFfi(), isRecovery, sourcePath, destPath).toLong()

    override fun vaultEncryptMetadata(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        identity: String,
        metadata: ProtectedMetadataSummary,
    ): MetadataEnvelopeSummary =
        ffiVaultEncryptMetadata(
            envelope.toFfi(),
            credential,
            context.toFfi(),
            isRecovery,
            identity,
            FfiProtectedMetadata(metadata.name, metadata.mime, metadata.tags, metadata.description),
        ).toSummary()

    override fun vaultDecryptMetadata(
        envelope: VaultEnvelopeSummary,
        credential: String,
        context: VaultContextSummary,
        isRecovery: Boolean,
        identity: String,
        metadataEnvelope: MetadataEnvelopeSummary,
    ): ProtectedMetadataSummary =
        ffiVaultDecryptMetadata(
            envelope.toFfi(),
            credential,
            context.toFfi(),
            isRecovery,
            identity,
            metadataEnvelope.toFfi(),
        ).let {
            ProtectedMetadataSummary(it.name, it.mime, it.tags, it.description)
        }

    /**
     * Streams a SAF/OpenDocument URI in 64 KiB chunks into a private temp file, verifies SHA-256
     * via the Rust offline cache engine, and registers the item in SQLite.
     */
    fun importDocumentUri(
        context: Context,
        uri: Uri,
        driveId: String,
        folderId: String?,
    ): ItemSummary {
        val (displayName, mimeType) = queryDisplayMeta(context, uri)
        val stageDir = File(context.cacheDir, "mobile-import").apply { mkdirs() }
        val tmpFile = File(stageDir, "imp-${UUID.randomUUID()}.bin")
        val itemId = "item_${UUID.randomUUID()}"
        val now = System.currentTimeMillis() / 1000L
        try {
            val (shaHex, totalBytes) = copyUriToTempWithSha256(context, uri, tmpFile)
            val kind = Formatters.classifyItemKind(mimeType, displayName)
            val assetKind = when (kind) {
                ItemKind.AUDIO -> FfiOfflineAssetKind.MUSIC_TRACK
                ItemKind.IMAGE, ItemKind.VIDEO -> FfiOfflineAssetKind.GALLERY_MEDIA
                ItemKind.FILE -> FfiOfflineAssetKind.FILE
            }
            handle.storeOfflineFile(
                ownerScope = OFFLINE_SCOPE_LOCAL,
                cacheKey = itemId,
                kind = assetKind,
                expectedSha256Hex = shaHex,
                expectedSizeBytes = totalBytes.toULong(),
                pinned = true,
                sourcePath = tmpFile.absolutePath,
            )
            val audio = if (kind == ItemKind.AUDIO && !displayName.endsWith(".roxif", ignoreCase = true) &&
                !mimeType.startsWith("application/x-roxifile-encrypted", ignoreCase = true)
            ) {
                runCatching {
                    val reader = MediaMetadataRetriever()
                    try {
                        reader.setDataSource(tmpFile.absolutePath)
                        val artist = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)
                        val durationMs = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
                        artist to durationMs?.div(1000L)
                    } finally {
                        reader.release()
                    }
                }.getOrNull()
            } else null
            val item = ItemSummary(
                id = itemId,
                driveId = driveId,
                folderId = folderId,
                kind = kind,
                name = displayName,
                mimeType = mimeType,
                sizeBytes = totalBytes,
                sha256Hex = shaHex,
                isProtected = false,
                favorite = false,
                rating = null,
                playCount = 0L,
                durationSecs = audio?.second,
                artist = audio?.first,
                album = null,
                createdAtUnix = now,
                updatedAtUnix = now,
                trashedAtUnix = null,
            )
            upsertItem(item)
            return item
        } finally {
            tmpFile.delete()
        }
    }

    /**
     * Streams a user-selected file into bounded-RAM `ROXIF001` encryption, encrypts its metadata,
     * caches ONLY the ciphertext in the Rust offline store, and stores a masked catalog placeholder.
     */
    fun importEncryptedDocumentUri(
        context: Context,
        uri: Uri,
        driveId: String,
        folderId: String?,
        envelope: VaultEnvelopeSummary,
        credential: String,
        isRecovery: Boolean,
        vaultContext: VaultContextSummary,
    ): ItemSummary {
        val (displayName, mimeType) = queryDisplayMeta(context, uri)
        val stageDir = File(context.cacheDir, "mobile-vault-stage").apply { mkdirs() }
        val plainTmp = File(stageDir, "plain-${UUID.randomUUID()}.bin")
        val encTmp = File(stageDir, "enc-${UUID.randomUUID()}.roxif")
        val itemId = "vlt_${UUID.randomUUID()}"
        val now = System.currentTimeMillis() / 1000L
        try {
            copyUriToTempWithSha256(context, uri, plainTmp)
            val encrypted = vaultEncryptFilePath(
                envelope = envelope,
                credential = credential,
                context = vaultContext,
                isRecovery = isRecovery,
                sourcePath = plainTmp.absolutePath,
                destPath = encTmp.absolutePath,
            )
            val metaEnv = vaultEncryptMetadata(
                envelope = envelope,
                credential = credential,
                context = vaultContext,
                isRecovery = isRecovery,
                identity = itemId,
                metadata = ProtectedMetadataSummary(
                    name = displayName,
                    mime = mimeType,
                    tags = emptyList(),
                    description = "",
                ),
            )
            val metaJson = JSONObject().apply {
                put("version", metaEnv.version)
                put("salt", metaEnv.salt)
                put("iv", metaEnv.iv)
                put("ciphertext", metaEnv.ciphertext)
            }.toString()
            handle.storeOfflineFile(
                ownerScope = OFFLINE_SCOPE_LOCAL,
                cacheKey = itemId,
                kind = FfiOfflineAssetKind.FILE,
                expectedSha256Hex = encrypted.expectedSha256,
                expectedSizeBytes = encrypted.ciphertextSizeBytes.toULong(),
                pinned = true,
                sourcePath = encTmp.absolutePath,
            )
            val maskedName = "protected-${itemId.takeLast(8)}.roxif"
            val item = ItemSummary(
                id = itemId,
                driveId = driveId,
                folderId = folderId,
                kind = ItemKind.FILE,
                name = maskedName,
                mimeType = "application/x-roxifile-encrypted",
                sizeBytes = encrypted.ciphertextSizeBytes,
                sha256Hex = encrypted.expectedSha256,
                isProtected = true,
                favorite = false,
                rating = null,
                playCount = 0L,
                durationSecs = null,
                artist = null,
                album = null,
                createdAtUnix = now,
                updatedAtUnix = now,
                trashedAtUnix = null,
                protectedHeaderB64 = encrypted.headerB64,
                protectedMetadataJson = metaJson,
            )
            upsertItem(item)
            return item
        } finally {
            plainTmp.delete()
            encTmp.delete()
        }
    }

    /**
     * Verifies offline ciphertext, decrypts via bounded-RAM Rust `decrypt_stream`, and writes
     * plaintext straight to the user-selected destination document URI.
     */
    fun exportDecryptedItemToUri(
        context: Context,
        item: ItemSummary,
        destUri: Uri,
        envelope: VaultEnvelopeSummary,
        credential: String,
        isRecovery: Boolean,
        vaultContext: VaultContextSummary,
    ): Long {
        val encPath = verifyOfflineFile(OFFLINE_SCOPE_LOCAL, item.id)
            ?: error("Encrypted file is not cached locally")
        val stageDir = File(context.cacheDir, "mobile-vault-stage").apply { mkdirs() }
        val decTmp = File(stageDir, "dec-${UUID.randomUUID()}.bin")
        try {
            val written = vaultDecryptFilePath(
                envelope = envelope,
                credential = credential,
                context = vaultContext,
                isRecovery = isRecovery,
                sourcePath = encPath,
                destPath = decTmp.absolutePath,
            )
            context.contentResolver.openOutputStream(destUri)?.use { out ->
                decTmp.inputStream().use { input ->
                    val buf = ByteArray(STREAM_CHUNK_BYTES)
                    while (true) {
                        val read = input.read(buf)
                        if (read <= 0) break
                        out.write(buf, 0, read)
                    }
                    out.flush()
                }
            } ?: error("Unable to open destination file")
            return written
        } finally {
            decTmp.delete()
        }
    }

    fun decodeProtectedMetadataJson(rawJson: String?): MetadataEnvelopeSummary? {
        if (rawJson.isNullOrBlank()) return null
        return runCatching {
            val obj = JSONObject(rawJson)
            MetadataEnvelopeSummary(
                version = obj.getInt("version"),
                salt = obj.getString("salt"),
                iv = obj.getString("iv"),
                ciphertext = obj.getString("ciphertext"),
            )
        }.getOrNull()
    }

    /**
     * Walks a user-granted SAF tree URI and indexes its folder/file hierarchy into a drive.
     * When [audioOnly] is true, indexes only audio files and returns their item IDs.
     */
    fun indexSafFolderIntoDrive(
        context: Context,
        treeUriString: String,
        driveId: String,
        audioOnly: Boolean = false,
    ): Pair<Int, List<String>> {
        val entries = SafStorageBridge.walkIndexedEntries(context, treeUriString)
        val now = System.currentTimeMillis() / 1000L
        val folderIdsByPath = HashMap<String, String>()
        val audioIds = ArrayList<String>()
        var indexed = 0

        if (!audioOnly) {
            for (entry in entries.filter { it.isDirectory }) {
                val parentPath = entry.relativePath.substringBeforeLast('/', "").takeIf { it.isNotEmpty() }
                val parentId = parentPath?.let { folderIdsByPath[it] }
                val folderId = stableId("fld", "$driveId:${entry.relativePath}")
                folderIdsByPath[entry.relativePath] = folderId
                upsertFolder(
                    FolderSummary(
                        id = folderId,
                        driveId = driveId,
                        parentId = parentId,
                        name = entry.relativePath.substringAfterLast('/'),
                        createdAtUnix = entry.modifiedAtUnix.takeIf { it > 0L } ?: now,
                        updatedAtUnix = now,
                    ),
                )
                indexed++
            }
        }

        for (entry in entries.filter { !it.isDirectory }) {
            val fileName = entry.relativePath.substringAfterLast('/')
            val mime = entry.mimeType ?: "application/octet-stream"
            val kind = Formatters.classifyItemKind(mime, fileName)
            if (audioOnly && kind != ItemKind.AUDIO) continue
            val parentPath = entry.relativePath.substringBeforeLast('/', "").takeIf { it.isNotEmpty() }
            val folderId = if (audioOnly) null else parentPath?.let { folderIdsByPath[it] }
            val itemId = stableId("itm", "$driveId:${entry.relativePath}")
            upsertItem(
                ItemSummary(
                    id = itemId,
                    driveId = driveId,
                    folderId = folderId,
                    kind = kind,
                    name = fileName,
                    mimeType = mime,
                    sizeBytes = entry.sizeBytes,
                    sha256Hex = entry.sha256Hex.orEmpty(),
                    isProtected = false,
                    favorite = false,
                    rating = null,
                    playCount = 0L,
                    durationSecs = null,
                    artist = null,
                    album = null,
                    createdAtUnix = entry.modifiedAtUnix.takeIf { it > 0L } ?: now,
                    updatedAtUnix = now,
                    trashedAtUnix = null,
                ),
            )
            if (kind == ItemKind.AUDIO) {
                audioIds.add(itemId)
            }
            indexed++
        }
        return indexed to audioIds
    }

    private fun queryDisplayMeta(context: Context, uri: Uri): Pair<String, String> {
        val resolver = context.contentResolver
        var displayName = "imported-${System.currentTimeMillis()}"
        val mimeType = resolver.getType(uri) ?: "application/octet-stream"
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) {
                    cursor.getString(idx)?.takeIf { it.isNotBlank() }?.let { displayName = it.trim() }
                }
            }
        }
        return displayName to mimeType
    }

    private fun copyUriToTempWithSha256(context: Context, uri: Uri, destFile: File): Pair<String, Long> {
        val digest = MessageDigest.getInstance("SHA-256")
        var totalBytes = 0L
        context.contentResolver.openInputStream(uri)?.use { input ->
            destFile.outputStream().use { output ->
                val buf = ByteArray(STREAM_CHUNK_BYTES)
                while (true) {
                    val read = input.read(buf)
                    if (read <= 0) break
                    digest.update(buf, 0, read)
                    output.write(buf, 0, read)
                    totalBytes += read
                }
                output.flush()
            }
        } ?: error("Unable to open selected document stream")
        val shaHex = digest.digest().joinToString("") { "%02x".format(it) }
        return shaHex to totalBytes
    }

    private fun stableId(prefix: String, key: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(key.toByteArray(Charsets.UTF_8))
        val shortHex = digest.take(12).joinToString("") { "%02x".format(it) }
        return "${prefix}_$shortHex"
    }

    companion object {
        const val OFFLINE_SCOPE_LOCAL = "local"
        const val DEFAULT_CACHE_BUDGET_BYTES = 256L * 1024L * 1024L
        private const val STREAM_CHUNK_BYTES = 64 * 1024

        fun openForApp(context: Context): UniFfiMobileCoreGateway {
            val dataDir = File(context.noBackupFilesDir, "roxifile-mobile").apply { mkdirs() }
            return UniFfiMobileCoreGateway(dataDir = dataDir)
        }
    }
}

private fun FfiShareDeliveryPath.toDomain(): ShareDeliveryPathKind = when (this) {
    FfiShareDeliveryPath.CHANNEL_REFERENCE -> ShareDeliveryPathKind.CHANNEL_REFERENCE
    FfiShareDeliveryPath.DIRECT_MESH_P2P -> ShareDeliveryPathKind.DIRECT_MESH_P2P
    FfiShareDeliveryPath.CLOUD_SHARE_BRIDGE -> ShareDeliveryPathKind.CLOUD_SHARE_BRIDGE
    FfiShareDeliveryPath.CONNECTED_WEB_SESSION -> ShareDeliveryPathKind.CONNECTED_WEB_SESSION
}

private fun FfiDriveKind.toDomain(): DriveKind = when (this) {
    FfiDriveKind.PERSONAL_ACCOUNT -> DriveKind.PERSONAL_ACCOUNT
    FfiDriveKind.BOT_TOKEN -> DriveKind.BOT_TOKEN
    FfiDriveKind.PRIVATE_CHANNEL -> DriveKind.PRIVATE_CHANNEL
    FfiDriveKind.MESH_PEER -> DriveKind.MESH_PEER
    FfiDriveKind.LOCAL_FOLDER -> DriveKind.LOCAL_FOLDER
}

private fun DriveKind.toFfi(): FfiDriveKind = when (this) {
    DriveKind.PERSONAL_ACCOUNT -> FfiDriveKind.PERSONAL_ACCOUNT
    DriveKind.BOT_TOKEN -> FfiDriveKind.BOT_TOKEN
    DriveKind.PRIVATE_CHANNEL -> FfiDriveKind.PRIVATE_CHANNEL
    DriveKind.MESH_PEER -> FfiDriveKind.MESH_PEER
    DriveKind.LOCAL_FOLDER -> FfiDriveKind.LOCAL_FOLDER
}

private fun FfiItemKind.toDomain(): ItemKind = when (this) {
    FfiItemKind.FILE -> ItemKind.FILE
    FfiItemKind.AUDIO -> ItemKind.AUDIO
    FfiItemKind.IMAGE -> ItemKind.IMAGE
    FfiItemKind.VIDEO -> ItemKind.VIDEO
}

private fun ItemKind.toFfi(): FfiItemKind = when (this) {
    ItemKind.FILE -> FfiItemKind.FILE
    ItemKind.AUDIO -> FfiItemKind.AUDIO
    ItemKind.IMAGE -> FfiItemKind.IMAGE
    ItemKind.VIDEO -> FfiItemKind.VIDEO
}

private fun WorkloadKind.toFfi(): FfiWorkload = when (this) {
    WorkloadKind.INTERACTIVE_PLAYBACK -> FfiWorkload.INTERACTIVE_PLAYBACK
    WorkloadKind.USER_DOWNLOAD -> FfiWorkload.USER_DOWNLOAD
    WorkloadKind.CAMERA_BACKUP -> FfiWorkload.CAMERA_BACKUP
    WorkloadKind.OFFLINE_PLAYLIST_SYNC -> FfiWorkload.OFFLINE_PLAYLIST_SYNC
    WorkloadKind.MESH_LAN_TRANSFER -> FfiWorkload.MESH_LAN_TRANSFER
    WorkloadKind.MESH_BACKGROUND_HOST -> FfiWorkload.MESH_BACKGROUND_HOST
}

private fun VaultContextSummary.toFfi(): FfiVaultContext = FfiVaultContext(
    userId = userId.toULong(),
    connectionId = connectionId.toULong(),
    scope = if (scope == VaultScopeKind.MANAGED_DRIVE) FfiVaultScope.MANAGED_DRIVE else FfiVaultScope.CONNECTION,
)

private fun FfiVaultEnvelope.toSummary(): VaultEnvelopeSummary = VaultEnvelopeSummary(
    version = version.toInt(),
    salt = salt,
    iterations = iterations.toInt(),
    password = KeyWrapSummary(password.iv, password.ciphertext),
    recovery = KeyWrapSummary(recovery.iv, recovery.ciphertext),
)

private fun VaultEnvelopeSummary.toFfi(): FfiVaultEnvelope = FfiVaultEnvelope(
    version = version.toUInt(),
    salt = salt,
    iterations = iterations.toUInt(),
    password = FfiKeyWrap(password.iv, password.ciphertext),
    recovery = FfiKeyWrap(recovery.iv, recovery.ciphertext),
)

private fun FfiMetadataEnvelope.toSummary(): MetadataEnvelopeSummary = MetadataEnvelopeSummary(
    version = version.toInt(),
    salt = salt,
    iv = iv,
    ciphertext = ciphertext,
)

private fun MetadataEnvelopeSummary.toFfi(): FfiMetadataEnvelope = FfiMetadataEnvelope(
    version = version.toUInt(),
    salt = salt,
    iv = iv,
    ciphertext = ciphertext,
)

private fun FfiDrive.toSummary(): DriveSummary = DriveSummary(
    id = id,
    kind = kind.toDomain(),
    label = label,
    sessionLabel = sessionLabel,
    keystoreAlias = keystoreAlias,
    telegramPeerId = telegramPeerId,
    proxyUrl = proxyUrl,
    enabled = enabled,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun DriveSummary.toFfi(): FfiDrive = FfiDrive(
    id = id,
    kind = kind.toFfi(),
    label = label,
    sessionLabel = sessionLabel,
    keystoreAlias = keystoreAlias,
    telegramPeerId = telegramPeerId,
    proxyUrl = proxyUrl,
    enabled = enabled,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun FfiFolder.toSummary(): FolderSummary = FolderSummary(
    id = id,
    driveId = driveId,
    parentId = parentId,
    name = name,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun FolderSummary.toFfi(): FfiFolder = FfiFolder(
    id = id,
    driveId = driveId,
    parentId = parentId,
    name = name,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
)

private fun FfiItem.toSummary(): ItemSummary = ItemSummary(
    id = id,
    driveId = driveId,
    folderId = folderId,
    kind = kind.toDomain(),
    name = name,
    mimeType = mimeType,
    sizeBytes = sizeBytes.toLong(),
    sha256Hex = sha256Hex,
    isProtected = isProtected,
    favorite = favorite,
    rating = rating?.toInt(),
    playCount = playCount.toLong(),
    durationSecs = durationSecs?.toLong(),
    artist = artist,
    album = album,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
    trashedAtUnix = trashedAtUnix,
    protectedHeaderB64 = protectedHeaderB64,
    protectedMetadataJson = protectedMetadataJson,
)

private fun ItemSummary.toFfi(): FfiItem = FfiItem(
    id = id,
    driveId = driveId,
    folderId = folderId,
    kind = kind.toFfi(),
    name = name,
    mimeType = mimeType,
    sizeBytes = sizeBytes.coerceAtLeast(0L).toULong(),
    sha256Hex = sha256Hex,
    isProtected = isProtected,
    protectedHeaderB64 = protectedHeaderB64,
    protectedMetadataJson = protectedMetadataJson,
    remoteLocatorJson = null,
    favorite = favorite,
    rating = rating?.coerceIn(1, 5)?.toUByte(),
    playCount = playCount.coerceAtLeast(0L).toULong(),
    durationSecs = durationSecs?.coerceAtLeast(0L)?.toULong(),
    artist = artist,
    album = album,
    capturedAtUnix = null,
    createdAtUnix = createdAtUnix,
    updatedAtUnix = updatedAtUnix,
    trashedAtUnix = trashedAtUnix,
)

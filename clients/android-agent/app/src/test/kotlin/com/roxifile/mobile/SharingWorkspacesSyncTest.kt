package com.roxifile.mobile

import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.PlaybackSyncDecisionAction
import com.roxifile.mobile.core.ShareDeliveryContextSummary
import com.roxifile.mobile.core.ShareDeliveryPathKind
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.server.ApiConflictException
import com.roxifile.mobile.server.RoxiServerApiClient
import com.roxifile.mobile.state.RoxiAppController
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.BufferedInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference

@OptIn(ExperimentalCoroutinesApi::class)
class SharingWorkspacesSyncTest {

    @Test
    fun fourPathSharingPlannerAndChannelUriOverUniFfi() {
        val dir = Files.createTempDirectory("roxi-share-plan").toFile()
        try {
            val gw = UniFfiMobileCoreGateway(dir)

            val audioPlan = gw.planFourPathShare(
                ShareDeliveryContextSummary(
                    itemKind = ItemKind.AUDIO,
                    sizeBytes = 5_000_000L,
                    isProtected = false,
                    hasPublicChannelLocator = true,
                    hasLocalCachedBlob = true,
                    serverConnected = true,
                    hasSharingWriteScope = true,
                    hasCloudBridgeAvailable = true,
                    hasWebSession = true,
                    recipientOffline24x7 = false,
                    recipientHasRoxifileApp = true,
                ),
            )
            assertEquals(ShareDeliveryPathKind.CHANNEL_REFERENCE, audioPlan.recommended)
            assertFalse(audioPlan.e2eePreserved)
            assertTrue(audioPlan.honestScopeNote.contains("Android Doze"))

            val cloudPlan = gw.planFourPathShare(
                ShareDeliveryContextSummary(
                    itemKind = ItemKind.FILE,
                    sizeBytes = 20_000L,
                    isProtected = false,
                    hasPublicChannelLocator = false,
                    hasLocalCachedBlob = true,
                    serverConnected = true,
                    hasSharingWriteScope = true,
                    hasCloudBridgeAvailable = true,
                    hasWebSession = false,
                    recipientOffline24x7 = true,
                    recipientHasRoxifileApp = false,
                ),
            )
            assertEquals(ShareDeliveryPathKind.CLOUD_SHARE_BRIDGE, cloudPlan.recommended)
            assertTrue(
                cloudPlan.options.first { it.path == ShareDeliveryPathKind.CLOUD_SHARE_BRIDGE }.requiresExplicitOptIn,
            )

            val protPlan = gw.planFourPathShare(
                ShareDeliveryContextSummary(
                    itemKind = ItemKind.FILE,
                    sizeBytes = 900L,
                    isProtected = true,
                    hasPublicChannelLocator = true,
                    hasLocalCachedBlob = true,
                    serverConnected = false,
                    hasSharingWriteScope = false,
                    hasCloudBridgeAvailable = false,
                    hasWebSession = false,
                    recipientOffline24x7 = false,
                    recipientHasRoxifileApp = true,
                ),
            )
            assertEquals(ShareDeliveryPathKind.DIRECT_MESH_P2P, protPlan.recommended)
            assertTrue(protPlan.e2eePreserved)
            assertFalse(protPlan.options.first { it.path == ShareDeliveryPathKind.CHANNEL_REFERENCE }.available)

            val uri = gw.buildChannelReferenceUri("@roximusic", 77L, "Tehran Mix #2").getOrThrow()
            val target = gw.parseChannelReferenceUri(uri).getOrThrow()
            assertEquals("@roximusic", target.peer)
            assertEquals(77L, target.messageId)
            assertEquals("Tehran Mix #2", target.title)
            assertTrue(gw.parseChannelReferenceUri("roxifile://lan?addr=1.2.3.4:10&id=1&secret=abc").isFailure)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun modeBServerClientSharingWorkspacesPlaylistsAndPlaybackConflict() {
        val playbackRev = AtomicLong(1L)
        val server = startLoopbackApiServer { method, path, body ->
            when {
                method == "GET" && path == "/api/v1/openapi.json" ->
                    200 to """{"openapi":"3.1.0","info":{"title":"RoxiFile API","version":"1.0.0"},"paths":{}}"""
                method == "GET" && path == "/api/v1/files" -> 200 to """{"data":[{"id":"1"}]}"""
                method == "GET" && path == "/api/v1/directories" -> 200 to """{"data":[]}"""
                method == "GET" && path == "/api/v1/connections" -> 200 to """{"data":[]}"""
                method == "GET" && path == "/api/v1/sharing/links" ->
                    200 to """{"data":[{"id":"10","target_kind":"file","target_id":"1","audience":"public","has_password":false,"allow_download":true,"download_count":0}]}"""
                method == "POST" && path == "/api/v1/sharing/links" ->
                    201 to """{"link":{"id":"11","target_kind":"file","target_id":"1","audience":"public","has_password":false,"allow_download":true,"download_count":0},"token":"tok_abc"}"""
                method == "DELETE" && path == "/api/v1/sharing/links/11" ->
                    200 to """{"id":"11","target_kind":"file","target_id":"1","audience":"public","has_password":false,"allow_download":true,"download_count":0,"revoked_at_unix":"1700000001"}"""
                method == "GET" && path == "/api/v1/sharing/incoming" ->
                    200 to """{"data":[{"id":"20","owner_id":"2","target_kind":"file","target_id":"5","audience":"recipient","allow_download":true,"has_password":false,"download_count":0}]}"""
                method == "POST" && path == "/api/v1/sharing/links/20/save" ->
                    201 to """{"id":"99","share_link_id":"20","source_owner_id":"2","source_file_id":"5","copied_name":"mine.txt","size_bytes":"42","expected_sha256":"${"a".repeat(64)}","status":"pending"}"""
                method == "GET" && path == "/api/v1/sharing/requests" -> 200 to """{"data":[]}"""
                method == "POST" && path == "/api/v1/sharing/requests" ->
                    201 to """{"request":{"id":"30","name":"Drop","has_password":false,"submission_count":0,"used_bytes":"0"},"token":"req_tok"}"""
                method == "GET" && path == "/api/v1/sharing/encrypted-grants" -> 200 to """{"outgoing":[],"incoming":[]}"""
                method == "GET" && path == "/api/v1/sharing/trusted-recipients" ->
                    200 to """{"data":[{"id":"5","recipient_user_id":"3","recipient_device_id":"7","fingerprint":"${"b".repeat(64)}","label":"Peer Phone"}]}"""
                method == "GET" && path == "/api/v1/workspaces" ->
                    200 to """{"data":[{"id":"40","name":"Family","description":"Home","encrypted":false,"role":"owner","unread_count":1}]}"""
                method == "GET" && path == "/api/v1/workspaces/40" ->
                    200 to """{"id":"40","name":"Family","description":"Home","encrypted":false,"actor_id":"1","role":"owner","unread_count":0,"members":[{"user_id":"1","name":"Owner","email":"o@example.com","role":"owner"}],"invitations":[],"items":[],"comments":[{"id":"1","author_user_id":"1","body":"hi","created_at_unix":"1700000000"}],"activity":[]}"""
                method == "POST" && path == "/api/v1/workspaces/40/comments" ->
                    201 to """{"id":"2","author_user_id":"1","body":"hello","created_at_unix":"1700000002"}"""
                method == "POST" && path == "/api/v1/workspaces/40/read" ->
                    200 to """{"last_read_activity_id":5}"""
                method == "GET" && path == "/api/v1/media/playlists" ->
                    200 to """{"data":[{"id":"50","owner_id":"1","name":"Roadtrip","description":"","kind":"manual","visibility":"public","collaborative":true,"allow_guest_playback":false,"allow_contributor_copy":true,"encrypted":false,"follower_count":3,"like_count":4,"track_count":2,"tags":["mix"]}]}"""
                method == "GET" && path.startsWith("/api/v1/media/playlists/discover") ->
                    200 to """{"data":[{"id":"50","owner_id":"1","name":"Roadtrip","description":"","kind":"manual","visibility":"public","collaborative":true,"allow_guest_playback":false,"allow_contributor_copy":true,"encrypted":false,"follower_count":3,"like_count":4,"track_count":2,"tags":["mix"]}]}"""
                method == "POST" && path == "/api/v1/media/playlists/50/follow" -> 200 to """{"active":true,"count":4}"""
                method == "POST" && path == "/api/v1/media/playlists/50/like" -> 200 to """{"active":true,"count":5}"""
                method == "GET" && path.startsWith("/api/v1/sync/changes") ->
                    200 to """{"changes":[{"kind":"file","id":"1","name":"doc.pdf","size_bytes":"128","sha256":"${"c".repeat(64)}","metadata_revision":"1","trashed":false,"updated_at_unix":1700000050}],"next_cursor_unix":1700000050,"active_devices":2,"conflict_policy":"server_revision_fenced"}"""
                method == "GET" && path == "/api/v1/sync/playback" ->
                    200 to """{"state":{"track_identity":"trk:1","position_ms":12000,"queue_identities":["trk:1"],"device_label":"Web","revision":${playbackRev.get()},"updated_at_unix":2000000000}}"""
                method == "PUT" && path == "/api/v1/sync/playback" -> {
                    val req = JSONObject(body)
                    val expected = req.optLong("expected_revision", -1L)
                    if (expected != playbackRev.get()) {
                        409 to """{"message":"Playback sync revision conflict"}"""
                    } else {
                        val next = playbackRev.incrementAndGet()
                        200 to """{"state":{"track_identity":"${req.optString("track_identity")}","position_ms":${req.optLong("position_ms")},"queue_identities":["trk:1"],"device_label":"${req.optString("device_label")}","revision":$next,"updated_at_unix":2000000100}}"""
                    }
                }
                else -> 404 to """{"message":"Not found: $method $path"}"""
            }
        }
        try {
            val url = server.baseUrl
            val tok = "rxk_test_token_123456"

            val snap = RoxiServerApiClient.connectAndSnapshot(url, tok).getOrThrow()
            assertEquals(1, snap.playlistsCount)
            assertEquals(1L, snap.playbackRevision)
            assertTrue("media:read" in snap.grantedScopes)

            val created = RoxiServerApiClient.createShareLink(url, tok, "file", 1L, "public").getOrThrow()
            assertEquals("tok_abc", created.token)
            assertNotNull(RoxiServerApiClient.revokeShareLink(url, tok, "11").getOrThrow().revokedAtUnix)
            assertEquals("mine.txt", RoxiServerApiClient.saveSharedFileToLibrary(url, tok, "20", "mine.txt").getOrThrow().copiedName)
            assertEquals("req_tok", RoxiServerApiClient.createFileRequest(url, tok, "Drop", 5).getOrThrow().token)
            assertEquals(1, RoxiServerApiClient.listTrustedRecipients(url, tok).getOrThrow().size)
            assertEquals(1, RoxiServerApiClient.getWorkspaceDetail(url, tok, "40").getOrThrow().comments.size)
            assertEquals(5L, RoxiServerApiClient.markWorkspaceRead(url, tok, "40").getOrThrow())
            assertEquals(1, RoxiServerApiClient.discoverPublicPlaylists(url, tok, "Road").getOrThrow().size)
            assertTrue(RoxiServerApiClient.togglePlaylistFollow(url, tok, "50").getOrThrow().active)
            assertTrue(RoxiServerApiClient.togglePlaylistLike(url, tok, "50").getOrThrow().active)

            val staleErr = RoxiServerApiClient.pushPlaybackSyncState(
                url, tok, "trk:stale", 500L, listOf("trk:stale"), "Android", expectedRevision = 0L,
            ).exceptionOrNull()
            assertTrue(staleErr is ApiConflictException)

            val okPush = RoxiServerApiClient.pushPlaybackSyncState(
                url, tok, "trk:new", 9000L, listOf("trk:1"), "Android", expectedRevision = 1L,
            ).getOrThrow()
            assertEquals(2L, okPush.revision)
        } finally {
            server.stop()
        }
    }

    @Test
    fun controllerSyncDeltaReconcileAndNonDestructiveDisconnect() = runTest {
        val dir = Files.createTempDirectory("roxi-ctrl-sync").toFile()
        val server = startLoopbackApiServer { method, path, _ ->
            when {
                method == "GET" && path.startsWith("/api/v1/sync/changes") ->
                    200 to """{"changes":[{"kind":"file","id":"42","name":"synced.pdf","size_bytes":"256","sha256":"${"d".repeat(64)}","metadata_revision":"2","trashed":false,"updated_at_unix":1700001000}],"next_cursor_unix":1700001000,"active_devices":2,"conflict_policy":"server_revision_fenced"}"""
                method == "GET" && path == "/api/v1/sync/playback" ->
                    200 to """{"state":{"track_identity":"trk:cloud:9","position_ms":44000,"queue_identities":["trk:cloud:9"],"device_label":"Desktop","revision":5,"updated_at_unix":2000000500}}"""
                else -> 404 to """{}"""
            }
        }
        try {
            val dispatcher = StandardTestDispatcher(testScheduler)
            val secrets = HashMap<String, ByteArray>()
            val gw = UniFfiMobileCoreGateway(dir)
            gw.upsertDrive(
                DriveSummary(
                    id = "drv_keep",
                    kind = DriveKind.LOCAL_FOLDER,
                    label = "Keep Me",
                    sessionLabel = "RoxiFile Mobile",
                    keystoreAlias = "alias_keep",
                    telegramPeerId = null,
                    proxyUrl = null,
                    enabled = true,
                    createdAtUnix = 1L,
                    updatedAtUnix = 1L,
                ),
            )
            secrets["roxi_mode_b_api_token"] = "rxk_sync_test_token_123".toByteArray(Charsets.UTF_8)
            gw.saveServerLink(server.baseUrl, "u_1", "roxi_mode_b_api_token")

            val ctrl = RoxiAppController(
                gateway = gw,
                scope = this,
                ioDispatcher = dispatcher,
                hasSecret = { it in secrets },
                readSecret = { secrets[it]?.copyOf() },
                saveSecret = { k, v -> secrets[k] = v.copyOf() },
                deleteSecret = { secrets.remove(it) },
                initialOnboardingCompleted = true,
            )
            ctrl.bootstrap()
            advanceUntilIdle()

            ctrl.syncCrossDeviceNow("UnitTest Phone")
            advanceUntilIdle()

            val synced = ctrl.uiState.value.crossDeviceSync
            assertEquals(1700001000L, synced.catalogCursorUnix)
            assertEquals(1, synced.mirroredItemCount)
            assertEquals(5L, synced.playbackRevision)
            val pb = gw.loadPlaybackState()
            assertEquals("trk:cloud:9", pb?.currentItemId)
            assertEquals(44000L, pb?.positionMs)

            // Disconnect wipes remote mirror, sync cursor, and token secret while preserving local drive.
            ctrl.disconnectServerLink()
            advanceUntilIdle()
            assertNull(ctrl.uiState.value.serverLink)
            assertFalse("roxi_mode_b_api_token" in secrets)
            assertEquals(0, gw.listRemoteCatalogMirror(true).size)
            assertEquals(0L, gw.loadSyncCursor().catalogCursorUnix)
            assertEquals(1, gw.listDrives().size)
            assertEquals(PlaybackSyncDecisionAction.UP_TO_DATE, gw.reconcilePlaybackResume("trk:cloud:9", 44000L, listOf("trk:cloud:9"), 0L, 0L).action)
        } finally {
            server.stop()
            dir.deleteRecursively()
        }
    }

    private class LoopbackApiServer(
        private val socket: ServerSocket,
        private val running: AtomicBoolean,
        private val thread: Thread,
    ) {
        val baseUrl: String = "http://127.0.0.1:${socket.localPort}"
        fun stop() {
            running.set(false)
            runCatching { socket.close() }
            thread.join(2000)
        }
    }

    private fun startLoopbackApiServer(handler: (method: String, path: String, body: String) -> Pair<Int, String>): LoopbackApiServer {
        val socket = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
        val running = AtomicBoolean(true)
        val thread = Thread {
            while (running.get()) {
                val client: Socket = runCatching { socket.accept() }.getOrNull() ?: break
                try {
                    client.soTimeout = 3000
                    val inp = BufferedInputStream(client.getInputStream())
                    val headerBytes = ArrayList<Byte>()
                    while (headerBytes.size < 16_384) {
                        val b = inp.read()
                        if (b == -1) break
                        headerBytes.add(b.toByte())
                        val n = headerBytes.size
                        if (n >= 4 &&
                            headerBytes[n - 4] == '\r'.code.toByte() &&
                            headerBytes[n - 3] == '\n'.code.toByte() &&
                            headerBytes[n - 2] == '\r'.code.toByte() &&
                            headerBytes[n - 1] == '\n'.code.toByte()
                        ) {
                            break
                        }
                    }
                    val headerText = String(headerBytes.toByteArray(), Charsets.UTF_8)
                    val lines = headerText.split("\r\n")
                    val reqParts = lines.firstOrNull().orEmpty().split(" ")
                    val method = reqParts.getOrNull(0).orEmpty()
                    val path = reqParts.getOrNull(1).orEmpty()
                    val contentLength = lines.firstOrNull { it.startsWith("Content-Length:", ignoreCase = true) }
                        ?.substringAfter(':')?.trim()?.toIntOrNull() ?: 0
                    val bodyBytes = ByteArray(contentLength)
                    var read = 0
                    while (read < contentLength) {
                        val n = inp.read(bodyBytes, read, contentLength - read)
                        if (n <= 0) break
                        read += n
                    }
                    val body = String(bodyBytes, 0, read, Charsets.UTF_8)
                    val (code, respBody) = handler(method, path, body)
                    val respBytes = respBody.toByteArray(Charsets.UTF_8)
                    val reason = when (code) {
                        200 -> "OK"
                        201 -> "Created"
                        404 -> "Not Found"
                        409 -> "Conflict"
                        else -> "Status"
                    }
                    val head = "HTTP/1.1 $code $reason\r\nContent-Type: application/json\r\nContent-Length: ${respBytes.size}\r\nConnection: close\r\n\r\n"
                    client.getOutputStream().write(head.toByteArray(Charsets.UTF_8))
                    client.getOutputStream().write(respBytes)
                    client.getOutputStream().flush()
                } catch (_: Exception) {
                } finally {
                    runCatching { client.close() }
                }
            }
        }.apply {
            isDaemon = true
            start()
        }
        val unused = AtomicReference<Unit>()
        unused.get()
        return LoopbackApiServer(socket, running, thread)
    }
}

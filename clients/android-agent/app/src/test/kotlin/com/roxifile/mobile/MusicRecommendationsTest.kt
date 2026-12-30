package com.roxifile.mobile

import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.media.ListeningSession
import com.roxifile.mobile.state.RoxiAppController
import org.json.JSONObject
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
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
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicBoolean

@OptIn(ExperimentalCoroutinesApi::class)
class MusicRecommendationsTest {

    @Test
    fun listeningCountsPlaybackAcrossPausesWithoutCountingRestoredPositionOrSeeks() {
        val session = ListeningSession("track", 18)
        assertNull(session.finish(110_000L))
        session.playingChanged(true, 110_000L)
        session.playingChanged(false, 111_000L)
        session.seek(111_000L, 120_000L)
        session.playingChanged(true, 120_000L)
        session.seek(121_000L, 170_000L)
        assertEquals(2L, session.finish(170_500L))
        val replay = ListeningSession("track", 18)
        replay.playingChanged(true, 0)
        assertEquals(170L, replay.finish(170_000L))
    }

    @Test
    fun onDeviceMixesEarlySkipPenaltyAndRoxif001ExclusionOverUniFfi() {
        val dir = Files.createTempDirectory("roxi-rec-local").toFile()
        try {
            val gw = UniFfiMobileCoreGateway(dir)
            gw.upsertDrive(
                DriveSummary(
                    id = "drv_m",
                    kind = DriveKind.LOCAL_FOLDER,
                    label = "Music",
                    sessionLabel = "RoxiFile Mobile",
                    keystoreAlias = "alias_m",
                    telegramPeerId = null,
                    proxyUrl = null,
                    enabled = true,
                    createdAtUnix = 100L,
                    updatedAtUnix = 100L,
                ),
            )
            val mk = { id: String, name: String, artist: String, fav: Boolean, rating: Int?, prot: Boolean ->
                ItemSummary(
                    id = id,
                    driveId = "drv_m",
                    folderId = null,
                    kind = ItemKind.AUDIO,
                    name = name,
                    mimeType = if (prot) "application/x-roxifile-encrypted" else "audio/mpeg",
                    sizeBytes = 1024L,
                    sha256Hex = "aa".repeat(32),
                    isProtected = prot,
                    favorite = fav,
                    rating = rating,
                    playCount = 0L,
                    durationSecs = 200L,
                    artist = artist,
                    album = null,
                    createdAtUnix = 100L,
                    updatedAtUnix = 100L,
                    trashedAtUnix = null,
                )
            }
            gw.upsertItem(mk("t_fav", "Drift.mp3", "Tycho", true, 5, false))
            gw.upsertItem(mk("t_skip", "Noise.mp3", "SkipMe", false, 2, false))
            gw.upsertItem(mk("t_prot", "vault.roxif", "Hidden", true, 5, true))
            gw.setItemTags("t_fav", listOf("Ambient"))
            gw.setItemTags("t_prot", listOf("VaultOnly"))

            val evDone = gw.recordListeningEvent("t_fav", 180L, 200L, 20)
            assertTrue(evDone.completed)
            assertFalse(evDone.skippedEarly)

            val evSkip = gw.recordListeningEvent("t_skip", 1L, 200L, 20)
            assertFalse(evSkip.completed)
            assertTrue(evSkip.skippedEarly)

            val mixes = gw.computeOnDeviceMixes(20, 10)
            val roxiMix = mixes.first { it.kind == "roxi_mix" }
            assertEquals("t_fav", roxiMix.tracks.first().itemId)
            assertFalse(roxiMix.tracks.any { it.itemId == "t_prot" })

            val signals = gw.buildPseudonymousTasteSignals(20)
            assertEquals(2, signals.size)
            assertTrue(signals.all { it.fingerprintHex.matches(Regex("[0-9a-f]{64}")) })
            assertTrue(signals.all { it.completionRatioBp == 10_000 })
            assertTrue(runCatching { gw.recordListeningEvent("t_prot", 180L, 200L, 20) }.isFailure)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun consentGatedTasteSyncWithdrawAndNonDestructiveDisconnectPreserveLayer1() = runTest {
        val dir = Files.createTempDirectory("roxi-rec-cloud").toFile()
        val consentGranted = AtomicBoolean(false)
        val submitted = CopyOnWriteArrayList<String>()
        val server = startLoopbackApiServer { method, path, body ->
            when {
                method == "GET" && path.startsWith("/api/v1/media/recommendations") -> {
                    val granted = consentGranted.get()
                    val clusters = if (granted) {
                        """[{"label":"Jazz","contributor_count":3}]"""
                    } else {
                        "[]"
                    }
                    200 to """{"taste_consent_granted":$granted,"taste_signal_count":${if (granted) 1 else 0},"collaborative_clusters":$clusters,"curator_playlists":[{"playlist":{"id":"9","owner_id":"2","name":"Night Mix","description":"","kind":"manual","visibility":"public","collaborative":false,"allow_guest_playback":true,"allow_contributor_copy":true,"encrypted":false,"follower_count":4,"like_count":7,"track_count":3,"tags":["ambient"]},"curator_name":"Curator","match_score":110,"matched_tags":["ambient"],"copy_authorized_tracks":2}],"privacy_notice":"ok"}"""
                }
                method == "POST" && path == "/api/v1/media/recommendations/taste-signals" -> {
                    submitted.add(body)
                    if (!consentGranted.get()) {
                        403 to """{"message":"Grant music taste insights consent first."}"""
                    } else {
                        200 to """{"consent_granted":true,"signal_count":2}"""
                    }
                }
                method == "DELETE" && path == "/api/v1/media/recommendations/taste-signals" -> {
                    consentGranted.set(false)
                    200 to """{"consent_granted":false,"signal_count":0}"""
                }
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
                    label = "Local",
                    sessionLabel = "RoxiFile Mobile",
                    keystoreAlias = "alias_keep",
                    telegramPeerId = null,
                    proxyUrl = null,
                    enabled = true,
                    createdAtUnix = 1L,
                    updatedAtUnix = 1L,
                ),
            )
            gw.upsertItem(
                ItemSummary(
                    id = "t_1",
                    driveId = "drv_keep",
                    folderId = null,
                    kind = ItemKind.AUDIO,
                    name = "Horizon.mp3",
                    mimeType = "audio/mpeg",
                    sizeBytes = 512L,
                    sha256Hex = "bb".repeat(32),
                    isProtected = false,
                    favorite = true,
                    rating = 5,
                    playCount = 2L,
                    durationSecs = 180L,
                    artist = "Tycho",
                    album = null,
                    createdAtUnix = 1L,
                    updatedAtUnix = 1L,
                    trashedAtUnix = null,
                ),
            )
            gw.setItemTags("t_1", listOf("ambient"))
            secrets["roxi_mode_b_api_token"] = "rxk_rec_test_token_1234".toByteArray(Charsets.UTF_8)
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
            assertTrue(ctrl.uiState.value.recommendations.onDeviceMixes.isNotEmpty())

            // A disabled purpose must stop the upload before it reaches the server.
            ctrl.refreshCloudRecommendations()
            advanceUntilIdle()
            val offRec = ctrl.uiState.value.recommendations.cloudRecommendations
            assertNotNull(offRec)
            assertFalse(offRec!!.tasteConsentGranted)
            assertTrue(offRec.collaborativeClusters.isEmpty())
            assertEquals(1, offRec.curatorPlaylists.size)

            ctrl.syncOptInTasteSignals()
            advanceUntilIdle()
            assertTrue(ctrl.uiState.value.recommendations.lastStatus?.contains("consent", ignoreCase = true) == true)

            assertTrue(submitted.isEmpty())
            // Consent ON -> sync succeeds and populates Layer 2 clusters.
            consentGranted.set(true)
            ctrl.syncOptInTasteSignals()
            advanceUntilIdle()
            val onRec = ctrl.uiState.value.recommendations.cloudRecommendations
            assertTrue(onRec!!.tasteConsentGranted)
            assertEquals("Jazz", onRec.collaborativeClusters.single().label)
            val sent = JSONObject(submitted.single())
            assertEquals(setOf("signals"), sent.keys().asSequence().toSet())
            val signals = sent.getJSONArray("signals")
            assertEquals(2, signals.length())
            repeat(signals.length()) { index ->
                val item = signals.getJSONObject(index)
                assertEquals(setOf("fingerprint_hex", "play_weight", "completion_ratio_bp"), item.keys().asSequence().toSet())
                assertTrue(item.getString("fingerprint_hex").matches(Regex("[0-9a-f]{64}")))
            }

            // Revocation on the web must invalidate the cached grant before another POST.
            consentGranted.set(false)
            ctrl.syncOptInTasteSignals()
            advanceUntilIdle()
            assertEquals(1, submitted.size)
            assertNull(ctrl.uiState.value.recommendations.cloudRecommendations)
            consentGranted.set(true)
            ctrl.refreshCloudRecommendations()
            advanceUntilIdle()

            // Withdraw clears consent & Layer 2 while keeping Layer 3.
            ctrl.withdrawOptInTasteSignals()
            advanceUntilIdle()
            val afterWithdraw = ctrl.uiState.value.recommendations.cloudRecommendations
            assertFalse(afterWithdraw!!.tasteConsentGranted)
            assertTrue(afterWithdraw.collaborativeClusters.isEmpty())
            assertEquals(1, afterWithdraw.curatorPlaylists.size)

            // Disconnect clears cloudRecommendations while preserving Layer 1 on-device mixes!
            ctrl.disconnectServerLink()
            advanceUntilIdle()
            assertNull(ctrl.uiState.value.recommendations.cloudRecommendations)
            assertTrue(ctrl.uiState.value.recommendations.onDeviceMixes.isNotEmpty())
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
                    val body = inp.readNBytes(contentLength).toString(Charsets.UTF_8)
                    val (code, respBody) = handler(method, path, body)
                    val respBytes = respBody.toByteArray(Charsets.UTF_8)
                    val head = "HTTP/1.1 $code Status\r\nContent-Type: application/json\r\nContent-Length: ${respBytes.size}\r\nConnection: close\r\n\r\n"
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
        return LoopbackApiServer(socket, running, thread)
    }
}

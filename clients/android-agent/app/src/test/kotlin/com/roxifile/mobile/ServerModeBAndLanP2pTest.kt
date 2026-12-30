package com.roxifile.mobile

import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.mesh.LanTransferLinkParser
import com.roxifile.mobile.server.RoxiServerApiClient
import com.roxifile.mobile.state.RoxiAppController
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.roxifile_mobile_core.FfiPlatform
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.file.Files
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

class ServerModeBAndLanP2pTest {
    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    @Test
    fun lanLinkParserRoundtripRedactionAndRejection() {
        val secret = "AbCdEfGhIjKlMnOpQrStUvWx123456"
        val link = LanTransferLinkParser.build("192.168.1.42", 41820, 777L, secret)
        val parsed = LanTransferLinkParser.parse(link)
        assertNotNull(parsed)
        assertEquals("192.168.1.42:41820", parsed!!.peerAddr)
        assertEquals("192.168.1.42", parsed.host)
        assertEquals(41820, parsed.port)
        assertEquals(777L, parsed.transferId)
        assertEquals(secret, parsed.ticketSecret)

        val redacted = LanTransferLinkParser.redactForLog(link)
        assertFalse(redacted.contains(secret))
        assertTrue(redacted.contains("secret=[REDACTED]"))

        assertNull(LanTransferLinkParser.parse("roxifile://pair?server=http://127.0.0.1&code=rxp_1234567890123456"))
        assertNull(LanTransferLinkParser.parse("roxifile://lan?addr=127.0.0.1:99999&id=1&secret=$secret"))
        assertNull(LanTransferLinkParser.parse("roxifile://lan?addr=127.0.0.1:41820&id=1&secret=short"))
    }

    @Test
    fun directLanP2pTransferRoundtripAndBadTicketOverUniFfi() {
        val tempDir = Files.createTempDirectory("roxi-lan-p2p-test").toFile()
        try {
            val coreDir = File(tempDir, "core").apply { mkdirs() }
            val inboxDir = File(tempDir, "inbox").apply { mkdirs() }
            val sourceDir = File(tempDir, "source").apply { mkdirs() }
            val gateway = UniFfiMobileCoreGateway(coreDir, 4L * 1024L * 1024L, FfiPlatform.ANDROID)

            assertTrue(gateway.lanDetectIpHint().isNotBlank())
            val payload = ByteArray(160 * 1024 + 13) { idx -> (idx % 241).toByte() }
            val expectedSha = sha256(payload)
            File(sourceDir, "video.bin").writeBytes(payload)

            val receiver = gateway.startLanReceiver(inboxDir, bindPort = 0)
            try {
                val info = receiver.info
                assertTrue(info.port in 1..65535)
                val out = gateway.lanSendFileDirect(
                    peerAddr = "127.0.0.1:${info.port}",
                    transferId = info.transferId,
                    ticketSecret = info.ticketSecret,
                    sourceDir = sourceDir,
                    sourceRelPath = "video.bin",
                    destRelPath = "lan-video.bin",
                    expectedSha256 = expectedSha,
                )
                assertEquals(payload.size.toLong(), out.bytesTransferred)
                assertEquals(expectedSha, out.sha256Hex)
                assertArrayEquals(payload, File(inboxDir, "lan-video.bin").readBytes())

                assertTrue(
                    runCatching {
                        gateway.lanSendFileDirect(
                            peerAddr = "127.0.0.1:${info.port}",
                            transferId = info.transferId,
                            ticketSecret = "invalid_ticket_secret_987654321",
                            sourceDir = sourceDir,
                            sourceRelPath = "video.bin",
                            destRelPath = "blocked.bin",
                            expectedSha256 = expectedSha,
                        )
                    }.isFailure,
                )
                assertFalse(File(inboxDir, "blocked.bin").exists())
            } finally {
                receiver.stop()
            }
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun modeBServerConnectPartialScopesRevoked401AndNonDestructiveDisconnect() = runTest {
        assertTrue(RoxiServerApiClient.normalizeServerUrl("https://cloud.example.org/").isSuccess)
        assertTrue(RoxiServerApiClient.normalizeServerUrl("http://127.0.0.1:8000").isSuccess)
        assertTrue(RoxiServerApiClient.normalizeServerUrl("http://public.example.org").isFailure)
        assertTrue(RoxiServerApiClient.normalizeServerUrl("https://user:pass@cloud.example.org").isFailure)
        assertTrue(RoxiServerApiClient.validateTokenFormat("rxk_valid_token_123456").isSuccess)
        assertTrue(RoxiServerApiClient.validateTokenFormat("bad_prefix_123456").isFailure)

        val validToken = "rxk_live_scoped_token_abcdef"
        val running = AtomicBoolean(true)
        val socketServer = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
        val serverThread = thread(isDaemon = true, name = "roxi-mode-b-mock") {
            while (running.get()) {
                val client = runCatching { socketServer.accept() }.getOrNull() ?: break
                runCatching {
                    client.use { sock ->
                        val reader = BufferedReader(InputStreamReader(sock.getInputStream(), Charsets.UTF_8))
                        val requestLine = reader.readLine() ?: return@use
                        val path = requestLine.split(' ').getOrNull(1)?.substringBefore('?').orEmpty()
                        var authHeader: String? = null
                        while (true) {
                            val line = reader.readLine() ?: break
                            if (line.isEmpty()) break
                            if (line.startsWith("Authorization:", ignoreCase = true)) {
                                authHeader = line.substringAfter(':').trim()
                            }
                        }
                        val okAuth = authHeader == "Bearer $validToken"
                        val (status, reason, body) = when {
                            path == "/api/v1/openapi.json" -> Triple(
                                200,
                                "OK",
                                """{"openapi":"3.1.0","info":{"title":"RoxiFile REST API","version":"1.0.0"}}""",
                            )
                            !okAuth -> Triple(401, "Unauthorized", "{}")
                            path == "/api/v1/files" -> Triple(200, "OK", """{"data":[{"id":"1"},{"id":"2"}]}""")
                            path == "/api/v1/directories" -> Triple(200, "OK", """{"data":[{"id":"10"}]}""")
                            path == "/api/v1/connections" -> Triple(200, "OK", """{"data":[{"id":"5"}]}""")
                            path == "/api/v1/sharing/links" -> Triple(403, "Forbidden", """{"message":"missing sharing:read"}""")
                            path == "/api/v1/workspaces" -> Triple(200, "OK", """{"data":[{"id":"w1"},{"id":"w2"},{"id":"w3"}]}""")
                            path == "/api/v1/sync/changes" -> Triple(200, "OK", """{"cursor":42,"changes":[]}""")
                            else -> Triple(404, "Not Found", "{}")
                        }
                        val bodyBytes = body.toByteArray(Charsets.UTF_8)
                        val headers = "HTTP/1.1 $status $reason\r\nContent-Type: application/json\r\nContent-Length: ${bodyBytes.size}\r\nConnection: close\r\n\r\n"
                        sock.getOutputStream().apply {
                            write(headers.toByteArray(Charsets.US_ASCII))
                            write(bodyBytes)
                            flush()
                        }
                    }
                }
            }
        }

        val tempDir = Files.createTempDirectory("roxi-mode-b-test").toFile()
        try {
            val baseUrl = "http://127.0.0.1:${socketServer.localPort}"
            val revoked = RoxiServerApiClient.connectAndSnapshot(baseUrl, "rxk_revoked_token_000000")
            assertTrue(revoked.isFailure)
            assertTrue(revoked.exceptionOrNull()!!.message!!.contains("401"))

            val snapshot = RoxiServerApiClient.connectAndSnapshot(baseUrl, validToken).getOrThrow()
            assertEquals("RoxiFile REST API", snapshot.apiTitle)
            assertEquals(2, snapshot.filesCount)
            assertEquals(1, snapshot.directoriesCount)
            assertEquals(1, snapshot.connectionsCount)
            assertEquals(3, snapshot.workspacesCount)
            assertEquals(42L, snapshot.syncRevision)
            assertTrue(snapshot.grantedScopes.containsAll(setOf("files:read", "workspaces:read", "sync:read")))
            assertTrue(snapshot.deniedScopes.contains("sharing:read"))

            // Verify controller persists Mode B link in secret store & non-destructively disconnects.
            val dispatcher = StandardTestDispatcher(testScheduler)
            val gateway = UniFfiMobileCoreGateway(tempDir, 2L * 1024L * 1024L, FfiPlatform.ANDROID)
            val secrets = mutableMapOf<String, ByteArray>()
            val controller = RoxiAppController(
                gateway = gateway,
                scope = this,
                ioDispatcher = dispatcher,
                hasSecret = { alias -> secrets.containsKey(alias) },
                saveSecret = { alias, bytes -> secrets[alias] = bytes.copyOf() },
                deleteSecret = { alias -> secrets.remove(alias) },
            )
            controller.bootstrap()
            advanceUntilIdle()
            controller.addDrive(DriveKind.LOCAL_FOLDER, "My Phone", null, null, null)
            advanceUntilIdle()
            val localDriveId = controller.uiState.value.drives.single().id
            gateway.upsertItem(
                ItemSummary(
                    id = "local_keep",
                    driveId = localDriveId,
                    folderId = null,
                    kind = ItemKind.FILE,
                    name = "keep-me.txt",
                    mimeType = "text/plain",
                    sizeBytes = 10L,
                    sha256Hex = "00".repeat(32),
                    isProtected = false,
                    favorite = false,
                    rating = null,
                    playCount = 0L,
                    durationSecs = null,
                    artist = null,
                    album = null,
                    createdAtUnix = 1L,
                    updatedAtUnix = 1L,
                    trashedAtUnix = null,
                ),
            )

            controller.connectServerLink(
                serverUrl = baseUrl,
                userId = "api_token",
                tokenAlias = "roxi_mode_b_api_token",
                tokenBytes = validToken.toByteArray(Charsets.UTF_8),
                snapshot = snapshot,
            )
            advanceUntilIdle()
            assertNotNull(controller.uiState.value.serverLink)
            assertNotNull(controller.uiState.value.serverCloud.snapshot)
            assertTrue(secrets.containsKey("roxi_mode_b_api_token"))

            controller.disconnectServerLink()
            advanceUntilIdle()
            assertNull(controller.uiState.value.serverLink)
            assertNull(controller.uiState.value.serverCloud.snapshot)
            assertFalse(secrets.containsKey("roxi_mode_b_api_token"))
            assertEquals(1, controller.uiState.value.drives.size)
            assertEquals(1, gateway.listItems(localDriveId, null, false).size)
        } finally {
            running.set(false)
            runCatching { socketServer.close() }
            serverThread.join(1000)
            tempDir.deleteRecursively()
        }
    }
}

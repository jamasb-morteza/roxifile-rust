package com.roxifile.mobile

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.roxifile_mobile_core.FfiDrive
import uniffi.roxifile_mobile_core.FfiDriveKind
import uniffi.roxifile_mobile_core.FfiFolder
import uniffi.roxifile_mobile_core.FfiItem
import uniffi.roxifile_mobile_core.FfiItemKind
import uniffi.roxifile_mobile_core.FfiPlatform
import uniffi.roxifile_mobile_core.FfiPowerState
import uniffi.roxifile_mobile_core.FfiVaultContext
import uniffi.roxifile_mobile_core.FfiVaultScope
import uniffi.roxifile_mobile_core.FfiWorkload
import uniffi.roxifile_mobile_core.MobileCoreHandle
import uniffi.roxifile_mobile_core.mobileDeviceModel
import uniffi.roxifile_mobile_core.validateProxyRoute
import uniffi.roxifile_mobile_core.vaultCreate
import uniffi.roxifile_mobile_core.vaultDecryptFile
import uniffi.roxifile_mobile_core.vaultDecryptFilePath
import uniffi.roxifile_mobile_core.vaultEncryptFile
import uniffi.roxifile_mobile_core.vaultEncryptFilePath
import uniffi.roxifile_mobile_core.vaultVerifyUnlock
import java.nio.file.Files
import java.security.MessageDigest

class UniFfiMobileCoreTest {
    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    @Test
    fun deviceModelAndProxyValidationWorkAcrossJna() {
        assertEquals("RoxiFile Mobile", mobileDeviceModel())

        val socks = validateProxyRoute("socks5://127.0.0.1:1080")
        assertEquals("socks5", socks.kind)
        assertEquals("127.0.0.1", socks.host)
        assertEquals(1080.toUShort(), socks.port)
        assertFalse(socks.hasAuth)

        val http = validateProxyRoute("http://alice:secret@proxy.example:8080")
        assertEquals("http_connect", http.kind)
        assertTrue(http.hasAuth)

        assertTrue(runCatching { validateProxyRoute("direct") }.isFailure)
        assertTrue(runCatching { validateProxyRoute("ftp://127.0.0.1:21") }.isFailure)
    }

    @Test
    fun handleCrudSearchIsolationDisconnectAndVaultRoundTrip() {
        val tempDir = Files.createTempDirectory("roxi-uniffi-test").toFile()
        try {
            val handle = MobileCoreHandle.open(
                dataDir = tempDir.absolutePath,
                cacheBudgetBytes = (10L * 1024L * 1024L).toULong(),
                platform = FfiPlatform.ANDROID,
            )

            val drive = FfiDrive(
                id = "drv_1",
                kind = FfiDriveKind.PERSONAL_ACCOUNT,
                label = "Mobile TG",
                sessionLabel = "RoxiFile Mobile",
                keystoreAlias = "roxi_mobile_tg_1",
                telegramPeerId = "12345",
                proxyUrl = "socks5://127.0.0.1:1080",
                enabled = true,
                createdAtUnix = 100L,
                updatedAtUnix = 100L,
            )
            handle.upsertDrive(drive)
            assertEquals(1, handle.listDrives().size)

            handle.upsertFolder(
                FfiFolder(
                    id = "fld_1",
                    driveId = "drv_1",
                    parentId = null,
                    name = "Music",
                    createdAtUnix = 100L,
                    updatedAtUnix = 100L,
                ),
            )
            assertEquals(1, handle.listFolders("drv_1", null).size)

            val stdItem = FfiItem(
                id = "itm_std",
                driveId = "drv_1",
                folderId = "fld_1",
                kind = FfiItemKind.AUDIO,
                name = "Horizon.mp3",
                mimeType = "audio/mpeg",
                sizeBytes = 2048UL,
                sha256Hex = sha256("horizon".toByteArray()),
                isProtected = false,
                protectedHeaderB64 = null,
                protectedMetadataJson = null,
                remoteLocatorJson = null,
                favorite = false,
                rating = null,
                playCount = 0UL,
                durationSecs = 120UL,
                artist = "Roxi",
                album = "Dawn",
                capturedAtUnix = null,
                createdAtUnix = 100L,
                updatedAtUnix = 100L,
                trashedAtUnix = null,
            )
            val protItem = stdItem.copy(
                id = "itm_prot",
                folderId = null,
                kind = FfiItemKind.FILE,
                name = "Horizon-Secret.roxif",
                mimeType = "application/x-roxifile-encrypted",
                isProtected = true,
                protectedHeaderB64 = "hdr",
                protectedMetadataJson = "{}",
            )
            handle.upsertItem(stdItem)
            handle.upsertItem(protItem)

            // Search must strictly exclude ROXIF001 Protected items.
            val results = handle.searchItems("horizon", null, null)
            assertEquals(1, results.size)
            assertEquals("itm_std", results.first().id)

            // Favorite, tags, rename, trash/restore, delete.
            handle.setItemFavorite("itm_std", true)
            assertTrue(handle.getItem("itm_std")!!.favorite)
            handle.setItemTags("itm_std", listOf("chill", "roadtrip"))
            assertEquals(listOf("chill", "roadtrip"), handle.listItemTags("itm_std"))
            handle.renameItem("itm_std", "  Horizon Remastered.mp3  ")
            assertEquals("Horizon Remastered.mp3", handle.getItem("itm_std")!!.name)

            handle.setItemTrashed("itm_std", true)
            assertNotNull(handle.getItem("itm_std")!!.trashedAtUnix)
            assertTrue(handle.listItems("drv_1", "fld_1", false).isEmpty())
            assertEquals(1, handle.listItems("drv_1", "fld_1", true).size)
            handle.setItemTrashed("itm_std", false)
            assertNull(handle.getItem("itm_std")!!.trashedAtUnix)
            assertEquals(1, handle.listItems("drv_1", "fld_1", false).size)

            assertTrue(handle.deleteItem("itm_prot"))
            assertTrue(handle.listProtectedItems("drv_1").isEmpty())
            assertTrue(handle.deleteFolder("fld_1"))
            assertTrue(handle.listFolders("drv_1", null).isEmpty())
            assertNull(handle.getItem("itm_std")!!.folderId)

            // Reconcile and non-destructive Mode B disconnect.
            val reconcile = handle.reconcileCache()
            assertEquals(0UL, reconcile.removedStaleRows)
            handle.saveServerLink("https://example.org", "42", "tok_alias_42")
            assertNotNull(handle.loadServerLink())
            assertTrue(handle.disconnectServerLink())
            assertNull(handle.loadServerLink())
            assertEquals(1, handle.listDrives().size)

            // Rating, play count, playlists, playback state & workload budget.
            handle.setItemRating("itm_std", 5.toUByte())
            assertEquals(5.toUByte(), handle.getItem("itm_std")!!.rating)
            assertEquals(1UL, handle.recordItemPlay("itm_std"))

            val pl = handle.createPlaylist("pl_1", "Roadtrip", "Offline tunes")
            handle.setPlaylistItems(pl.id, listOf("itm_std"))
            assertEquals(1, handle.getPlaylistItems(pl.id).size)
            assertTrue(handle.deletePlaylist(pl.id))
            assertTrue(handle.listPlaylists().isEmpty())

            handle.savePlaybackState("itm_std", 42_000UL, listOf("itm_std"))
            val pb = handle.loadPlaybackState()
            assertNotNull(pb)
            assertEquals(42_000UL, pb!!.positionMs)
            assertEquals("itm_std", pb.currentItemId)

            val lowPower = FfiPowerState(onWifi = false, batteryPercent = 10u, charging = false, activeTransfers = 0u)
            assertTrue(runCatching { handle.checkWorkload(FfiWorkload.CAMERA_BACKUP, lowPower) }.isFailure)
            val goodPower = FfiPowerState(onWifi = true, batteryPercent = 80u, charging = true, activeTransfers = 0u)
            handle.checkWorkload(FfiWorkload.CAMERA_BACKUP, goodPower)

            // Vault round-trip + streaming file path encryption/decryption over UniFFI.
            val ctx = FfiVaultContext(userId = 7UL, connectionId = 9UL, scope = FfiVaultScope.CONNECTION)
            val created = vaultCreate("strong-android-vault-pass", ctx)
            assertTrue(vaultVerifyUnlock(created.envelope, "strong-android-vault-pass", ctx, false))
            assertTrue(vaultVerifyUnlock(created.envelope, created.recoverySecret, ctx, true))
            assertTrue(runCatching { vaultVerifyUnlock(created.envelope, "wrong-password-123", ctx, false) }.isFailure)

            val plaintext = "hello roxif001 from android jvm".toByteArray()
            val encrypted = vaultEncryptFile(created.envelope, "strong-android-vault-pass", ctx, false, plaintext)
            val decrypted = vaultDecryptFile(created.envelope, created.recoverySecret, ctx, true, encrypted.ciphertext)
            assertArrayEquals(plaintext, decrypted)

            val srcFile = java.io.File(tempDir, "stream-plain.bin")
            val encFile = java.io.File(tempDir, "stream.roxif")
            val decFile = java.io.File(tempDir, "stream-dec.bin")
            val bigBytes = ByteArray(1024 * 64 + 19) { idx -> (idx % 251).toByte() }
            srcFile.writeBytes(bigBytes)
            val streamEnc = vaultEncryptFilePath(
                created.envelope,
                "strong-android-vault-pass",
                ctx,
                false,
                srcFile.absolutePath,
                encFile.absolutePath,
            )
            assertEquals(sha256(encFile.readBytes()), streamEnc.expectedSha256)
            assertEquals(encFile.length().toULong(), streamEnc.ciphertextSizeBytes)
            val decBytesCount = vaultDecryptFilePath(
                created.envelope,
                created.recoverySecret,
                ctx,
                true,
                encFile.absolutePath,
                decFile.absolutePath,
            )
            assertEquals(bigBytes.size.toULong(), decBytesCount)
            assertArrayEquals(bigBytes, decFile.readBytes())

            // Tampered ciphertext fails and cleans up output file.
            val badEnc = java.io.File(tempDir, "bad.roxif")
            val badOut = java.io.File(tempDir, "bad-out.bin")
            val tampered = encFile.readBytes()
            tampered[tampered.lastIndex] = (tampered[tampered.lastIndex].toInt() xor 0x01).toByte()
            badEnc.writeBytes(tampered)
            assertTrue(
                runCatching {
                    vaultDecryptFilePath(
                        created.envelope,
                        "strong-android-vault-pass",
                        ctx,
                        false,
                        badEnc.absolutePath,
                        badOut.absolutePath,
                    )
                }.isFailure,
            )
            assertFalse(badOut.exists())
        } finally {
            tempDir.deleteRecursively()
        }
    }
}

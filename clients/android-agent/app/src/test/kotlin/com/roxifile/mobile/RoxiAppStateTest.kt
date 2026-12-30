package com.roxifile.mobile

import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.state.AppDestination
import com.roxifile.mobile.state.RoxiAppController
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
import uniffi.roxifile_mobile_core.FfiPlatform
import java.nio.file.Files

@OptIn(ExperimentalCoroutinesApi::class)
class RoxiAppStateTest {
    @Test
    fun standaloneOnboardingDrivesFoldersSearchAndModeBDisconnect() = runTest {
        val tempDir = Files.createTempDirectory("roxi-controller-test").toFile()
        try {
            val dispatcher = StandardTestDispatcher(testScheduler)
            val gateway = UniFfiMobileCoreGateway(
                dataDir = tempDir,
                cacheBudgetBytes = 5L * 1024L * 1024L,
                platform = FfiPlatform.ANDROID,
            )
            val secrets = mutableMapOf<String, ByteArray>()
            var persistedLang = AppLanguage.EN
            var persistedOnboarding = false

            val controller = RoxiAppController(
                gateway = gateway,
                scope = this,
                ioDispatcher = dispatcher,
                hasSecret = { alias -> secrets.containsKey(alias) },
                saveSecret = { alias, bytes -> secrets[alias] = bytes.copyOf() },
                deleteSecret = { alias -> secrets.remove(alias) },
                persistPreferences = { lang, _, done ->
                    persistedLang = lang
                    persistedOnboarding = done
                },
            )

            controller.bootstrap()
            advanceUntilIdle()
            assertTrue(controller.uiState.value.initialized)
            assertFalse(controller.uiState.value.onboardingCompleted)
            assertEquals("RoxiFile Mobile", controller.uiState.value.deviceModel)

            // Instant language flip to Persian RTL.
            controller.toggleLanguage()
            assertEquals(AppLanguage.FA, controller.uiState.value.language)
            assertEquals(AppLanguage.FA, persistedLang)

            // Complete standalone onboarding by creating a local workspace (zero account!).
            controller.onboardingCreateLocalWorkspace()
            advanceUntilIdle()
            assertTrue(persistedOnboarding)
            assertTrue(controller.uiState.value.onboardingCompleted)
            assertEquals(AppDestination.FILES, controller.uiState.value.activeTab)
            assertEquals(1, controller.uiState.value.drives.size)

            // Add a direct Bot Token drive with validated SOCKS5 proxy; token goes only to secret store.
            controller.addDrive(
                kind = DriveKind.BOT_TOKEN,
                label = "Bot Archive",
                peerId = null,
                botToken = "123456:TEST_TOKEN",
                proxyUrl = "socks5://127.0.0.1:1080",
                switchToFiles = true,
            )
            advanceUntilIdle()
            assertEquals(2, controller.uiState.value.drives.size)
            val botDrive = controller.uiState.value.drives.first { it.label == "Bot Archive" }
            assertTrue(botDrive.id in controller.uiState.value.secretSavedDriveIds)
            assertTrue(secrets.containsKey(botDrive.keystoreAlias))

            // Folder breadcrumbs push/pop.
            controller.createFolder("Projects")
            advanceUntilIdle()
            val folder = controller.uiState.value.folders.single()
            controller.openFolder(folder)
            advanceUntilIdle()
            assertEquals(listOf("Projects"), controller.uiState.value.folderStack.map { it.name })
            controller.navigateBreadcrumb(-1)
            advanceUntilIdle()
            assertTrue(controller.uiState.value.folderStack.isEmpty())

            // Search excludes protected items, favorite toggles cleanly.
            val stdItem = ItemSummary(
                id = "itm_1",
                driveId = botDrive.id,
                folderId = null,
                kind = ItemKind.FILE,
                name = "Report.pdf",
                mimeType = "application/pdf",
                sizeBytes = 4096L,
                sha256Hex = "aa".repeat(32),
                isProtected = false,
                favorite = false,
                rating = null,
                playCount = 0L,
                durationSecs = null,
                artist = null,
                album = null,
                createdAtUnix = 100L,
                updatedAtUnix = 100L,
                trashedAtUnix = null,
            )
            gateway.upsertItem(stdItem)
            gateway.upsertItem(stdItem.copy(id = "itm_2", name = "Report-Secret.roxif", isProtected = true))
            controller.updateSearchQuery("report")
            advanceUntilIdle()
            assertEquals(listOf("itm_1"), controller.uiState.value.searchResults.map { it.id })

            controller.toggleFavorite(stdItem)
            advanceUntilIdle()
            assertTrue(controller.uiState.value.items.first { it.id == "itm_1" }.favorite)

            // Rating & playlist lifecycle.
            controller.setItemRating(stdItem, 4)
            advanceUntilIdle()
            assertEquals(4, controller.uiState.value.items.first { it.id == "itm_1" }.rating)
            controller.createPlaylist("Focus", "Work tracks", listOf("itm_1"))
            advanceUntilIdle()
            val playlist = controller.uiState.value.playlists.single()
            assertEquals("Focus", playlist.name)
            assertEquals(1, controller.uiState.value.playlistTrackCounts[playlist.id])
            controller.deletePlaylist(playlist)
            advanceUntilIdle()
            assertTrue(controller.uiState.value.playlists.isEmpty())

            // Protected item is visible in allMediaItems (locked) without leaking into plaintext search.
            assertTrue(controller.uiState.value.allMediaItems.any { it.id == "itm_2" && it.isProtected })

            // Reject invalid proxy URL without adding a drive.
            controller.addDrive(
                kind = DriveKind.PERSONAL_ACCOUNT,
                label = "Bad Proxy Drive",
                peerId = null,
                botToken = null,
                proxyUrl = "ftp://bad:21",
            )
            advanceUntilIdle()
            assertEquals(2, controller.uiState.value.drives.size)
            assertNotNull(controller.uiState.value.snackbarMessage)

            // Deleting bot drive wipes secret store entry.
            controller.deleteDrive(botDrive)
            advanceUntilIdle()
            assertFalse(secrets.containsKey(botDrive.keystoreAlias))
            assertEquals(1, controller.uiState.value.drives.size)

            // Non-destructive Mode B disconnect preserves remaining local drive.
            controller.disconnectServerLink()
            advanceUntilIdle()
            assertNull(controller.uiState.value.serverLink)
            assertEquals(1, controller.uiState.value.drives.size)
        } finally {
            tempDir.deleteRecursively()
        }
    }
}

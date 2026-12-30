package com.roxifile.mobile

import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.gallery.CameraBackupPlanner
import com.roxifile.mobile.gallery.CameraBackupPolicy
import com.roxifile.mobile.media.EqPreset
import com.roxifile.mobile.media.QueueNavigator
import com.roxifile.mobile.media.RepeatMode
import com.roxifile.mobile.vault.LocalVaultStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.roxifile_mobile_core.FfiPlatform
import java.nio.file.Files

class MusicGalleryVaultLogicTest {
    @Test
    fun queueNavigatorRepeatShuffleCrossfadeAndEqPresets() {
        assertEquals(1, QueueNavigator.nextIndex(0, 3, RepeatMode.OFF, false))
        assertEquals(-1, QueueNavigator.nextIndex(2, 3, RepeatMode.OFF, false))
        assertEquals(0, QueueNavigator.nextIndex(2, 3, RepeatMode.ALL, false))
        assertEquals(1, QueueNavigator.nextIndex(1, 3, RepeatMode.ONE, false))
        val shuffled = QueueNavigator.nextIndex(1, 3, RepeatMode.OFF, true, randomSeedIndex = 1)
        assertTrue(shuffled in 0..2 && shuffled != 1)

        assertEquals(1, QueueNavigator.previousIndex(1, 3, positionMs = 4500L, repeatMode = RepeatMode.OFF))
        assertEquals(0, QueueNavigator.previousIndex(1, 3, positionMs = 1000L, repeatMode = RepeatMode.OFF))
        assertEquals(2, QueueNavigator.previousIndex(0, 3, positionMs = 1000L, repeatMode = RepeatMode.ALL))

        assertEquals(0, QueueNavigator.clampCrossfadeSecs(-2))
        assertEquals(8, QueueNavigator.clampCrossfadeSecs(20))
        assertEquals(5, QueueNavigator.clampCrossfadeSecs(5))

        assertEquals(RepeatMode.ALL, QueueNavigator.nextRepeatMode(RepeatMode.OFF))
        assertEquals(RepeatMode.ONE, QueueNavigator.nextRepeatMode(RepeatMode.ALL))
        assertEquals(RepeatMode.OFF, QueueNavigator.nextRepeatMode(RepeatMode.ONE))

        val bass = QueueNavigator.presetCurveMb(EqPreset.BASS_BOOST, 5)
        assertEquals(5, bass.size)
        assertTrue(bass.first() > 0)
        assertEquals("2:05", QueueNavigator.formatDurationMs(125_000L))
        assertEquals("14k", QueueNavigator.formatFreqLabel(14000))
        assertEquals("230Hz", QueueNavigator.formatFreqLabel(230))
    }

    @Test
    fun cameraBackupPlannerEnforcesOptInVideoToggleDedupAndPower() {
        val entries = listOf(
            SafStorageBridge.SafIndexedEntry("DCIM", null, 0L, null, 1L, isDirectory = true),
            SafStorageBridge.SafIndexedEntry("DCIM/new.jpg", "image/jpeg", 100L, "aaa111", 1L, isDirectory = false),
            SafStorageBridge.SafIndexedEntry("DCIM/dup.jpg", "image/jpeg", 100L, "BBB222", 1L, isDirectory = false),
            SafStorageBridge.SafIndexedEntry("DCIM/clip.mp4", "video/mp4", 500L, "ccc333", 1L, isDirectory = false),
            SafStorageBridge.SafIndexedEntry("DCIM/doc.pdf", "application/pdf", 50L, "ddd444", 1L, isDirectory = false),
        )
        val disabled = CameraBackupPolicy(enabled = false, destinationDriveId = "drv_1")
        assertTrue(CameraBackupPlanner.selectPendingEntries(disabled, entries, emptySet()).isEmpty())
        assertFalse(CameraBackupPlanner.isPowerEligible(disabled, onWifi = true, batteryPercent = 100, charging = true))

        val photosOnly = CameraBackupPolicy(enabled = true, destinationDriveId = "drv_1", includeVideos = false, wifiOnly = true, chargingOnly = true, minBatteryPercent = 30)
        val pickedPhotos = CameraBackupPlanner.selectPendingEntries(photosOnly, entries, setOf("bbb222"))
        assertEquals(listOf("DCIM/new.jpg"), pickedPhotos.map { it.relativePath })
        assertFalse(CameraBackupPlanner.isPowerEligible(photosOnly, onWifi = false, batteryPercent = 80, charging = true))
        assertFalse(CameraBackupPlanner.isPowerEligible(photosOnly, onWifi = true, batteryPercent = 80, charging = false))
        assertFalse(CameraBackupPlanner.isPowerEligible(photosOnly, onWifi = true, batteryPercent = 20, charging = true))
        assertTrue(CameraBackupPlanner.isPowerEligible(photosOnly, onWifi = true, batteryPercent = 80, charging = true))

        val withVideos = photosOnly.copy(includeVideos = true)
        assertEquals(
            listOf("DCIM/new.jpg", "DCIM/clip.mp4"),
            CameraBackupPlanner.selectPendingEntries(withVideos, entries, setOf("bbb222")).map { it.relativePath },
        )
    }

    @Test
    fun localVaultStoreEnvelopeAndRecoveryKitInteropWithRustCore() {
        val tempDir = Files.createTempDirectory("roxi-vault-store-test").toFile()
        try {
            val gateway = UniFfiMobileCoreGateway(tempDir, 2L * 1024L * 1024L, FfiPlatform.ANDROID)
            val store = LocalVaultStore(tempDir)
            val ctx = LocalVaultStore.localVaultContextForDrive("drv_alpha_1")
            val created = gateway.vaultCreate("vault-pass-strong-99", ctx)

            store.saveEnvelope("drv_alpha_1", created.envelope)
            assertTrue(store.hasEnvelope("drv_alpha_1"))
            val reloaded = store.loadEnvelope("drv_alpha_1")!!
            assertEquals(created.envelope, reloaded)

            val (rotatedEnvelope, kitJson) = gateway.vaultCreateRecoveryKitJson(
                reloaded,
                "vault-pass-strong-99",
                ctx,
                isRecovery = false,
            )
            assertTrue(kitJson.contains("\"format\": \"roxifile-recovery-v1\""))
            val recoveredSecret = gateway.vaultReadRecoveryKit(kitJson, ctx)
            assertEquals(rotatedEnvelope, LocalVaultStore.decodeRecoveryKitEnvelope(kitJson))
            assertTrue(gateway.vaultVerifyUnlock(rotatedEnvelope, recoveredSecret, ctx, isRecovery = true))
            assertTrue(gateway.vaultVerifyUnlock(rotatedEnvelope, "vault-pass-strong-99", ctx, isRecovery = false))

            assertTrue(store.deleteEnvelope("drv_alpha_1"))
            assertFalse(store.hasEnvelope("drv_alpha_1"))
        } finally {
            tempDir.deleteRecursively()
        }
    }
}

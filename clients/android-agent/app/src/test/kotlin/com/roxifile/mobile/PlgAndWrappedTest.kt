package com.roxifile.mobile

import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.plg.PlgDeepLink
import com.roxifile.mobile.plg.PlgDeepLinkParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files
import java.time.Instant
import java.time.ZoneOffset

class PlgAndWrappedTest {

    @Test
    fun plgDeepLinkParserValidatesShareAndPlaylistLinksStrictly() {
        val share = PlgDeepLinkParser.parse("roxifile://share?token=abcDEF0123456789-_.")
        assertEquals(PlgDeepLink.Share("abcDEF0123456789-_."), share)

        val playlist = PlgDeepLinkParser.parse("roxifile://playlist?id=42")
        assertEquals(PlgDeepLink.Playlist(42L), playlist)

        val curator = PlgDeepLinkParser.parse("roxifile://curator?handle=Nima_Beats")
        assertEquals(PlgDeepLink.Curator("nima_beats"), curator)

        assertNull(PlgDeepLinkParser.parse("roxifile://share?token=short"))
        assertNull(PlgDeepLinkParser.parse("roxifile://share?token=abcDEF0123456789&x=1"))
        assertNull(PlgDeepLinkParser.parse("roxifile://playlist?id=0"))
        assertNull(PlgDeepLinkParser.parse("roxifile://playlist?id=-3"))
        assertNull(PlgDeepLinkParser.parse("roxifile://curator?handle=admin"))
        assertNull(PlgDeepLinkParser.parse("roxifile://curator?handle=nima_beats&x=1"))
        assertNull(PlgDeepLinkParser.parse("https://evil.example/share?token=abcDEF0123456789"))

        val packFee = uniffi.roxifile_mobile_core.calculateMobileCreatorFee("creator_file_pack", 1_000_000L)
        assertEquals(750, packFee.feeBps)
        assertEquals(75_000L, packFee.platformFeeMinor)
        assertEquals(925_000L, packFee.creatorNetMinor)
        val tipFee = uniffi.roxifile_mobile_core.calculateMobileCreatorFee("tip", 1_000L)
        assertEquals(1200, tipFee.feeBps)
        assertEquals(120L, tipFee.platformFeeMinor)
        assertEquals(880L, tipFee.creatorNetMinor)
        assertEquals("nima_beats", uniffi.roxifile_mobile_core.validateMobileCuratorHandle("Nima_Beats"))
        assertTrue(runCatching { uniffi.roxifile_mobile_core.validateMobileCuratorHandle("admin") }.isFailure)
    }

    @Test
    fun uniFfiListeningWrappedExcludesProtectedAndEscapesSvg() {
        val dir = Files.createTempDirectory("roxi-wrapped-test").toFile()
        try {
            val gw = UniFfiMobileCoreGateway(dir)
            val now = Instant.now().atZone(ZoneOffset.UTC)
            val driveId = "drv_wrapped_test"
            gw.upsertDrive(
                DriveSummary(
                    id = driveId,
                    kind = DriveKind.LOCAL_FOLDER,
                    label = "Music",
                    sessionLabel = "RoxiFile Mobile",
                    keystoreAlias = "alias_wrapped",
                    telegramPeerId = null,
                    proxyUrl = null,
                    enabled = true,
                    createdAtUnix = now.toEpochSecond(),
                    updatedAtUnix = now.toEpochSecond(),
                ),
            )
            val publicTrack = ItemSummary(
                id = "trk_pub_1",
                driveId = driveId,
                folderId = null,
                kind = ItemKind.AUDIO,
                name = "Sunset <Mix>.mp3",
                mimeType = "audio/mpeg",
                sizeBytes = 1024L,
                sha256Hex = "a".repeat(64),
                isProtected = false,
                favorite = true,
                rating = 5,
                playCount = 0L,
                durationSecs = 180L,
                artist = "A & B <Band>",
                album = "Echoes",
                createdAtUnix = now.toEpochSecond(),
                updatedAtUnix = now.toEpochSecond(),
                trashedAtUnix = null,
            )
            val secretTrack = publicTrack.copy(
                id = "trk_sec_1",
                name = "SecretVaultTrack.roxif",
                artist = "HiddenArtist",
                isProtected = true,
            )
            gw.upsertItem(publicTrack)
            gw.upsertItem(secretTrack)
            gw.recordListeningEvent("trk_pub_1", 170L, 180L, now.hour)
            // Protected tracks are refused at ingestion time as defense in depth.
            assertTrue(runCatching { gw.recordListeningEvent("trk_sec_1", 170L, 180L, now.hour) }.isFailure)

            val wrapped = gw.computeListeningWrapped("monthly", now.year, now.monthValue, "en")
            assertEquals(1L, wrapped.totalPlays)
            assertEquals(1L, wrapped.uniqueTracks)
            assertEquals(0L, wrapped.excludedProtectedCount)
            assertEquals(100L, wrapped.completionRatePct)
            assertEquals("A & B <Band>", wrapped.topArtists.first().label)
            assertFalse(wrapped.cardSvg.contains("HiddenArtist"))
            assertFalse(wrapped.cardSvg.contains("SecretVaultTrack"))
            assertTrue(wrapped.cardSvg.contains("A &amp; B &lt;Band&gt;"))
            assertTrue(wrapped.cardSvg.contains("Sunset &lt;Mix&gt;.mp3"))

            val summary = PlgDeepLinkParser.buildWrappedShareText(wrapped, isFa = false)
            assertTrue(summary.contains("1 plays"))
            assertTrue(summary.contains("A & B <Band>"))
        } finally {
            dir.deleteRecursively()
        }
    }
}

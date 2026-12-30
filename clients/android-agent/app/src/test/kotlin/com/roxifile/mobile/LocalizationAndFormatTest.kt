package com.roxifile.mobile

import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.core.AndroidSecretKeystore
import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.EnStrings
import com.roxifile.mobile.i18n.FaStrings
import com.roxifile.mobile.i18n.Formatters
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalizationAndFormatTest {
    @Test
    fun languageDirectionAndStringTablesAreComplete() {
        assertFalse(AppLanguage.EN.isRtl)
        assertTrue(AppLanguage.FA.isRtl)

        val checks = listOf(EnStrings, FaStrings)
        for (table in checks) {
            for (field in AppStrings::class.java.declaredMethods) {
                if (field.name.startsWith("get") && field.parameterCount == 0 && field.returnType == String::class.java) {
                    val value = field.invoke(table) as String
                    assertTrue("${table.javaClass.simpleName}.${field.name} must not be blank", value.isNotBlank())
                }
            }
        }
    }

    @Test
    fun maskProxyRedactsCredentialsAndNeverLeaksPassword() {
        val maskedSocks = Formatters.maskProxyForDisplay("socks5://alice:super-secret@proxy.example:1080")
        assertEquals("socks5://auth@proxy.example:1080", maskedSocks)
        assertFalse(maskedSocks!!.contains("super-secret"))
        assertFalse(maskedSocks.contains("alice"))

        val plainHttp = Formatters.maskProxyForDisplay("http://127.0.0.1:8080")
        assertEquals("http://127.0.0.1:8080", plainHttp)
        assertNull(Formatters.maskProxyForDisplay("   "))
    }

    @Test
    fun itemClassificationAndLeastPrivilegeOrdering() {
        assertEquals(ItemKind.AUDIO, Formatters.classifyItemKind("audio/mpeg", "song.bin"))
        assertEquals(ItemKind.AUDIO, Formatters.classifyItemKind("application/octet-stream", "track.flac"))
        assertEquals(ItemKind.IMAGE, Formatters.classifyItemKind("image/webp", "pic"))
        assertEquals(ItemKind.VIDEO, Formatters.classifyItemKind("video/mp4", "clip.bin"))
        assertEquals(ItemKind.FILE, Formatters.classifyItemKind("application/pdf", "notes.pdf"))

        val order = Formatters.orderedDriveKindsForPicker()
        assertEquals(DriveKind.LOCAL_FOLDER, order.first())
        assertEquals(DriveKind.PERSONAL_ACCOUNT, order.last())
    }

    @Test
    fun safPathAndKeystoreAliasValidation() {
        assertNotNull(SafStorageBridge.validateRelativePath("Music/Album/song.mp3"))
        assertNull(SafStorageBridge.validateRelativePath("../escape.mp3"))
        assertNull(SafStorageBridge.validateRelativePath("/etc/passwd"))
        assertNull(SafStorageBridge.validateRelativePath("dir\\file"))

        assertTrue(AndroidSecretKeystore.isValidAlias("roxi_drive_drv_1234:abc.def-9"))
        assertFalse(AndroidSecretKeystore.isValidAlias("../evil"))
        assertFalse(AndroidSecretKeystore.isValidAlias("has space"))
        assertFalse(AndroidSecretKeystore.isValidAlias(""))
    }

    @Test
    fun byteFormatterSupportsEnglishAndPersian() {
        assertEquals("512 B", Formatters.formatBytes(512L, AppLanguage.EN))
        assertEquals("512 بایت", Formatters.formatBytes(512L, AppLanguage.FA))
        assertEquals("1.0 KB", Formatters.formatBytes(1024L, AppLanguage.EN))
        assertEquals("1.5 MB", Formatters.formatBytes((1.5 * 1024 * 1024).toLong(), AppLanguage.EN))
    }
}

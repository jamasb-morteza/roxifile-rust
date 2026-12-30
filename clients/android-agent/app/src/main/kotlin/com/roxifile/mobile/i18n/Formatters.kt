package com.roxifile.mobile.i18n

import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.ItemKind
import java.net.URI
import java.util.Locale

object Formatters {
    fun formatBytes(bytes: Long, language: AppLanguage): String {
        val safe = bytes.coerceAtLeast(0L)
        val (value, unitEn, unitFa) = when {
            safe >= 1024L * 1024L * 1024L -> Triple(safe / (1024.0 * 1024.0 * 1024.0), "GB", "گیگابایت")
            safe >= 1024L * 1024L -> Triple(safe / (1024.0 * 1024.0), "MB", "مگابایت")
            safe >= 1024L -> Triple(safe / 1024.0, "KB", "کیلوبایت")
            else -> Triple(safe.toDouble(), "B", "بایت")
        }
        val num = if (safe < 1024L) {
            safe.toString()
        } else {
            String.format(Locale.US, "%.1f", value)
        }
        return if (language == AppLanguage.FA) "$num $unitFa" else "$num $unitEn"
    }

    fun classifyItemKind(mimeType: String?, fileName: String): ItemKind {
        val mime = mimeType.orEmpty().lowercase(Locale.US)
        val ext = fileName.substringAfterLast('.', "").lowercase(Locale.US)
        return when {
            mime.startsWith("audio/") || ext in AUDIO_EXTS -> ItemKind.AUDIO
            mime.startsWith("image/") || ext in IMAGE_EXTS -> ItemKind.IMAGE
            mime.startsWith("video/") || ext in VIDEO_EXTS -> ItemKind.VIDEO
            else -> ItemKind.FILE
        }
    }

    /** Strips any embedded userinfo (username/password) before displaying a proxy URL in UI or logs. */
    fun maskProxyForDisplay(rawProxyUrl: String?): String? {
        val trimmed = rawProxyUrl?.trim().orEmpty()
        if (trimmed.isEmpty()) return null
        val uri = runCatching { URI(trimmed) }.getOrNull() ?: return "proxy (redacted)"
        val scheme = uri.scheme?.lowercase(Locale.US).orEmpty()
        val host = uri.host ?: return "proxy (redacted)"
        val port = if (uri.port > 0) ":${uri.port}" else ""
        val authMarker = if (!uri.rawUserInfo.isNullOrEmpty()) "auth@" else ""
        return "$scheme://$authMarker$host$port"
    }

    /** Least-privilege ordering matching ROXI-TRUST.07 / mobile onboarding guidelines. */
    fun orderedDriveKindsForPicker(): List<DriveKind> = listOf(
        DriveKind.LOCAL_FOLDER,
        DriveKind.PRIVATE_CHANNEL,
        DriveKind.BOT_TOKEN,
        DriveKind.PERSONAL_ACCOUNT,
    )

    fun driveKindTitle(kind: DriveKind, strings: AppStrings): String = when (kind) {
        DriveKind.LOCAL_FOLDER -> strings.driveKindLocalFolder
        DriveKind.PRIVATE_CHANNEL -> strings.driveKindPrivateChannel
        DriveKind.BOT_TOKEN -> strings.driveKindBotToken
        DriveKind.PERSONAL_ACCOUNT -> strings.driveKindPersonalAccount
        DriveKind.MESH_PEER -> strings.driveKindMeshPeer
    }

    fun driveKindDesc(kind: DriveKind, strings: AppStrings): String = when (kind) {
        DriveKind.LOCAL_FOLDER -> strings.driveKindLocalFolderDesc
        DriveKind.PRIVATE_CHANNEL -> strings.driveKindPrivateChannelDesc
        DriveKind.BOT_TOKEN -> strings.driveKindBotTokenDesc
        DriveKind.PERSONAL_ACCOUNT -> strings.driveKindPersonalAccountDesc
        DriveKind.MESH_PEER -> strings.meshHeaderSubtitle
    }

    private val AUDIO_EXTS = setOf("mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "weba")
    private val IMAGE_EXTS = setOf("jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "svg")
    private val VIDEO_EXTS = setOf("mp4", "mkv", "mov", "webm", "avi", "m4v", "3gp")
}

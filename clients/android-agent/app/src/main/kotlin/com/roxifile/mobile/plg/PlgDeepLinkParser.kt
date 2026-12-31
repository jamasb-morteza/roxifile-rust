package com.roxifile.mobile.plg

import com.roxifile.mobile.core.ListeningWrappedSummary

sealed class PlgDeepLink {
    data class Share(val token: String) : PlgDeepLink()
    data class Playlist(val playlistId: Long) : PlgDeepLink()
    data class Curator(val handle: String) : PlgDeepLink()
}

object PlgDeepLinkParser {
    private const val MIN_TOKEN_LEN = 16
    private const val MAX_TOKEN_LEN = 256
    private val RESERVED_HANDLES = setOf(
        "admin", "api", "app", "auth", "billing", "curator", "curators", "files", "gallery",
        "help", "login", "media", "music", "offline", "packs", "privacy", "register",
        "roxifile", "settings", "share", "sharing", "storage", "support", "system",
        "verify", "workspaces",
    )

    fun parse(raw: String?): PlgDeepLink? {
        val trimmed = raw?.trim().orEmpty()
        if (trimmed.isEmpty() || trimmed.length > 512) return null
        if (trimmed.any { it.isISOControl() }) return null

        return when {
            trimmed.startsWith("roxifile://share?") -> {
                val params = parseQuery(trimmed.removePrefix("roxifile://share?")) ?: return null
                if (params.size != 1) return null
                val token = params["token"] ?: return null
                if (!isValidToken(token)) return null
                PlgDeepLink.Share(token)
            }
            trimmed.startsWith("roxifile://playlist?") -> {
                val params = parseQuery(trimmed.removePrefix("roxifile://playlist?")) ?: return null
                if (params.size != 1) return null
                val id = params["id"]?.toLongOrNull() ?: return null
                if (id <= 0L) return null
                PlgDeepLink.Playlist(id)
            }
            trimmed.startsWith("roxifile://curator?") -> {
                val params = parseQuery(trimmed.removePrefix("roxifile://curator?")) ?: return null
                if (params.size != 1) return null
                val handle = normalizeCuratorHandle(params["handle"] ?: return null) ?: return null
                PlgDeepLink.Curator(handle)
            }
            else -> null
        }
    }

    private fun parseQuery(query: String): Map<String, String>? {
        if (query.isEmpty() || query.contains('#')) return null
        val out = linkedMapOf<String, String>()
        for (pair in query.split('&')) {
            val idx = pair.indexOf('=')
            if (idx <= 0 || idx == pair.lastIndex) return null
            val key = pair.substring(0, idx)
            val value = pair.substring(idx + 1)
            if (key.isEmpty() || value.isEmpty() || key in out) return null
            out[key] = value
        }
        return out
    }

    private fun isValidToken(token: String): Boolean {
        if (token.length !in MIN_TOKEN_LEN..MAX_TOKEN_LEN) return false
        return token.all { ch -> ch in 'a'..'z' || ch in 'A'..'Z' || ch in '0'..'9' || ch == '-' || ch == '_' || ch == '.' }
    }

    private fun normalizeCuratorHandle(raw: String): String? {
        val clean = raw.trim().lowercase()
        if (clean.length !in 3..40) return null
        if (!(clean.first().isLetterOrDigit() && clean.last().isLetterOrDigit())) return null
        if (!clean.all { ch -> ch in 'a'..'z' || ch in '0'..'9' || ch == '-' || ch == '_' }) return null
        if (clean.contains("--") || clean.contains("__")) return null
        if (clean in RESERVED_HANDLES) return null
        return clean
    }

    fun buildWrappedShareText(wrapped: ListeningWrappedSummary, isFa: Boolean): String {
        val topArtist = wrapped.topArtists.firstOrNull()?.label
        return if (isFa) {
            val artistPart = topArtist?.let { " · هنرمند برتر: $it" }.orEmpty()
            "مرور شنیداری RoxiFile (${wrapped.periodLabel}): ${wrapped.totalPlays} پخش، ${wrapped.totalListenedMinutes} دقیقه$artistPart"
        } else {
            val artistPart = topArtist?.let { " · Top artist: $it" }.orEmpty()
            "RoxiFile Listening Wrapped (${wrapped.periodLabel}): ${wrapped.totalPlays} plays, ${wrapped.totalListenedMinutes} min$artistPart"
        }
    }
}

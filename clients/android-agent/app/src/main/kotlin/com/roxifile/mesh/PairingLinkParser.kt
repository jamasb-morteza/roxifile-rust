package com.roxifile.mesh

import android.net.Uri
import java.net.URL

data class ParsedPairingLink(
    val serverUrl: String,
    val pairingCode: String,
    val deviceName: String?,
)

object PairingLinkParser {
    private val linkRegex = Regex("""roxifile://pair\?[^\s"'<>]+""", RegexOption.IGNORE_CASE)

    fun parse(raw: String?): ParsedPairingLink? {
        if (raw.isNullOrBlank()) return null
        val matched = linkRegex.find(raw)?.value ?: raw.trim()
        val uri = runCatching { Uri.parse(matched) }.getOrNull() ?: return null
        if (!uri.scheme.equals("roxifile", ignoreCase = true) ||
            !uri.host.equals("pair", ignoreCase = true)
        ) {
            return null
        }

        val server = uri.getQueryParameter("server")?.trim()?.trimEnd('/').orEmpty()
        val code = uri.getQueryParameter("code")?.trim().orEmpty()
        val name = uri.getQueryParameter("name")?.trim()?.takeIf { it.isNotEmpty() }

        if (!code.startsWith("rxp_") || server.isEmpty()) {
            return null
        }
        val parsedUrl = runCatching { URL(server) }.getOrNull() ?: return null
        if (parsedUrl.protocol != "http" && parsedUrl.protocol != "https") {
            return null
        }
        if (parsedUrl.host.isNullOrBlank()) {
            return null
        }

        return ParsedPairingLink(
            serverUrl = server,
            pairingCode = code,
            deviceName = name,
        )
    }

    fun friendlyServerHost(serverUrl: String): String {
        val parsed = runCatching { URL(serverUrl) }.getOrNull() ?: return serverUrl
        return if (parsed.port > 0) "${parsed.host}:${parsed.port}" else parsed.host
    }
}

package com.roxifile.mobile.mesh

import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder

data class LanTransferLink(
    val peerAddr: String,
    val host: String,
    val port: Int,
    val transferId: Long,
    val ticketSecret: String,
)

/**
 * Pure Kotlin parser/formatter for direct LAN P2P transfer links:
 * `roxifile://lan?addr=<host>:<port>&id=<transferId>&secret=<base64url>`
 */
object LanTransferLinkParser {
    private const val SCHEME = "roxifile"
    private const val HOST = "lan"
    private val linkRegex = Regex("""roxifile://lan\?[^\s"'<>]+""", RegexOption.IGNORE_CASE)

    fun build(host: String, port: Int, transferId: Long, ticketSecret: String): String {
        val cleanHost = host.trim()
        require(cleanHost.isNotEmpty()) { "LAN host required" }
        require(port in 1..65535) { "LAN port must be in 1..65535" }
        require(transferId > 0L) { "transferId must be positive" }
        require(ticketSecret.length in 16..256) { "ticketSecret length must be 16..256" }
        val formattedAddr = if (cleanHost.contains(':') && !cleanHost.startsWith('[')) {
            "[$cleanHost]:$port"
        } else {
            "$cleanHost:$port"
        }
        val encAddr = URLEncoder.encode(formattedAddr, Charsets.UTF_8.name())
        val encSecret = URLEncoder.encode(ticketSecret, Charsets.UTF_8.name())
        return "$SCHEME://$HOST?addr=$encAddr&id=$transferId&secret=$encSecret"
    }

    fun parse(raw: String?): LanTransferLink? {
        if (raw.isNullOrBlank()) return null
        val candidate = linkRegex.find(raw)?.value ?: raw.trim()
        val uri = runCatching { URI(candidate) }.getOrNull() ?: return null
        if (!uri.scheme.equals(SCHEME, ignoreCase = true) || !uri.host.equals(HOST, ignoreCase = true)) {
            return null
        }
        val params = parseQuery(uri.rawQuery.orEmpty())
        val addr = params["addr"]?.trim().orEmpty()
        val id = params["id"]?.trim()?.toLongOrNull() ?: return null
        val secret = params["secret"]?.trim().orEmpty()
        if (id <= 0L || secret.length !in 16..256) return null
        val (host, port) = splitHostPort(addr) ?: return null
        if (port !in 1..65535 || host.isBlank()) return null
        return LanTransferLink(
            peerAddr = addr,
            host = host,
            port = port,
            transferId = id,
            ticketSecret = secret,
        )
    }

    /** Redacts the one-time ticket secret before logging or displaying raw LAN links. */
    fun redactForLog(raw: String?): String {
        val text = raw?.trim().orEmpty()
        if (text.isEmpty()) return ""
        return text.replace(Regex("""(secret=)[^&\s]+""", RegexOption.IGNORE_CASE), "$1[REDACTED]")
    }

    private fun parseQuery(rawQuery: String): Map<String, String> {
        if (rawQuery.isBlank()) return emptyMap()
        val out = LinkedHashMap<String, String>()
        for (pair in rawQuery.split('&')) {
            val eq = pair.indexOf('=')
            if (eq <= 0) continue
            val key = URLDecoder.decode(pair.substring(0, eq), Charsets.UTF_8.name())
            val value = URLDecoder.decode(pair.substring(eq + 1), Charsets.UTF_8.name())
            out[key] = value
        }
        return out
    }

    private fun splitHostPort(addr: String): Pair<String, Int>? {
        val trimmed = addr.trim()
        if (trimmed.isEmpty() || trimmed.any { it.isWhitespace() || it.code < 0x20 }) return null
        return if (trimmed.startsWith('[')) {
            val close = trimmed.indexOf(']')
            if (close <= 1 || close + 2 >= trimmed.length || trimmed[close + 1] != ':') return null
            val host = trimmed.substring(1, close)
            val port = trimmed.substring(close + 2).toIntOrNull() ?: return null
            host to port
        } else {
            val colon = trimmed.lastIndexOf(':')
            if (colon <= 0 || colon == trimmed.lastIndex) return null
            val host = trimmed.substring(0, colon)
            if (host.contains(':')) return null
            val port = trimmed.substring(colon + 1).toIntOrNull() ?: return null
            host to port
        }
    }
}

package com.roxifile.mobile.server

import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URI
import java.net.URL
import java.util.Locale

data class ServerCloudSnapshot(
    val serverUrl: String,
    val apiTitle: String,
    val apiVersion: String,
    val grantedScopes: Set<String>,
    val deniedScopes: Set<String>,
    val filesCount: Int,
    val directoriesCount: Int,
    val connectionsCount: Int,
    val sharingLinksCount: Int,
    val workspacesCount: Int,
    val syncRevision: Long,
    val syncedAtUnix: Long,
)

/**
 * Optional Mode B REST API v1 client using scoped, revocable `rxk_*` Bearer tokens.
 * Never logs bearer tokens and never uploads raw local files or MTProto sessions.
 */
object RoxiServerApiClient {
    private const val CONNECT_TIMEOUT_MS = 8_000
    private const val READ_TIMEOUT_MS = 15_000

    fun normalizeServerUrl(raw: String): Result<String> = runCatching {
        val trimmed = raw.trim().trimEnd('/')
        require(trimmed.isNotEmpty() && trimmed.none { it.code < 0x20 || it.code == 0x7f }) {
            "Enter a valid RoxiFile server URL."
        }
        val uri = URI(trimmed)
        val scheme = uri.scheme?.lowercase(Locale.US).orEmpty()
        val host = uri.host?.lowercase(Locale.US).orEmpty()
        require(host.isNotEmpty()) { "Server URL is missing host." }
        require(uri.rawUserInfo.isNullOrEmpty()) { "Server URL must not embed credentials." }
        require(scheme == "https" || (scheme == "http" && isLanOrLocalHost(host))) {
            "Public RoxiFile servers require https:// (http:// allowed only on localhost/LAN)."
        }
        val portPart = if (uri.port > 0) ":${uri.port}" else ""
        val pathPart = uri.rawPath.orEmpty().trimEnd('/')
        "$scheme://$host$portPart$pathPart"
    }

    fun validateTokenFormat(raw: String): Result<String> = runCatching {
        val trimmed = raw.trim()
        require(trimmed.startsWith("rxk_")) { "Personal API token must start with rxk_." }
        require(trimmed.length in 12..256) { "API token length must be between 12 and 256 characters." }
        require(trimmed.none { it.isWhitespace() || it.code < 0x20 || it.code == 0x7f }) {
            "API token must not contain whitespace or control characters."
        }
        trimmed
    }

    fun connectAndSnapshot(rawServerUrl: String, rawBearerToken: String): Result<ServerCloudSnapshot> = runCatching {
        val baseUrl = normalizeServerUrl(rawServerUrl).getOrThrow()
        val token = validateTokenFormat(rawBearerToken).getOrThrow()

        val openapiResp = httpGet("$baseUrl/api/v1/openapi.json", bearerToken = null)
        require(openapiResp.code in 200..299) {
            "Server API v1 unavailable (HTTP ${openapiResp.code})."
        }
        val openapiJson = JSONObject(openapiResp.body)
        val info = openapiJson.optJSONObject("info")
        val apiTitle = info?.optString("title")?.takeIf { it.isNotBlank() } ?: "RoxiFile API"
        val apiVersion = info?.optString("version")?.takeIf { it.isNotBlank() } ?: "1.0"

        val granted = LinkedHashSet<String>()
        val denied = LinkedHashSet<String>()
        var filesCount = 0
        var directoriesCount = 0
        var connectionsCount = 0
        var sharingLinksCount = 0
        var workspacesCount = 0
        var syncRevision = 0L

        fun probe(path: String, scope: String, onOk: (String) -> Unit) {
            val resp = httpGet("$baseUrl$path", bearerToken = token)
            when (resp.code) {
                in 200..299 -> {
                    granted.add(scope)
                    onOk(resp.body)
                }
                401 -> error("Token rejected or revoked (HTTP 401).")
                403 -> denied.add(scope)
                else -> error("Server returned HTTP ${resp.code} for $path.")
            }
        }

        probe("/api/v1/files", "files:read") { body ->
            filesCount = countItems(body)
        }
        probe("/api/v1/directories", "files:read") { body ->
            directoriesCount = countItems(body)
        }
        probe("/api/v1/connections", "files:read") { body ->
            connectionsCount = countItems(body)
        }
        probe("/api/v1/sharing/links", "sharing:read") { body ->
            sharingLinksCount = countItems(body)
        }
        probe("/api/v1/workspaces", "workspaces:read") { body ->
            workspacesCount = countItems(body)
        }
        probe("/api/v1/sync/changes?since=0&limit=50", "sync:read") { body ->
            val obj = runCatching { JSONObject(body) }.getOrNull()
            syncRevision = obj?.optLong("cursor", obj.optLong("next_cursor", obj.optLong("latest_revision", 0L))) ?: 0L
        }

        require(granted.isNotEmpty()) {
            "Token has no supported read scopes (${denied.joinToString(", ")})."
        }

        ServerCloudSnapshot(
            serverUrl = baseUrl,
            apiTitle = apiTitle,
            apiVersion = apiVersion,
            grantedScopes = granted,
            deniedScopes = denied,
            filesCount = filesCount,
            directoriesCount = directoriesCount,
            connectionsCount = connectionsCount,
            sharingLinksCount = sharingLinksCount,
            workspacesCount = workspacesCount,
            syncRevision = syncRevision,
            syncedAtUnix = System.currentTimeMillis() / 1000L,
        )
    }

    private fun countItems(body: String): Int {
        val trimmed = body.trim()
        if (trimmed.startsWith('[')) {
            return runCatching { JSONArray(trimmed).length() }.getOrDefault(0)
        }
        val obj = runCatching { JSONObject(trimmed) }.getOrNull() ?: return 0
        for (key in listOf("data", "items", "files", "directories", "results", "entries")) {
            val arr = obj.optJSONArray(key)
            if (arr != null) return arr.length()
        }
        return 0
    }

    private data class HttpReply(val code: Int, val body: String)

    private fun httpGet(urlString: String, bearerToken: String?): HttpReply {
        val url = URL(urlString)
        val host = url.host.lowercase(Locale.US)
        val conn = (if (isLanOrLocalHost(host)) url.openConnection(Proxy.NO_PROXY) else url.openConnection()) as HttpURLConnection
        return try {
            conn.requestMethod = "GET"
            conn.connectTimeout = CONNECT_TIMEOUT_MS
            conn.readTimeout = READ_TIMEOUT_MS
            conn.setRequestProperty("Accept", "application/json")
            if (!bearerToken.isNullOrBlank()) {
                conn.setRequestProperty("Authorization", "Bearer $bearerToken")
            }
            val code = conn.responseCode
            val stream = if (code in 200..399) conn.inputStream else conn.errorStream
            val body = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }.orEmpty()
            HttpReply(code, body)
        } finally {
            conn.disconnect()
        }
    }

    private fun isLanOrLocalHost(host: String): Boolean =
        host == "localhost" ||
            host == "127.0.0.1" ||
            host == "::1" ||
            host.endsWith(".local") ||
            host.startsWith("192.168.") ||
            host.startsWith("10.") ||
            host.matches(Regex("""^172\.(1[6-9]|2\d|3[0-1])\..*"""))
}

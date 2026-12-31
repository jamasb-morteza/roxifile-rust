package com.roxifile.mobile.server

import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URI
import java.net.URL
import java.net.URLEncoder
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
    val playlistsCount: Int = 0,
    val playbackRevision: Long = 0L,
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

        val openapiResp = httpRequest("GET", "$baseUrl/api/v1/openapi.json", bearerToken = null)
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
        var playlistsCount = 0
        var syncRevision = 0L
        var playbackRevision = 0L

        fun probe(path: String, scope: String, optionalOn404: Boolean = false, onOk: (String) -> Unit) {
            val resp = httpRequest("GET", "$baseUrl$path", bearerToken = token)
            when (resp.code) {
                in 200..299 -> {
                    granted.add(scope)
                    onOk(resp.body)
                }
                401 -> error("Token rejected or revoked (HTTP 401).")
                403 -> denied.add(scope)
                404 -> if (!optionalOn404) error("Server returned HTTP 404 for $path.")
                else -> error("Server returned HTTP ${resp.code} for $path.")
            }
        }

        probe("/api/v1/files", "files:read") { body -> filesCount = countItems(body) }
        probe("/api/v1/directories", "files:read") { body -> directoriesCount = countItems(body) }
        probe("/api/v1/connections", "files:read") { body -> connectionsCount = countItems(body) }
        probe("/api/v1/sharing/links", "sharing:read") { body -> sharingLinksCount = countItems(body) }
        probe("/api/v1/workspaces", "workspaces:read") { body -> workspacesCount = countItems(body) }
        probe("/api/v1/sync/changes?since=0&limit=50", "sync:read") { body ->
            val obj = runCatching { JSONObject(body) }.getOrNull()
            syncRevision = obj?.optLong(
                "next_cursor_unix",
                obj.optLong("cursor", obj.optLong("next_cursor", obj.optLong("latest_revision", 0L))),
            ) ?: 0L
        }
        probe("/api/v1/media/playlists", "media:read", optionalOn404 = true) { body ->
            playlistsCount = countItems(body)
        }
        probe("/api/v1/sync/playback", "sync:read", optionalOn404 = true) { body ->
            val stateObj = runCatching { JSONObject(body).optJSONObject("state") }.getOrNull()
            playbackRevision = stateObj?.optLong("revision", 0L) ?: 0L
        }
        probe("/api/v1/billing/entitlements", "billing:read", optionalOn404 = true) {}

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
            playlistsCount = playlistsCount,
            playbackRevision = playbackRevision,
        )
    }

    // ---- Sharing Links, Requests & Encrypted Grants ----

    fun listOutgoingShareLinks(serverUrl: String, token: String): Result<List<ShareLinkSummary>> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sharing/links")
        parseArray(obj, "data") { parseShareLink(it) }
    }

    fun listIncomingShares(serverUrl: String, token: String): Result<List<IncomingShareSummary>> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sharing/incoming")
        parseArray(obj, "data") { o ->
            IncomingShareSummary(
                id = o.optString("id"),
                ownerId = o.optString("owner_id"),
                targetKind = o.optString("target_kind"),
                targetId = o.optString("target_id"),
                audience = o.optString("audience"),
                allowDownload = o.optBoolean("allow_download", true),
                hasPassword = o.optBoolean("has_password", false),
                maxDownloads = o.optNullableInt("max_downloads"),
                downloadCount = o.optInt("download_count", 0),
                expiresAtUnix = o.optNullableString("expires_at_unix"),
            )
        }
    }

    fun createShareLink(
        serverUrl: String,
        token: String,
        targetKind: String,
        targetId: Long,
        audience: String,
        recipientUserId: Long? = null,
        password: String? = null,
        expiresInSeconds: Long? = null,
        maxDownloads: Int? = null,
        allowDownload: Boolean = true,
    ): Result<CreatedShareLink> = runCatching {
        val body = JSONObject().apply {
            put("target_kind", targetKind)
            put("target_id", targetId)
            put("audience", audience)
            if (recipientUserId != null) put("recipient_user_id", recipientUserId)
            if (!password.isNullOrEmpty()) put("password", password)
            if (expiresInSeconds != null) put("expires_in_seconds", expiresInSeconds)
            if (maxDownloads != null) put("max_downloads", maxDownloads)
            put("allow_download", allowDownload)
        }
        val obj = sendJson("POST", serverUrl, token, "/api/v1/sharing/links", body)
        CreatedShareLink(
            link = parseShareLink(obj.getJSONObject("link")),
            token = obj.getString("token"),
        )
    }

    fun revokeShareLink(serverUrl: String, token: String, linkId: String): Result<ShareLinkSummary> = runCatching {
        val obj = sendJson("DELETE", serverUrl, token, "/api/v1/sharing/links/$linkId", null)
        parseShareLink(obj)
    }

    fun saveSharedFileToLibrary(
        serverUrl: String,
        token: String,
        shareLinkId: String,
        copiedName: String,
        destinationDirectoryId: Long? = null,
    ): Result<SaveRequestSummary> = runCatching {
        val body = JSONObject().apply {
            put("copied_name", copiedName)
            if (destinationDirectoryId != null) put("destination_directory_id", destinationDirectoryId)
        }
        val o = sendJson("POST", serverUrl, token, "/api/v1/sharing/links/$shareLinkId/save", body)
        SaveRequestSummary(
            id = o.optString("id"),
            shareLinkId = o.optString("share_link_id"),
            sourceOwnerId = o.optString("source_owner_id"),
            sourceFileId = o.optString("source_file_id"),
            destinationDirectoryId = o.optNullableString("destination_directory_id"),
            copiedName = o.optString("copied_name"),
            sizeBytes = o.optString("size_bytes"),
            expectedSha256 = o.optString("expected_sha256"),
            status = o.optString("status"),
        )
    }

    fun listFileRequests(serverUrl: String, token: String): Result<List<FileRequestSummary>> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sharing/requests")
        parseArray(obj, "data") { parseFileRequest(it) }
    }

    fun createFileRequest(
        serverUrl: String,
        token: String,
        name: String,
        maxSubmissions: Int? = null,
        expiresInSeconds: Long? = null,
        password: String? = null,
    ): Result<CreatedFileRequest> = runCatching {
        val body = JSONObject().apply {
            put("name", name)
            if (maxSubmissions != null) put("max_submissions", maxSubmissions)
            if (expiresInSeconds != null) put("expires_in_seconds", expiresInSeconds)
            if (!password.isNullOrEmpty()) put("password", password)
        }
        val obj = sendJson("POST", serverUrl, token, "/api/v1/sharing/requests", body)
        CreatedFileRequest(
            request = parseFileRequest(obj.getJSONObject("request")),
            token = obj.getString("token"),
        )
    }

    fun revokeFileRequest(serverUrl: String, token: String, requestId: String): Result<FileRequestSummary> =
        runCatching {
            val obj = sendJson("DELETE", serverUrl, token, "/api/v1/sharing/requests/$requestId", null)
            parseFileRequest(obj)
        }

    fun listEncryptedGrants(serverUrl: String, token: String): Result<EncryptedGrantLists> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sharing/encrypted-grants")
        EncryptedGrantLists(
            outgoing = parseArray(obj, "outgoing") { parseEncryptedGrant(it) },
            incoming = parseArray(obj, "incoming") { parseEncryptedGrant(it) },
        )
    }

    fun revokeEncryptedGrant(serverUrl: String, token: String, grantId: String): Result<EncryptedGrantSummary> =
        runCatching {
            val obj = sendJson("DELETE", serverUrl, token, "/api/v1/sharing/encrypted-grants/$grantId", null)
            parseEncryptedGrant(obj)
        }

    fun listTrustedRecipients(serverUrl: String, token: String): Result<List<TrustedRecipientSummary>> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sharing/trusted-recipients")
        parseArray(obj, "data") { o ->
            TrustedRecipientSummary(
                trustId = o.optString("id"),
                recipientUserId = o.optString("recipient_user_id"),
                recipientDeviceId = o.optString("recipient_device_id"),
                fingerprint = o.optString("fingerprint"),
                label = o.optString("label", o.optString("device_name", "")),
            )
        }
    }

    // ---- Workspaces ----

    fun listWorkspaces(serverUrl: String, token: String): Result<List<WorkspaceSummary>> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/workspaces")
        parseArray(obj, "data") { parseWorkspaceSummary(it) }
    }

    fun getWorkspaceDetail(serverUrl: String, token: String, workspaceId: String): Result<WorkspaceDetail> =
        runCatching {
            val o = getJson(serverUrl, token, "/api/v1/workspaces/$workspaceId")
            WorkspaceDetail(
                id = o.optString("id"),
                name = o.optString("name"),
                description = o.optString("description"),
                encrypted = o.optBoolean("encrypted", false),
                actorId = o.optString("actor_id"),
                role = o.optString("role"),
                unreadCount = o.optLong("unread_count", 0L),
                members = parseArray(o, "members") { m ->
                    WorkspaceMemberSummary(
                        userId = m.optString("user_id"),
                        name = m.optString("name"),
                        email = m.optString("email"),
                        role = m.optString("role"),
                    )
                },
                invitations = parseArray(o, "invitations") { inv ->
                    WorkspaceInvitationSummary(
                        id = inv.optString("id"),
                        email = inv.optString("email"),
                        role = inv.optString("role"),
                        state = inv.optString("state"),
                        expiresAtUnix = inv.optString("expires_at_unix"),
                    )
                },
                items = parseArray(o, "items") { itObj ->
                    WorkspaceItemSummary(
                        fileId = itObj.optString("file_id"),
                        addedByUserId = itObj.optString("added_by_user_id"),
                        displayName = itObj.optString("display_name"),
                    )
                },
                comments = parseArray(o, "comments") { c ->
                    WorkspaceCommentSummary(
                        id = c.optString("id"),
                        fileId = c.optNullableString("file_id"),
                        authorUserId = c.optString("author_user_id"),
                        body = c.optString("body"),
                        createdAtUnix = c.optString("created_at_unix"),
                    )
                },
                activity = parseArray(o, "activity") { a ->
                    WorkspaceActivitySummary(
                        id = a.optString("id"),
                        actorUserId = a.optString("actor_user_id"),
                        action = a.optString("action"),
                        summary = a.optString("summary"),
                        createdAtUnix = a.optString("created_at_unix"),
                    )
                },
            )
        }

    fun createWorkspace(
        serverUrl: String,
        token: String,
        name: String,
        description: String? = null,
        encrypted: Boolean = false,
    ): Result<WorkspaceSummary> = runCatching {
        val body = JSONObject().apply {
            put("name", name)
            if (!description.isNullOrBlank()) put("description", description)
            put("encrypted", encrypted)
        }
        parseWorkspaceSummary(sendJson("POST", serverUrl, token, "/api/v1/workspaces", body))
    }

    fun inviteWorkspaceMember(
        serverUrl: String,
        token: String,
        workspaceId: String,
        email: String,
        role: String,
    ): Result<CreatedWorkspaceInvitation> = runCatching {
        val body = JSONObject().apply {
            put("email", email)
            put("role", role)
        }
        val obj = sendJson("POST", serverUrl, token, "/api/v1/workspaces/$workspaceId/invitations", body)
        val inv = obj.getJSONObject("invitation")
        CreatedWorkspaceInvitation(
            invitation = WorkspaceInvitationSummary(
                id = inv.optString("id"),
                email = inv.optString("email"),
                role = inv.optString("role"),
                state = inv.optString("state"),
                expiresAtUnix = inv.optString("expires_at_unix"),
            ),
            token = obj.getString("token"),
        )
    }

    fun acceptWorkspaceInvitation(serverUrl: String, token: String, inviteToken: String): Result<WorkspaceSummary> =
        runCatching {
            val encoded = URLEncoder.encode(inviteToken.trim(), "UTF-8")
            parseWorkspaceSummary(
                sendJson("POST", serverUrl, token, "/api/v1/workspaces/invitations/$encoded/accept", null),
            )
        }

    fun updateWorkspaceMemberRole(
        serverUrl: String,
        token: String,
        workspaceId: String,
        memberId: String,
        role: String,
    ): Result<Unit> = runCatching {
        val body = JSONObject().apply { put("role", role) }
        sendJson("PATCH", serverUrl, token, "/api/v1/workspaces/$workspaceId/members/$memberId", body)
        Unit
    }

    fun removeWorkspaceMember(
        serverUrl: String,
        token: String,
        workspaceId: String,
        memberId: String,
    ): Result<Unit> = runCatching {
        sendJson("DELETE", serverUrl, token, "/api/v1/workspaces/$workspaceId/members/$memberId", null)
        Unit
    }

    fun postWorkspaceComment(
        serverUrl: String,
        token: String,
        workspaceId: String,
        bodyText: String,
        fileId: Long? = null,
    ): Result<WorkspaceCommentSummary> = runCatching {
        val body = JSONObject().apply {
            put("body", bodyText)
            if (fileId != null) put("file_id", fileId)
        }
        val c = sendJson("POST", serverUrl, token, "/api/v1/workspaces/$workspaceId/comments", body)
        WorkspaceCommentSummary(
            id = c.optString("id"),
            fileId = c.optNullableString("file_id"),
            authorUserId = c.optString("author_user_id"),
            body = c.optString("body"),
            createdAtUnix = c.optString("created_at_unix"),
        )
    }

    fun markWorkspaceRead(serverUrl: String, token: String, workspaceId: String): Result<Long> = runCatching {
        val obj = sendJson("POST", serverUrl, token, "/api/v1/workspaces/$workspaceId/read", null)
        obj.optLong("last_read_activity_id", 0L)
    }

    // ---- Cloud & Discover Playlists ----

    fun listCloudPlaylists(serverUrl: String, token: String, query: String? = null): Result<List<CloudPlaylistSummary>> =
        runCatching {
            val suffix = if (!query.isNullOrBlank()) "?q=${URLEncoder.encode(query.trim(), "UTF-8")}" else ""
            val obj = getJson(serverUrl, token, "/api/v1/media/playlists$suffix")
            parseArray(obj, "data") { parseCloudPlaylist(it) }
        }

    fun discoverPublicPlaylists(
        serverUrl: String,
        token: String,
        query: String? = null,
    ): Result<List<CloudPlaylistSummary>> = runCatching {
        val suffix = if (!query.isNullOrBlank()) "?q=${URLEncoder.encode(query.trim(), "UTF-8")}" else ""
        val obj = getJson(serverUrl, token, "/api/v1/media/playlists/discover$suffix")
        parseArray(obj, "data") { parseCloudPlaylist(it) }
    }

    fun getCloudPlaylistDetail(serverUrl: String, token: String, playlistId: String): Result<CloudPlaylistDetail> =
        runCatching {
            val obj = getJson(serverUrl, token, "/api/v1/media/playlists/$playlistId")
            CloudPlaylistDetail(
                playlist = parseCloudPlaylist(obj.getJSONObject("playlist")),
                role = obj.optNullableString("role"),
                followedByActor = obj.optBoolean("followed_by_actor", false),
                likedByActor = obj.optBoolean("liked_by_actor", false),
                trackMeta = parseArray(obj, "track_meta") { tm ->
                    CloudPlaylistTrackMeta(
                        trackId = tm.optString("track_id"),
                        addedByUserId = tm.optString("added_by_user_id"),
                        copyAuthorized = tm.optBoolean("copy_authorized", false),
                    )
                },
                collaborators = parseArray(obj, "collaborators") { col ->
                    CloudPlaylistCollaborator(
                        userId = col.optString("user_id"),
                        name = col.optString("name"),
                        email = col.optString("email"),
                        role = col.optString("role"),
                    )
                },
            )
        }

    fun createCloudPlaylist(
        serverUrl: String,
        token: String,
        name: String,
        description: String? = null,
        visibility: String = "private",
        collaborative: Boolean = false,
        allowContributorCopy: Boolean = false,
    ): Result<CloudPlaylistSummary> = runCatching {
        val body = JSONObject().apply {
            put("name", name)
            if (!description.isNullOrBlank()) put("description", description)
            put("visibility", visibility)
            put("collaborative", collaborative)
            put("allow_contributor_copy", allowContributorCopy)
        }
        parseCloudPlaylist(sendJson("POST", serverUrl, token, "/api/v1/media/playlists", body))
    }

    fun togglePlaylistFollow(serverUrl: String, token: String, playlistId: String): Result<ToggleResult> =
        runCatching {
            val obj = sendJson("POST", serverUrl, token, "/api/v1/media/playlists/$playlistId/follow", null)
            ToggleResult(active = obj.optBoolean("active", false), count = obj.optLong("count", 0L))
        }

    fun togglePlaylistLike(serverUrl: String, token: String, playlistId: String): Result<ToggleResult> =
        runCatching {
            val obj = sendJson("POST", serverUrl, token, "/api/v1/media/playlists/$playlistId/like", null)
            ToggleResult(active = obj.optBoolean("active", false), count = obj.optLong("count", 0L))
        }

    fun upsertPlaylistCollaborator(
        serverUrl: String,
        token: String,
        playlistId: String,
        email: String,
        role: String,
    ): Result<CloudPlaylistCollaborator> = runCatching {
        val body = JSONObject().apply {
            put("email", email)
            put("role", role)
        }
        val col = sendJson("POST", serverUrl, token, "/api/v1/media/playlists/$playlistId/members", body)
        CloudPlaylistCollaborator(
            userId = col.optString("user_id"),
            name = col.optString("name"),
            email = col.optString("email"),
            role = col.optString("role"),
        )
    }

    fun removePlaylistCollaborator(
        serverUrl: String,
        token: String,
        playlistId: String,
        memberUserId: String,
    ): Result<Unit> = runCatching {
        sendJson("DELETE", serverUrl, token, "/api/v1/media/playlists/$playlistId/members/$memberUserId", null)
        Unit
    }

    // ---- Three-Layer Recommendations (ROXI-MOBILE.14) ----

    fun fetchMediaRecommendations(
        serverUrl: String,
        token: String,
        limit: Int = 12,
    ): Result<CloudRecommendationsResponse> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/media/recommendations?limit=$limit")
        CloudRecommendationsResponse(
            tasteConsentGranted = obj.optBoolean("taste_consent_granted", false),
            tasteSignalCount = obj.optLong("taste_signal_count", 0L),
            collaborativeClusters = parseArray(obj, "collaborative_clusters") { c ->
                TasteClusterRecommendation(
                    label = c.getString("label"),
                    contributorCount = c.getInt("contributor_count"),
                )
            },
            curatorPlaylists = parseArray(obj, "curator_playlists") { cp ->
                val tagsArr = cp.optJSONArray("matched_tags")
                val matched = if (tagsArr != null) {
                    (0 until tagsArr.length()).map { tagsArr.optString(it) }
                } else {
                    emptyList()
                }
                CuratorPlaylistRecommendation(
                    playlist = parseCloudPlaylist(cp.getJSONObject("playlist")),
                    curatorName = cp.optString("curator_name"),
                    matchScore = cp.optLong("match_score", 0L),
                    matchedTags = matched,
                    copyAuthorizedTracks = cp.optLong("copy_authorized_tracks", 0L),
                )
            },
            privacyNotice = obj.optString("privacy_notice"),
        )
    }

    fun submitTasteSignals(
        serverUrl: String,
        token: String,
        signals: List<TasteSignalSubmission>,
    ): Result<TasteSyncStatus> = runCatching {
        val arr = JSONArray()
        for (sig in signals) {
            arr.put(
                JSONObject().apply {
                    put("fingerprint_hex", sig.fingerprintHex)
                    put("play_weight", sig.playWeight)
                    put("completion_ratio_bp", sig.completionRatioBp)
                },
            )
        }
        val obj = sendJson(
            "POST",
            serverUrl,
            token,
            "/api/v1/media/recommendations/taste-signals",
            JSONObject().put("signals", arr),
        )
        TasteSyncStatus(
            consentGranted = obj.getBoolean("consent_granted"),
            signalCount = obj.getLong("signal_count"),
        )
    }

    fun withdrawTasteSignals(serverUrl: String, token: String): Result<TasteSyncStatus> = runCatching {
        val obj = sendJson("DELETE", serverUrl, token, "/api/v1/media/recommendations/taste-signals", null)
        TasteSyncStatus(
            consentGranted = obj.getBoolean("consent_granted"),
            signalCount = obj.getLong("signal_count"),
        )
    }

    // ---- Cross-Device Sync ----

    fun fetchSyncDelta(
        serverUrl: String,
        token: String,
        sinceUnix: Long,
        limit: Int = 50,
    ): Result<RemoteSyncDeltaPage> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sync/changes?since=$sinceUnix&limit=$limit")
        RemoteSyncDeltaPage(
            changes = parseArray(obj, "changes") { c ->
                RemoteSyncDeltaEntry(
                    kind = c.optString("kind"),
                    id = c.optString("id"),
                    directoryId = c.optNullableString("directory_id"),
                    name = c.optString("name"),
                    sizeBytes = c.optNullableString("size_bytes"),
                    sha256 = c.optNullableString("sha256"),
                    metadataRevision = c.optNullableString("metadata_revision"),
                    trashed = c.optBoolean("trashed", false),
                    updatedAtUnix = c.optLong("updated_at_unix", 0L),
                )
            },
            nextCursorUnix = obj.optLong("next_cursor_unix", sinceUnix),
            activeDevices = obj.optLong("active_devices", 0L),
            conflictPolicy = obj.optString("conflict_policy", "server_revision_fenced"),
        )
    }

    fun fetchPlaybackSyncState(serverUrl: String, token: String): Result<RemotePlaybackSyncState?> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sync/playback")
        val state = obj.optJSONObject("state") ?: return@runCatching null
        parsePlaybackSyncState(state)
    }

    fun pushPlaybackSyncState(
        serverUrl: String,
        token: String,
        trackIdentity: String?,
        positionMs: Long,
        queueIdentities: List<String>,
        deviceLabel: String,
        expectedRevision: Long? = null,
        trackId: Long? = null,
        playlistId: Long? = null,
    ): Result<RemotePlaybackSyncState> = runCatching {
        val baseUrl = normalizeServerUrl(serverUrl).getOrThrow()
        val validToken = validateTokenFormat(token).getOrThrow()
        val body = JSONObject().apply {
            if (!trackIdentity.isNullOrBlank()) put("track_identity", trackIdentity)
            if (trackId != null) put("track_id", trackId)
            if (playlistId != null) put("playlist_id", playlistId)
            put("position_ms", positionMs.coerceAtLeast(0L))
            put("queue_identities", JSONArray(queueIdentities))
            put("device_label", deviceLabel)
            if (expectedRevision != null) put("expected_revision", expectedRevision)
        }
        val resp = httpRequest("PUT", "$baseUrl/api/v1/sync/playback", validToken, body.toString())
        if (resp.code == 409) {
            throw ApiConflictException(extractErrorMessage(resp.body) ?: "Playback sync revision conflict (HTTP 409).")
        }
        if (resp.code !in 200..299) {
            error(extractErrorMessage(resp.body) ?: "Server returned HTTP ${resp.code}.")
        }
        parsePlaybackSyncState(JSONObject(resp.body).getJSONObject("state"))
    }

    private fun parseShareLink(o: JSONObject): ShareLinkSummary = ShareLinkSummary(
        id = o.optString("id"),
        targetKind = o.optString("target_kind"),
        targetId = o.optString("target_id"),
        audience = o.optString("audience"),
        recipientUserId = o.optNullableString("recipient_user_id"),
        hasPassword = o.optBoolean("has_password", false),
        allowDownload = o.optBoolean("allow_download", true),
        maxDownloads = o.optNullableInt("max_downloads"),
        downloadCount = o.optInt("download_count", 0),
        expiresAtUnix = o.optNullableString("expires_at_unix"),
        revokedAtUnix = o.optNullableString("revoked_at_unix"),
    )

    private fun parseFileRequest(o: JSONObject): FileRequestSummary = FileRequestSummary(
        id = o.optString("id"),
        directoryId = o.optNullableString("directory_id"),
        name = o.optString("name"),
        hasPassword = o.optBoolean("has_password", false),
        maxSubmissions = o.optNullableInt("max_submissions"),
        submissionCount = o.optInt("submission_count", 0),
        maxTotalBytes = o.optNullableString("max_total_bytes"),
        usedBytes = o.optString("used_bytes", "0"),
        expiresAtUnix = o.optNullableString("expires_at_unix"),
        revokedAtUnix = o.optNullableString("revoked_at_unix"),
    )

    private fun parseEncryptedGrant(o: JSONObject): EncryptedGrantSummary = EncryptedGrantSummary(
        id = o.optString("id"),
        ownerId = o.optString("owner_id"),
        fileId = o.optString("file_id"),
        recipientUserId = o.optString("recipient_user_id"),
        recipientDeviceId = o.optString("recipient_device_id"),
        recipientFingerprint = o.optString("recipient_fingerprint"),
        expiresAtUnix = o.optNullableString("expires_at_unix"),
        revokedAtUnix = o.optNullableString("revoked_at_unix"),
        accessCount = o.optInt("access_count", 0),
    )

    private fun parseWorkspaceSummary(o: JSONObject): WorkspaceSummary = WorkspaceSummary(
        id = o.optString("id"),
        name = o.optString("name"),
        description = o.optString("description"),
        encrypted = o.optBoolean("encrypted", false),
        role = o.optString("role"),
        unreadCount = o.optLong("unread_count", 0L),
    )

    private fun parseCloudPlaylist(o: JSONObject): CloudPlaylistSummary {
        val tagsArr = o.optJSONArray("tags")
        val tags = if (tagsArr != null) {
            (0 until tagsArr.length()).map { tagsArr.optString(it) }
        } else {
            emptyList()
        }
        return CloudPlaylistSummary(
            id = o.optString("id"),
            ownerId = o.optString("owner_id"),
            name = o.optString("name"),
            description = o.optString("description"),
            kind = o.optString("kind", "manual"),
            visibility = o.optString("visibility", "private"),
            collaborative = o.optBoolean("collaborative", false),
            allowGuestPlayback = o.optBoolean("allow_guest_playback", false),
            allowContributorCopy = o.optBoolean("allow_contributor_copy", false),
            encrypted = o.optBoolean("encrypted", false),
            followerCount = o.optLong("follower_count", 0L),
            likeCount = o.optLong("like_count", 0L),
            trackCount = o.optLong("track_count", 0L),
            tags = tags,
        )
    }

    private fun parsePlaybackSyncState(o: JSONObject): RemotePlaybackSyncState {
        val qArr = o.optJSONArray("queue_identities")
        val queue = if (qArr != null) {
            (0 until qArr.length()).map { qArr.optString(it) }
        } else {
            emptyList()
        }
        return RemotePlaybackSyncState(
            trackIdentity = o.optNullableString("track_identity"),
            trackId = o.optNullableString("track_id"),
            playlistId = o.optNullableString("playlist_id"),
            positionMs = o.optLong("position_ms", 0L),
            queueIdentities = queue,
            deviceLabel = o.optString("device_label", ""),
            revision = o.optLong("revision", 0L),
            updatedAtUnix = o.optLong("updated_at_unix", 0L),
        )
    }

    private fun <T> parseArray(obj: JSONObject, key: String, mapper: (JSONObject) -> T): List<T> {
        val arr = obj.optJSONArray(key) ?: return emptyList()
        val out = ArrayList<T>(arr.length())
        for (i in 0 until arr.length()) {
            val item = arr.optJSONObject(i) ?: continue
            out.add(mapper(item))
        }
        return out
    }

    private fun JSONObject.optNullableString(key: String): String? =
        if (has(key) && !isNull(key)) optString(key).takeIf { it.isNotEmpty() } else null

    private fun JSONObject.optNullableInt(key: String): Int? =
        if (has(key) && !isNull(key)) optInt(key) else null

    // ---- Billing & Entitlements (ROXI-MOBILE.15) ----

    fun fetchBillingEntitlements(
        serverUrl: String,
        token: String,
    ): Result<BillingEntitlementsResponse> = runCatching {
        parseBillingEntitlements(getJson(serverUrl, token, "/api/v1/billing/entitlements"))
    }

    fun fetchBillingCatalog(
        serverUrl: String,
        token: String,
        market: String,
        distributionChannel: String,
    ): Result<BillingCatalogResponse> = runCatching {
        val m = URLEncoder.encode(market, "UTF-8")
        val c = URLEncoder.encode(distributionChannel, "UTF-8")
        val obj = getJson(serverUrl, token, "/api/v1/billing/catalog?market=$m&channel=$c")
        val railsArr = obj.optJSONArray("allowed_rails") ?: JSONArray()
        val rails = (0 until railsArr.length()).mapNotNull { idx ->
            val r = railsArr.optJSONObject(idx) ?: return@mapNotNull null
            BillingRailAvailability(
                rail = r.optString("rail"),
                status = r.optString("status"),
                requiresStoreIapReceipt = r.optBoolean("requires_store_iap_receipt", false),
            )
        }
        val offersArr = obj.optJSONArray("offers") ?: JSONArray()
        val offers = (0 until offersArr.length()).mapNotNull { idx ->
            val o = offersArr.optJSONObject(idx) ?: return@mapNotNull null
            BillingOfferModel(
                sku = o.optString("sku"),
                kind = o.optString("kind"),
                planTier = o.optString("plan_tier").takeIf { it.isNotBlank() && it != "null" },
                billingPeriod = o.optString("billing_period"),
                market = o.optString("market"),
                currency = o.optString("currency"),
                unitAmountMinor = o.optLong("unit_amount_minor", 0L),
                formattedPrice = o.optString("formatted_price"),
                edgeStorageBytes = o.optString("edge_storage_bytes", "0").toLongOrNull() ?: 0L,
                aiCreditsGrant = o.optLong("ai_credits_grant", 0L),
                seatsIncluded = o.optInt("seats_included", 1),
            )
        }
        BillingCatalogResponse(
            market = obj.optString("market"),
            distributionChannel = obj.optString("distribution_channel"),
            channelAllowsExternalWebCheckout = obj.optBoolean("channel_allows_external_web_checkout", false),
            allowedRails = rails,
            offers = offers,
            zeroPrivacyPenaltyNote = obj.optString("zero_privacy_penalty_note"),
        )
    }

    fun createBillingCheckout(
        serverUrl: String,
        token: String,
        offerSku: String,
        market: String,
        distributionChannel: String,
        paymentRail: String,
        idempotencyKey: String,
        seatCount: Int = 1,
    ): Result<BillingCheckoutOrderResponse> = runCatching {
        val body = JSONObject()
            .put("offer_sku", offerSku)
            .put("market", market)
            .put("distribution_channel", distributionChannel)
            .put("payment_rail", paymentRail)
            .put("seat_count", seatCount.coerceIn(1, 500))
            .put("idempotency_key", idempotencyKey)
        val o = sendJson("POST", serverUrl, token, "/api/v1/billing/checkout", body)
        BillingCheckoutOrderResponse(
            orderId = o.optString("order_id"),
            offerSku = o.optString("offer_sku"),
            status = o.optString("status"),
            market = o.optString("market"),
            distributionChannel = o.optString("distribution_channel"),
            paymentRail = o.optString("payment_rail"),
            currency = o.optString("currency"),
            amountMinor = o.optLong("amount_minor", 0L),
            formattedAmount = o.optString("formatted_amount"),
            checkoutUrl = o.optString("checkout_url").takeIf { it.isNotBlank() && it != "null" },
            idempotentReplay = o.optBoolean("idempotent_replay", false),
        )
    }

    fun verifyStoreIapReceipt(
        serverUrl: String,
        token: String,
        offerSku: String,
        market: String,
        distributionChannel: String,
        paymentRail: String,
        transactionId: String,
        purchaseToken: String,
        signatureHex: String,
        seatCount: Int = 1,
    ): Result<BillingEntitlementsResponse> = runCatching {
        val body = JSONObject()
            .put("offer_sku", offerSku)
            .put("market", market)
            .put("distribution_channel", distributionChannel)
            .put("payment_rail", paymentRail)
            .put("transaction_id", transactionId)
            .put("purchase_token", purchaseToken)
            .put("signature_hex", signatureHex)
            .put("seat_count", seatCount.coerceIn(1, 500))
        val obj = sendJson("POST", serverUrl, token, "/api/v1/billing/iap/verify", body)
        parseBillingEntitlements(obj.getJSONObject("entitlements"))
    }

    fun cancelBillingSubscription(
        serverUrl: String,
        token: String,
    ): Result<BillingEntitlementsResponse> = runCatching {
        parseBillingEntitlements(sendJson("POST", serverUrl, token, "/api/v1/billing/subscription/cancel", JSONObject()))
    }

    // ---- Creator & Music Curator Monetization (ROXI-MOBILE.18) ----

    fun fetchVerifiedCurators(
        serverUrl: String,
        token: String,
        query: String = "",
    ): Result<List<VerifiedCuratorModel>> = runCatching {
        val qs = if (query.isNotBlank()) "?q=${URLEncoder.encode(query.trim(), "UTF-8")}" else ""
        val obj = getJson(serverUrl, token, "/api/v1/media/curators$qs")
        val arr = obj.optJSONArray("data") ?: JSONArray()
        (0 until arr.length()).mapNotNull { idx ->
            val c = arr.optJSONObject(idx) ?: return@mapNotNull null
            VerifiedCuratorModel(
                handle = c.optString("handle"),
                displayName = c.optString("display_name"),
                bio = c.optString("bio"),
                verificationStatus = c.optString("verification_status"),
                acceptsFanSupport = c.optBoolean("accepts_fan_support", false),
                publicPlaylistCount = c.optLong("public_playlist_count", 0L),
                followerCount = c.optLong("follower_count", 0L),
                deepLinkUri = c.optString("deep_link_uri").takeIf { it.isNotBlank() && it != "null" },
            )
        }
    }

    fun fetchMyCreatorOffers(
        serverUrl: String,
        token: String,
    ): Result<List<CreatorOfferModel>> = runCatching {
        val obj = getJson(serverUrl, token, "/api/v1/sharing/creator-offers")
        val arr = obj.optJSONArray("data") ?: JSONArray()
        (0 until arr.length()).mapNotNull { idx ->
            val o = arr.optJSONObject(idx) ?: return@mapNotNull null
            CreatorOfferModel(
                id = o.optString("id"),
                shareLinkId = o.optString("share_link_id"),
                offerKind = o.optString("offer_kind"),
                slug = o.optString("slug"),
                title = o.optString("title"),
                market = o.optString("market"),
                currency = o.optString("currency"),
                priceMinor = o.optLong("price_minor", 0L),
                formattedPrice = o.optString("formatted_price"),
                platformFeeBps = o.optInt("platform_fee_bps", 750),
                active = o.optBoolean("active", true),
                salesCount = o.optLong("sales_count", 0L),
                creatorNetMinor = o.optLong("creator_net_minor", 0L),
            )
        }
    }

    private fun parseBillingEntitlements(obj: JSONObject): BillingEntitlementsResponse {
        val c = obj.getJSONObject("capabilities")
        val subObj = obj.optJSONObject("subscription")
        val addonsArr = obj.optJSONArray("active_addons") ?: JSONArray()
        return BillingEntitlementsResponse(
            effectiveTier = obj.optString("effective_tier", "free"),
            gatesEnforced = obj.optBoolean("gates_enforced", false),
            freeLaunchMode = obj.optBoolean("free_launch_mode", !obj.optBoolean("gates_enforced", false)),
            capabilities = BillingCapabilitiesModel(
                planTier = c.optString("plan_tier", "free"),
                localTelegramDrivesUnlimited = c.optBoolean("local_telegram_drives_unlimited", true),
                localRoxif001Vault = c.optBoolean("local_roxif001_vault", true),
                directLanMeshP2p = c.optBoolean("direct_lan_mesh_p2p", true),
                onDeviceMusicPlayer = c.optBoolean("on_device_music_player", true),
                zeroPrivacyPenaltyGuaranteed = c.optBoolean("zero_privacy_penalty_guaranteed", true),
                musicProFeatures = c.optBoolean("music_pro_features", false),
                alwaysOnCloudShareBridge = c.optBoolean("always_on_cloud_share_bridge", false),
                customShareBranding = c.optBoolean("custom_share_branding", false),
                crossDeviceSync = c.optBoolean("cross_device_sync", false),
                managedWanMeshRelay = c.optBoolean("managed_wan_mesh_relay", false),
                workspacesRbacAndEncrypted = c.optBoolean("workspaces_rbac_and_encrypted", false),
                hostedAiAndMcp = c.optBoolean("hosted_ai_and_mcp", false),
                maxShareLinkTtlDays = if (c.isNull("max_share_link_ttl_days")) null else c.optInt("max_share_link_ttl_days"),
                offlineCacheSoftCapMb = if (c.isNull("offline_cache_soft_cap_mb")) null else c.optLong("offline_cache_soft_cap_mb"),
                workspaceSeatLimit = c.optInt("workspace_seat_limit", 1),
                s3EdgeStorageBytes = c.optLong("s3_edge_storage_bytes", 0L),
                aiCreditsBalance = c.optLong("ai_credits_balance", 0L),
            ),
            subscription = subObj?.let { s ->
                BillingSubscriptionModel(
                    id = s.optString("id"),
                    planTier = s.optString("plan_tier"),
                    status = s.optString("status"),
                    market = s.optString("market"),
                    distributionChannel = s.optString("distribution_channel"),
                    paymentRail = s.optString("payment_rail"),
                    billingPeriod = s.optString("billing_period"),
                    seatCount = s.optInt("seat_count", 1),
                    currentPeriodEndUnix = s.optString("current_period_end_unix").takeIf { it.isNotBlank() && it != "null" },
                    cancelAtPeriodEnd = s.optBoolean("cancel_at_period_end", false),
                )
            },
            activeAddonsCount = addonsArr.length(),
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

    private fun getJson(serverUrl: String, token: String, path: String): JSONObject =
        sendJson("GET", serverUrl, token, path, null)

    private fun sendJson(
        method: String,
        serverUrl: String,
        token: String,
        path: String,
        body: JSONObject?,
    ): JSONObject {
        val baseUrl = normalizeServerUrl(serverUrl).getOrThrow()
        val validToken = validateTokenFormat(token).getOrThrow()
        val resp = httpRequest(method, "$baseUrl$path", validToken, body?.toString())
        if (resp.code == 401) error("Token rejected or revoked (HTTP 401).")
        if (resp.code == 403) error(extractErrorMessage(resp.body) ?: "Token lacks required scope for $path (HTTP 403).")
        if (resp.code == 409) throw ApiConflictException(extractErrorMessage(resp.body) ?: "Conflict (HTTP 409).")
        if (resp.code !in 200..299) {
            error(extractErrorMessage(resp.body) ?: "Server returned HTTP ${resp.code} for $path.")
        }
        return if (resp.body.isBlank()) JSONObject() else JSONObject(resp.body)
    }

    private fun extractErrorMessage(body: String): String? {
        if (body.isBlank()) return null
        return runCatching {
            val obj = JSONObject(body)
            obj.optString("message").takeIf { it.isNotBlank() }
                ?: obj.optString("error").takeIf { it.isNotBlank() }
        }.getOrNull()
    }

    private data class HttpReply(val code: Int, val body: String)

    private fun httpRequest(
        method: String,
        urlString: String,
        bearerToken: String?,
        jsonBody: String? = null,
    ): HttpReply {
        val url = URL(urlString)
        val host = url.host.lowercase(Locale.US)
        val conn = (if (isLanOrLocalHost(host)) url.openConnection(Proxy.NO_PROXY) else url.openConnection()) as HttpURLConnection
        return try {
            conn.instanceFollowRedirects = false
            conn.requestMethod = method
            conn.connectTimeout = CONNECT_TIMEOUT_MS
            conn.readTimeout = READ_TIMEOUT_MS
            conn.setRequestProperty("Accept", "application/json")
            if (!bearerToken.isNullOrBlank()) {
                conn.setRequestProperty("Authorization", "Bearer $bearerToken")
            }
            if (jsonBody != null) {
                conn.doOutput = true
                conn.setRequestProperty("Content-Type", "application/json")
                conn.outputStream.use { out ->
                    out.write(jsonBody.toByteArray(Charsets.UTF_8))
                    out.flush()
                }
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

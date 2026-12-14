package com.roxifile.mesh

import android.content.Context
import com.sun.jna.Library
import com.sun.jna.Native
import com.sun.jna.Pointer
import org.json.JSONObject

private interface RustMeshLib : Library {
    fun roxifile_mesh_init(minBatteryPercent: Byte, requireWifiForBulk: Boolean): Boolean
    fun roxifile_mesh_can_transfer(onWifi: Boolean, batteryPercent: Byte, charging: Boolean, activeTransfers: Int): Boolean
    fun roxifile_mesh_doze_sleep_secs(onWifi: Boolean, batteryPercent: Byte, charging: Boolean, activeTransfers: Int): Long
    fun roxifile_mesh_should_hold_foreground(activeTransfers: Int): Boolean
    fun roxifile_mesh_pair(serverUrl: String, pairingCode: String, deviceName: String): Pointer?
    fun roxifile_mesh_sync_cycle_v2(
        serverUrl: String,
        authToken: String,
        onWifi: Boolean,
        batteryPercent: Byte,
        charging: Boolean,
        identityDir: String,
    ): Pointer?
    fun roxifile_mesh_send_staged_file_v2(
        serverUrl: String,
        authToken: String,
        transferId: Long,
        peerAddr: String,
        ticketSecret: String,
        stagedDir: String,
        stagedFilename: String,
        destRootId: Long,
        destRelPath: String,
        expectedSha256: String?,
        identityDir: String,
    ): Pointer?
    fun roxifile_mesh_sync_index_v2(
        serverUrl: String,
        authToken: String,
        rootId: Long,
        entriesJson: String,
        identityDir: String,
    ): Pointer?
    fun roxifile_mesh_photo_backup_policy_v2(
        serverUrl: String,
        authToken: String,
        identityDir: String,
    ): Pointer?
    fun roxifile_mesh_free_string(ptr: Pointer?)
}

data class NativePairResult(
    val ok: Boolean,
    val deviceId: String?,
    val deviceName: String?,
    val authToken: String?,
    val error: String?,
)

data class NativePendingTransfer(
    val id: Long,
    val role: String,
    val sourcePath: String,
    val destRootId: Long,
    val destPath: String,
    val peerLanAddrs: List<String>,
    val transferTicket: String,
    val expectedSha256: String?,
)

data class NativeSyncResult(
    val ok: Boolean,
    val activeTransfers: Int,
    val dozeSleepSecs: Long,
    val pendingTransfers: List<NativePendingTransfer>,
    val error: String?,
)

data class NativeSendResult(
    val ok: Boolean,
    val bytesTransferred: Long,
    val verifiedSha256: String?,
    val error: String?,
)

data class NativeIndexSyncResult(
    val ok: Boolean,
    val rootId: String?,
    val upserted: Int,
    val deleted: Int,
    val error: String?,
)

data class NativeBackupPolicy(
    val id: String,
    val sourceRootId: Long,
    val enabled: Boolean,
    val destinationKind: String,
    val wifiOnly: Boolean,
    val chargingOnly: Boolean,
    val minBatteryPercent: Int,
    val includeVideos: Boolean,
    val pendingMediaCount: String,
)

data class NativePhotoBackupManifest(
    val ok: Boolean,
    val policies: List<NativeBackupPolicy>,
    val backedUpSha256Hex: Set<String>,
    val error: String?,
)

object NativeMeshBridge {
    private val lib: RustMeshLib by lazy {
        Native.load("roxifile_mesh_android", RustMeshLib::class.java)
    }

    fun init(minBatteryPercent: Int = 20, requireWifi: Boolean = true): Boolean {
        return lib.roxifile_mesh_init(minBatteryPercent.coerceIn(0, 100).toByte(), requireWifi)
    }

    fun canTransfer(power: DevicePowerSnapshot, activeTransfers: Int): Boolean {
        return lib.roxifile_mesh_can_transfer(
            power.onWifi,
            power.batteryPercent.toByte(),
            power.charging,
            activeTransfers,
        )
    }

    fun dozeSleepSeconds(power: DevicePowerSnapshot, activeTransfers: Int): Long {
        return lib.roxifile_mesh_doze_sleep_secs(
            power.onWifi,
            power.batteryPercent.toByte(),
            power.charging,
            activeTransfers,
        )
    }

    fun shouldHoldForeground(activeTransfers: Int): Boolean {
        return lib.roxifile_mesh_should_hold_foreground(activeTransfers)
    }

    fun pair(serverUrl: String, pairingCode: String, deviceName: String): NativePairResult {
        val raw = takeJson(lib.roxifile_mesh_pair(serverUrl, pairingCode, deviceName))
        val obj = JSONObject(raw)
        return NativePairResult(
            ok = obj.optBoolean("ok", false),
            deviceId = obj.optString("device_id").takeIf { it.isNotEmpty() },
            deviceName = obj.optString("device_name").takeIf { it.isNotEmpty() },
            authToken = obj.optString("auth_token").takeIf { it.isNotEmpty() },
            error = obj.optString("error").takeIf { it.isNotEmpty() },
        )
    }

    fun syncCycle(context: Context, serverUrl: String, authToken: String, power: DevicePowerSnapshot): NativeSyncResult {
        val raw = takeJson(
            lib.roxifile_mesh_sync_cycle_v2(
                serverUrl,
                authToken,
                power.onWifi,
                power.batteryPercent.toByte(),
                power.charging,
                context.noBackupFilesDir.absolutePath,
            ),
        )
        val obj = JSONObject(raw)
        val arr = obj.optJSONArray("pending_transfers")
        val pending = mutableListOf<NativePendingTransfer>()
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val item = arr.optJSONObject(i) ?: continue
                val id = item.optString("id").toLongOrNull() ?: continue
                val destRootId = item.optString("dest_root_id").toLongOrNull() ?: continue
                val addrsJson = item.optJSONArray("peer_lan_addrs")
                val addrs = mutableListOf<String>()
                if (addrsJson != null) {
                    for (j in 0 until addrsJson.length()) {
                        val addr = addrsJson.optString(j)
                        if (addr.isNotBlank()) addrs.add(addr)
                    }
                }
                pending.add(
                    NativePendingTransfer(
                        id = id,
                        role = item.optString("role"),
                        sourcePath = item.optString("source_path"),
                        destRootId = destRootId,
                        destPath = item.optString("dest_path"),
                        peerLanAddrs = addrs,
                        transferTicket = item.optString("transfer_ticket"),
                        expectedSha256 = item.optString("expected_sha256").takeIf { it.isNotEmpty() },
                    ),
                )
            }
        }
        return NativeSyncResult(
            ok = obj.optBoolean("ok", false),
            activeTransfers = obj.optInt("active_transfers", 0),
            dozeSleepSecs = obj.optLong("doze_sleep_secs", 180L),
            pendingTransfers = pending,
            error = obj.optString("error").takeIf { it.isNotEmpty() },
        )
    }

    fun sendStagedFile(
        context: Context,
        serverUrl: String,
        authToken: String,
        transferId: Long,
        peerAddr: String,
        ticketSecret: String,
        stagedDir: String,
        stagedFilename: String,
        destRootId: Long,
        destRelPath: String,
        expectedSha256: String?,
    ): NativeSendResult {
        val raw = takeJson(
            lib.roxifile_mesh_send_staged_file_v2(
                serverUrl,
                authToken,
                transferId,
                peerAddr,
                ticketSecret,
                stagedDir,
                stagedFilename,
                destRootId,
                destRelPath,
                expectedSha256,
                context.noBackupFilesDir.absolutePath,
            ),
        )
        val obj = JSONObject(raw)
        return NativeSendResult(
            ok = obj.optBoolean("ok", false),
            bytesTransferred = obj.optLong("bytes_transferred", 0L),
            verifiedSha256 = obj.optString("verified_sha256").takeIf { it.isNotEmpty() },
            error = obj.optString("error").takeIf { it.isNotEmpty() },
        )
    }

    fun syncIndex(
        context: Context,
        serverUrl: String,
        authToken: String,
        rootId: Long,
        entries: List<SafStorageBridge.SafIndexedEntry>,
    ): NativeIndexSyncResult {
        val jsonArr = org.json.JSONArray()
        for (entry in entries) {
            jsonArr.put(entry.toJson())
        }
        val raw = takeJson(
            lib.roxifile_mesh_sync_index_v2(
                serverUrl,
                authToken,
                rootId,
                jsonArr.toString(),
                context.noBackupFilesDir.absolutePath,
            ),
        )
        val obj = JSONObject(raw)
        return NativeIndexSyncResult(
            ok = obj.optBoolean("ok", false),
            rootId = obj.optString("root_id").takeIf { it.isNotEmpty() },
            upserted = obj.optInt("upserted", 0),
            deleted = obj.optInt("deleted", 0),
            error = obj.optString("error").takeIf { it.isNotEmpty() },
        )
    }

    fun photoBackupPolicy(
        context: Context,
        serverUrl: String,
        authToken: String,
    ): NativePhotoBackupManifest {
        val raw = takeJson(
            lib.roxifile_mesh_photo_backup_policy_v2(
                serverUrl,
                authToken,
                context.noBackupFilesDir.absolutePath,
            ),
        )
        val obj = JSONObject(raw)
        val policies = mutableListOf<NativeBackupPolicy>()
        val polArr = obj.optJSONArray("policies")
        if (polArr != null) {
            for (i in 0 until polArr.length()) {
                val p = polArr.optJSONObject(i) ?: continue
                val rootId = p.optString("source_root_id").toLongOrNull() ?: continue
                policies.add(
                    NativeBackupPolicy(
                        id = p.optString("id"),
                        sourceRootId = rootId,
                        enabled = p.optBoolean("enabled", false),
                        destinationKind = p.optString("destination_kind"),
                        wifiOnly = p.optBoolean("wifi_only", true),
                        chargingOnly = p.optBoolean("charging_only", false),
                        minBatteryPercent = p.optInt("min_battery_percent", 25),
                        includeVideos = p.optBoolean("include_videos", false),
                        pendingMediaCount = p.optString("pending_media_count", "0"),
                    ),
                )
            }
        }
        val hashes = mutableSetOf<String>()
        val hashArr = obj.optJSONArray("backed_up_sha256_hex")
        if (hashArr != null) {
            for (i in 0 until hashArr.length()) {
                val h = hashArr.optString(i)
                if (h.isNotBlank()) hashes.add(h)
            }
        }
        return NativePhotoBackupManifest(
            ok = obj.optBoolean("ok", false),
            policies = policies,
            backedUpSha256Hex = hashes,
            error = obj.optString("error").takeIf { it.isNotEmpty() },
        )
    }

    private fun takeJson(ptr: Pointer?): String {
        if (ptr == null) return "{\"ok\":false,\"error\":\"null pointer from native core\"}"
        return try {
            ptr.getString(0, "UTF-8")
        } finally {
            lib.roxifile_mesh_free_string(ptr)
        }
    }
}

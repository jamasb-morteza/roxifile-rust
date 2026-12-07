package com.roxifile.mesh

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
    fun roxifile_mesh_sync_cycle(
        serverUrl: String,
        authToken: String,
        onWifi: Boolean,
        batteryPercent: Byte,
        charging: Boolean,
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

data class NativeSyncResult(
    val ok: Boolean,
    val activeTransfers: Int,
    val dozeSleepSecs: Long,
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

    fun syncCycle(serverUrl: String, authToken: String, power: DevicePowerSnapshot): NativeSyncResult {
        val raw = takeJson(
            lib.roxifile_mesh_sync_cycle(
                serverUrl,
                authToken,
                power.onWifi,
                power.batteryPercent.toByte(),
                power.charging,
            ),
        )
        val obj = JSONObject(raw)
        return NativeSyncResult(
            ok = obj.optBoolean("ok", false),
            activeTransfers = obj.optInt("active_transfers", 0),
            dozeSleepSecs = obj.optLong("doze_sleep_secs", 180L),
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

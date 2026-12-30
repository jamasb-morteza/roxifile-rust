package com.roxifile.mobile.gallery

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.roxifile.mesh.DevicePowerReader
import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.UniFfiMobileCoreGateway
import com.roxifile.mobile.core.WorkloadKind
import com.roxifile.mobile.i18n.Formatters
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

data class CameraBackupPolicy(
    val enabled: Boolean = false,
    val sourceTreeUri: String? = null,
    val destinationDriveId: String? = null,
    val wifiOnly: Boolean = true,
    val chargingOnly: Boolean = false,
    val minBatteryPercent: Int = 25,
    val includeVideos: Boolean = false,
    val lastRunAtUnix: Long = 0L,
    val lastBackedUpCount: Int = 0,
    val lastStatusMessage: String? = null,
)

/**
 * Pure Kotlin media eligibility and SHA-256 deduplication planner (100% JVM unit-testable).
 */
object CameraBackupPlanner {
    fun selectPendingEntries(
        policy: CameraBackupPolicy,
        entries: List<SafStorageBridge.SafIndexedEntry>,
        existingSha256Hex: Set<String>,
    ): List<SafStorageBridge.SafIndexedEntry> {
        if (!policy.enabled || policy.destinationDriveId.isNullOrBlank()) return emptyList()
        val normalizedExisting = existingSha256Hex.map { it.lowercase() }.toSet()
        return entries.filter { entry ->
            if (entry.isDirectory) return@filter false
            val kind = Formatters.classifyItemKind(entry.mimeType, entry.relativePath.substringAfterLast('/'))
            val kindAllowed = kind == ItemKind.IMAGE || (policy.includeVideos && kind == ItemKind.VIDEO)
            if (!kindAllowed) return@filter false
            val hash = entry.sha256Hex?.lowercase()?.takeIf { it.isNotEmpty() }
            hash == null || hash !in normalizedExisting
        }
    }

    fun isPowerEligible(
        policy: CameraBackupPolicy,
        onWifi: Boolean,
        batteryPercent: Int,
        charging: Boolean,
    ): Boolean {
        if (!policy.enabled) return false
        if (policy.wifiOnly && !onWifi) return false
        if (policy.chargingOnly && !charging) return false
        return batteryPercent >= policy.minBatteryPercent.coerceIn(5, 100)
    }
}

object CameraBackupPrefs {
    private const val PREFS_NAME = "roxifile_camera_backup_prefs"
    private const val KEY_ENABLED = "enabled"
    private const val KEY_SOURCE_URI = "source_tree_uri"
    private const val KEY_DEST_DRIVE = "destination_drive_id"
    private const val KEY_WIFI_ONLY = "wifi_only"
    private const val KEY_CHARGING_ONLY = "charging_only"
    private const val KEY_MIN_BATTERY = "min_battery_percent"
    private const val KEY_INCLUDE_VIDEOS = "include_videos"
    private const val KEY_LAST_RUN = "last_run_at_unix"
    private const val KEY_LAST_COUNT = "last_backed_up_count"
    private const val KEY_LAST_STATUS = "last_status_message"
    private const val UNIQUE_WORK_NAME = "roxifile_mobile_camera_backup"

    fun load(context: Context): CameraBackupPolicy {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return CameraBackupPolicy(
            enabled = prefs.getBoolean(KEY_ENABLED, false),
            sourceTreeUri = prefs.getString(KEY_SOURCE_URI, null),
            destinationDriveId = prefs.getString(KEY_DEST_DRIVE, null),
            wifiOnly = prefs.getBoolean(KEY_WIFI_ONLY, true),
            chargingOnly = prefs.getBoolean(KEY_CHARGING_ONLY, false),
            minBatteryPercent = prefs.getInt(KEY_MIN_BATTERY, 25),
            includeVideos = prefs.getBoolean(KEY_INCLUDE_VIDEOS, false),
            lastRunAtUnix = prefs.getLong(KEY_LAST_RUN, 0L),
            lastBackedUpCount = prefs.getInt(KEY_LAST_COUNT, 0),
            lastStatusMessage = prefs.getString(KEY_LAST_STATUS, null),
        )
    }

    fun save(context: Context, policy: CameraBackupPolicy) {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_ENABLED, policy.enabled)
            .putString(KEY_SOURCE_URI, policy.sourceTreeUri)
            .putString(KEY_DEST_DRIVE, policy.destinationDriveId)
            .putBoolean(KEY_WIFI_ONLY, policy.wifiOnly)
            .putBoolean(KEY_CHARGING_ONLY, policy.chargingOnly)
            .putInt(KEY_MIN_BATTERY, policy.minBatteryPercent.coerceIn(5, 100))
            .putBoolean(KEY_INCLUDE_VIDEOS, policy.includeVideos)
            .putLong(KEY_LAST_RUN, policy.lastRunAtUnix)
            .putInt(KEY_LAST_COUNT, policy.lastBackedUpCount)
            .putString(KEY_LAST_STATUS, policy.lastStatusMessage)
            .apply()
    }

    fun syncSchedule(context: Context, policy: CameraBackupPolicy) {
        val wm = WorkManager.getInstance(context)
        if (!policy.enabled || policy.sourceTreeUri.isNullOrBlank() || policy.destinationDriveId.isNullOrBlank()) {
            wm.cancelUniqueWork(UNIQUE_WORK_NAME)
            return
        }
        val constraints = Constraints.Builder()
            .setRequiredNetworkType(if (policy.wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED)
            .setRequiresBatteryNotLow(true)
            .setRequiresCharging(policy.chargingOnly)
            .build()
        val req = PeriodicWorkRequestBuilder<CameraBackupWorker>(30, TimeUnit.MINUTES)
            .setConstraints(constraints)
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 10, TimeUnit.MINUTES)
            .build()
        wm.enqueueUniquePeriodicWork(UNIQUE_WORK_NAME, ExistingPeriodicWorkPolicy.UPDATE, req)
    }
}

/**
 * Opt-in WorkManager task backing up new photos (and optionally videos) from a user-granted SAF
 * camera tree into a selected local/Telegram drive with Rust budget checks and SHA-256 dedup.
 */
class CameraBackupWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val policy = CameraBackupPrefs.load(applicationContext)
        if (!policy.enabled || policy.sourceTreeUri.isNullOrBlank() || policy.destinationDriveId.isNullOrBlank()) {
            return@withContext Result.success()
        }
        val gateway = UniFfiMobileCoreGateway.openForApp(applicationContext)
        val power = DevicePowerReader.snapshot(applicationContext)
        val count = executeBackupCycle(applicationContext, gateway, policy, power.onWifi, power.batteryPercent, power.charging)
        if (count < 0) Result.success() else Result.success()
    }

    companion object {
        fun executeBackupCycle(
            context: Context,
            gateway: UniFfiMobileCoreGateway,
            policy: CameraBackupPolicy,
            onWifi: Boolean,
            batteryPercent: Int,
            charging: Boolean,
        ): Int {
            val now = System.currentTimeMillis() / 1000L
            val sourceUri = policy.sourceTreeUri ?: return -1
            val driveId = policy.destinationDriveId ?: return -1
            if (!CameraBackupPlanner.isPowerEligible(policy, onWifi, batteryPercent, charging)) {
                CameraBackupPrefs.save(context, policy.copy(lastRunAtUnix = now, lastStatusMessage = "Deferred by power/network policy"))
                return -1
            }
            val budgetCheck = gateway.checkWorkload(WorkloadKind.CAMERA_BACKUP, onWifi, batteryPercent, charging, 0)
            if (budgetCheck.isFailure) {
                val msg = budgetCheck.exceptionOrNull()?.message ?: "Deferred by Rust battery policy"
                CameraBackupPrefs.save(context, policy.copy(lastRunAtUnix = now, lastStatusMessage = msg))
                return -1
            }
            val existing = (gateway.searchItems("", driveId, ItemKind.IMAGE) + gateway.searchItems("", driveId, ItemKind.VIDEO))
                .mapNotNull { it.sha256Hex.takeIf { h -> h.isNotBlank() }?.lowercase() }
                .toSet()
            val walked = SafStorageBridge.walkIndexedEntries(context, sourceUri)
            val pending = CameraBackupPlanner.selectPendingEntries(policy, walked, existing)
            var backedUp = 0
            for (entry in pending) {
                val name = entry.relativePath.substringAfterLast('/')
                val mime = entry.mimeType ?: "application/octet-stream"
                val kind = Formatters.classifyItemKind(mime, name)
                val sha = entry.sha256Hex.orEmpty()
                val itemId = stableCameraItemId(driveId, entry.relativePath, sha)
                gateway.upsertItem(
                    ItemSummary(
                        id = itemId,
                        driveId = driveId,
                        folderId = null,
                        kind = kind,
                        name = name,
                        mimeType = mime,
                        sizeBytes = entry.sizeBytes,
                        sha256Hex = sha,
                        isProtected = false,
                        favorite = false,
                        rating = null,
                        playCount = 0L,
                        durationSecs = null,
                        artist = null,
                        album = null,
                        createdAtUnix = entry.modifiedAtUnix.takeIf { it > 0L } ?: now,
                        updatedAtUnix = now,
                        trashedAtUnix = null,
                    ),
                )
                backedUp++
            }
            CameraBackupPrefs.save(
                context,
                policy.copy(
                    lastRunAtUnix = now,
                    lastBackedUpCount = backedUp,
                    lastStatusMessage = "Backed up $backedUp new media item(s)",
                ),
            )
            return backedUp
        }

        private fun stableCameraItemId(driveId: String, relPath: String, sha: String): String {
            val raw = "$driveId:$relPath:$sha".toByteArray(Charsets.UTF_8)
            val digest = MessageDigest.getInstance("SHA-256").digest(raw)
            return "cam_${digest.take(12).joinToString("") { "%02x".format(it) }}"
        }
    }
}

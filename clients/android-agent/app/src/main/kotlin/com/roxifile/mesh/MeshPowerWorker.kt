package com.roxifile.mesh

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.TimeUnit

/**
 * Doze-compatible WorkManager task. Never busy-polls; wakes on unmetered Wi-Fi with
 * battery-not-low constraints, invokes the Rust `roxifile-mesh-android` sync cycle, and launches
 * [MeshTransferForegroundService] only when `activeTransfers > 0`.
 */
class MeshPowerWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val prefs = applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val serverUrl = prefs.getString(KEY_SERVER_URL, null) ?: return@withContext Result.success()
        val authToken = prefs.getString(KEY_AUTH_TOKEN, null) ?: return@withContext Result.success()
        val minBattery = prefs.getInt(KEY_MIN_BATTERY, 20)
        val wifiOnly = prefs.getBoolean(KEY_WIFI_ONLY, true)

        NativeMeshBridge.init(minBattery, wifiOnly)
        val powerState = DevicePowerReader.snapshot(applicationContext)
        if (!NativeMeshBridge.canTransfer(powerState, 0)) {
            return@withContext Result.success()
        }

        val sync = NativeMeshBridge.syncCycle(applicationContext, serverUrl, authToken, powerState)
        if (NativeMeshBridge.shouldHoldForeground(sync.activeTransfers)) {
            MeshTransferForegroundService.startForActiveTransfers(applicationContext)
        }

        val treeUri = prefs.getString(KEY_SHARED_TREE_URI, null)
        if (treeUri != null) {
            val backupManifest = NativeMeshBridge.photoBackupPolicy(applicationContext, serverUrl, authToken)
            if (backupManifest.ok) {
                val eligible = backupManifest.policies.filter { policy ->
                    policy.enabled &&
                        (!policy.wifiOnly || powerState.onWifi) &&
                        (!policy.chargingOnly || powerState.charging) &&
                        powerState.batteryPercent >= policy.minBatteryPercent
                }
                if (eligible.isNotEmpty()) {
                    val entries = SafStorageBridge.walkIndexedEntries(applicationContext, treeUri)
                    if (entries.isNotEmpty()) {
                        for (policy in eligible) {
                            NativeMeshBridge.syncIndex(
                                applicationContext,
                                serverUrl,
                                authToken,
                                policy.sourceRootId,
                                entries,
                            )
                        }
                    }
                }
            }

            for (job in sync.pendingTransfers) {
                if (job.role != "source") continue
                val peerAddr = job.peerLanAddrs.firstOrNull() ?: continue
                val snapshot = DevicePowerReader.snapshot(applicationContext)
                if (!NativeMeshBridge.canTransfer(snapshot, 1)) break

                val staged = SafStorageBridge.stageSourceFile(applicationContext, treeUri, job.sourcePath, job.id)
                    ?: continue
                try {
                    val parent = staged.parentFile ?: continue
                    NativeMeshBridge.sendStagedFile(
                        context = applicationContext,
                        serverUrl = serverUrl,
                        authToken = authToken,
                        transferId = job.id,
                        peerAddr = peerAddr,
                        ticketSecret = job.transferTicket,
                        stagedDir = parent.absolutePath,
                        stagedFilename = staged.name,
                        destRootId = job.destRootId,
                        destRelPath = job.destPath,
                        expectedSha256 = job.expectedSha256,
                    )
                } finally {
                    staged.delete()
                }
            }
        }
        Result.success()
    }

    companion object {
        const val PREFS_NAME = "roxifile_mesh_prefs"
        const val KEY_SERVER_URL = "server_url"
        const val KEY_AUTH_TOKEN = "auth_token"
        const val KEY_DEVICE_NAME = "device_name"
        const val KEY_MIN_BATTERY = "min_battery"
        const val KEY_WIFI_ONLY = "wifi_only"
        const val KEY_SHARED_TREE_URI = "shared_tree_uri"
        private const val UNIQUE_WORK_NAME = "roxifile_mesh_low_power_sync"

        fun schedule(context: Context, wifiOnly: Boolean) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED)
                .setRequiresBatteryNotLow(true)
                .build()

            val work = PeriodicWorkRequestBuilder<MeshPowerWorker>(15, TimeUnit.MINUTES)
                .setConstraints(constraints)
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 5, TimeUnit.MINUTES)
                .build()

            WorkManager.getInstance(context).enqueueUniquePeriodicWork(
                UNIQUE_WORK_NAME,
                ExistingPeriodicWorkPolicy.UPDATE,
                work,
            )
        }
    }
}

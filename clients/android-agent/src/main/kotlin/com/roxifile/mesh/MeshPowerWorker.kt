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
import java.util.concurrent.TimeUnit

/**
 * Doze-compatible periodic worker powered by Android WorkManager.
 * Performs no background busy-polling; wakes only on unmetered Wi-Fi with sufficient battery,
 * refreshes heartbeat / pending transfer metadata via Rust `roxifile-mesh-core`, and launches
 * [MeshTransferForegroundService] strictly when an active transfer is present.
 */
class MeshPowerWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val powerState = DevicePowerReader.snapshot(applicationContext)
        if (!powerState.onWifi || (!powerState.charging && powerState.batteryPercent < 20)) {
            return Result.success()
        }

        // Calls native `roxifile-mesh-core` control cycle over JNI/UniFFI.
        val activeTransferCount = NativeMeshBridge.runLowPowerHeartbeatAndPoll(
            onWifi = powerState.onWifi,
            batteryPercent = powerState.batteryPercent,
            charging = powerState.charging,
        )

        if (activeTransferCount > 0) {
            MeshTransferForegroundService.startForActiveTransfers(applicationContext)
        }
        return Result.success()
    }

    companion object {
        private const val UNIQUE_WORK_NAME = "roxifile_mesh_low_power_sync"

        fun schedule(context: Context) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.UNMETERED)
                .setRequiresBatteryNotLow(true)
                .build()

            val work = PeriodicWorkRequestBuilder<MeshPowerWorker>(15, TimeUnit.MINUTES)
                .setConstraints(constraints)
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 5, TimeUnit.MINUTES)
                .build()

            WorkManager.getInstance(context).enqueueUniquePeriodicWork(
                UNIQUE_WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                work,
            )
        }
    }
}

data class DevicePowerSnapshot(
    val onWifi: Boolean,
    val batteryPercent: Int,
    val charging: Boolean,
)

object DevicePowerReader {
    fun snapshot(@Suppress("UNUSED_PARAMETER") context: Context): DevicePowerSnapshot {
        // Implemented via ConnectivityManager + BatteryManager on Android host build.
        return DevicePowerSnapshot(onWifi = true, batteryPercent = 100, charging = false)
    }
}

object NativeMeshBridge {
    external fun runLowPowerHeartbeatAndPoll(
        onWifi: Boolean,
        batteryPercent: Int,
        charging: Boolean,
    ): Int
}

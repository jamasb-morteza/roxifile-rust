package com.roxifile.mesh

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/**
 * Foreground Service strictly scoped to active direct LAN/P2P transfers.
 * Stops itself (`stopForeground` + `stopSelf`) immediately when `active_transfers == 0`.
 */
class MeshTransferForegroundService : Service() {

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureChannel()
        val notification = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload_done)
            .setContentTitle(getString(R.string.app_name))
            .setContentText("Direct P2P / LAN transfer active (0 server bandwidth)")
            .setOngoing(true)
            .build()
        startForeground(NOTIFICATION_ID, notification)

        // Execute one scoped sync cycle in the background and tear down service when drained.
        Thread {
            try {
                val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
                val server = prefs.getString(MeshPowerWorker.KEY_SERVER_URL, null)
                val token = prefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, null)
                if (server != null && token != null) {
                    val power = DevicePowerReader.snapshot(applicationContext)
                    val res = NativeMeshBridge.syncCycle(applicationContext, server, token, power)
                    if (!NativeMeshBridge.shouldHoldForeground(res.activeTransfers)) {
                        finishAndSleep()
                    }
                } else {
                    finishAndSleep()
                }
            } catch (_: Exception) {
                finishAndSleep()
            }
        }.start()

        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun finishAndSleep() {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                CHANNEL_ID,
                getString(R.string.channel_transfers_name),
                NotificationManager.IMPORTANCE_LOW,
            )
            manager.createNotificationChannel(channel)
        }
    }

    companion object {
        private const val CHANNEL_ID = "roxifile_mesh_transfers"
        private const val NOTIFICATION_ID = 41820

        fun startForActiveTransfers(context: Context) {
            val intent = Intent(context, MeshTransferForegroundService::class.java)
            ContextCompat.startForegroundService(context, intent)
        }
    }
}

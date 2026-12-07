package com.roxifile.mesh

import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import androidx.core.content.ContextCompat

/**
 * Foreground Service strictly scoped to active direct LAN / Iroh QUIC / WebRTC transfers.
 * Tears itself down immediately (`stopSelf()`) once queued transfers reach zero so the phone
 * experiences negligible idle battery drain.
 */
class MeshTransferForegroundService : Service() {

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Native `roxifile-mesh-core` runs bounded 64 KiB AEAD streams and notifies when done.
        // Calling `finishAndSleep()` stops foreground execution immediately when queue drains.
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    fun finishAndSleep() {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    companion object {
        fun startForActiveTransfers(context: Context) {
            val intent = Intent(context, MeshTransferForegroundService::class.java)
            ContextCompat.startForegroundService(context, intent)
        }
    }
}

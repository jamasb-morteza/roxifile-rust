package com.roxifile.mobile.media

import android.media.audiofx.Equalizer
import android.os.Handler
import android.os.Looper
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService

/**
 * Foreground Media3 [MediaSessionService] providing lock-screen, notification, and Bluetooth
 * AVRCP media controls, becoming-noisy auto-pause, smooth crossfade volume ramp, and safe
 * hardware 5-band [Equalizer] control (`ROXI-MOBILE.07`).
 */
class RoxiPlaybackService : MediaSessionService() {
    private var player: ExoPlayer? = null
    private var mediaSession: MediaSession? = null
    private var equalizer: Equalizer? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var fadeTickRunning = false

    private val fadeRunnable = object : Runnable {
        override fun run() {
            val exo = player ?: return
            val fadeMs = crossfadeSecs * 1000L
            if (fadeMs > 0L && exo.isPlaying && exo.duration > fadeMs && exo.currentPosition >= 0L) {
                val remaining = (exo.duration - exo.currentPosition).coerceAtLeast(0L)
                val pos = exo.currentPosition
                val fadeOut = if (remaining < fadeMs) remaining.toFloat() / fadeMs else 1f
                val fadeIn = if (pos < fadeMs / 2L) (pos.toFloat() / (fadeMs / 2L).coerceAtLeast(1L)) else 1f
                exo.volume = minOf(fadeOut, fadeIn).coerceIn(0.05f, 1f)
            } else {
                exo.volume = 1f
            }
            if (fadeTickRunning) {
                mainHandler.postDelayed(this, 120L)
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        activeInstance = this
        val audioAttrs = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()
        val exo = ExoPlayer.Builder(this)
            .setAudioAttributes(audioAttrs, true)
            .setHandleAudioBecomingNoisy(true)
            .build()
        exo.addListener(
            object : Player.Listener {
                override fun onAudioSessionIdChanged(audioSessionId: Int) {
                    attachEqualizer(audioSessionId)
                }

                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    if (isPlaying && crossfadeSecs > 0) {
                        startFadeLoop()
                    } else if (!isPlaying) {
                        stopFadeLoop()
                    }
                }
            },
        )
        attachEqualizer(exo.audioSessionId)
        player = exo
        mediaSession = MediaSession.Builder(this, exo).build()
        applyPendingEqConfig()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = mediaSession

    override fun onDestroy() {
        stopFadeLoop()
        releaseEqualizer()
        mediaSession?.release()
        mediaSession = null
        player?.release()
        player = null
        if (activeInstance === this) {
            activeInstance = null
        }
        super.onDestroy()
    }

    private fun startFadeLoop() {
        if (fadeTickRunning) return
        fadeTickRunning = true
        mainHandler.post(fadeRunnable)
    }

    private fun stopFadeLoop() {
        fadeTickRunning = false
        mainHandler.removeCallbacks(fadeRunnable)
        player?.volume = 1f
    }

    private fun attachEqualizer(audioSessionId: Int) {
        if (audioSessionId == C.AUDIO_SESSION_ID_UNSET || audioSessionId == 0) return
        releaseEqualizer()
        runCatching {
            Equalizer(0, audioSessionId).also { eq ->
                eq.enabled = eqEnabled
                equalizer = eq
                onEqBandsReady?.invoke(readBands(eq))
                applyPendingEqConfig()
            }
        }
    }

    private fun releaseEqualizer() {
        runCatching { equalizer?.release() }
        equalizer = null
    }

    private fun applyPendingEqConfig() {
        val eq = equalizer ?: return
        runCatching {
            eq.enabled = eqEnabled
            val bands = eq.numberOfBands.toInt()
            val range = eq.bandLevelRange
            val minMb = range.getOrNull(0)?.toInt() ?: -1500
            val maxMb = range.getOrNull(1)?.toInt() ?: 1500
            for (i in 0 until bands) {
                val desired = pendingBandLevelsMb.getOrNull(i) ?: 0
                eq.setBandLevel(i.toShort(), desired.coerceIn(minMb, maxMb).toShort())
            }
        }
    }

    private fun readBands(eq: Equalizer): List<EqBandUi> {
        val range = eq.bandLevelRange
        val minMb = range.getOrNull(0)?.toInt() ?: -1500
        val maxMb = range.getOrNull(1)?.toInt() ?: 1500
        return List(eq.numberOfBands.toInt()) { i ->
            EqBandUi(
                index = i,
                centerFreqHz = eq.getCenterFreq(i.toShort()) / 1000,
                levelMb = eq.getBandLevel(i.toShort()).toInt(),
                minMb = minMb,
                maxMb = maxMb,
            )
        }
    }

    companion object {
        @Volatile
        private var activeInstance: RoxiPlaybackService? = null

        @Volatile
        var crossfadeSecs: Int = 0
            private set

        @Volatile
        private var eqEnabled: Boolean = false

        @Volatile
        private var pendingBandLevelsMb: List<Int> = listOf(0, 0, 0, 0, 0)

        @Volatile
        var onEqBandsReady: ((List<EqBandUi>) -> Unit)? = null

        fun updateCrossfade(secs: Int) {
            crossfadeSecs = QueueNavigator.clampCrossfadeSecs(secs)
            activeInstance?.let { svc ->
                svc.mainHandler.post {
                    if (crossfadeSecs > 0 && svc.player?.isPlaying == true) {
                        svc.startFadeLoop()
                    } else {
                        svc.stopFadeLoop()
                    }
                }
            }
        }

        fun updateEqualizer(enabled: Boolean, bandLevelsMb: List<Int>) {
            eqEnabled = enabled
            pendingBandLevelsMb = bandLevelsMb
            activeInstance?.let { svc ->
                svc.mainHandler.post { svc.applyPendingEqConfig() }
            }
        }

        fun currentBands(): List<EqBandUi>? = activeInstance?.equalizer?.let { eq ->
            runCatching { activeInstance?.readBands(eq) }.getOrNull()
        }
    }
}

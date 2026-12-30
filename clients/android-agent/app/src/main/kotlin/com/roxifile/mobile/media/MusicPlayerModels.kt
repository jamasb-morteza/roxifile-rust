package com.roxifile.mobile.media

import com.roxifile.mobile.core.ItemSummary
import java.util.Locale

enum class RepeatMode {
    OFF,
    ALL,
    ONE,
}

enum class EqPreset {
    FLAT,
    BASS_BOOST,
    VOCAL,
    ACOUSTIC,
    LATE_NIGHT,
    CUSTOM,
}

data class EqBandUi(
    val index: Int,
    val centerFreqHz: Int,
    val levelMb: Int,
    val minMb: Int,
    val maxMb: Int,
)

data class MusicPlayerUiState(
    val currentItem: ItemSummary? = null,
    val queue: List<ItemSummary> = emptyList(),
    val queueIndex: Int = -1,
    val isPlaying: Boolean = false,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val shuffle: Boolean = false,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val crossfadeSecs: Int = 0,
    val eqEnabled: Boolean = false,
    val eqPreset: EqPreset = EqPreset.FLAT,
    val eqBands: List<EqBandUi> = QueueNavigator.defaultEqBands(),
    val eqSupported: Boolean = false,
    val playbackSpeed: Float = 1.0f,
    val error: String? = null,
)

/**
 * Pure Kotlin queue, EQ, crossfade, and time formatting helpers (100% JVM unit-testable).
 */
object QueueNavigator {
    const val MIN_CROSSFADE_SECS = 0
    const val MAX_CROSSFADE_SECS = 8
    val PLAYBACK_SPEEDS = listOf(0.75f, 1.0f, 1.25f, 1.5f)

    fun clampCrossfadeSecs(value: Int): Int = value.coerceIn(MIN_CROSSFADE_SECS, MAX_CROSSFADE_SECS)

    fun nextRepeatMode(current: RepeatMode): RepeatMode = when (current) {
        RepeatMode.OFF -> RepeatMode.ALL
        RepeatMode.ALL -> RepeatMode.ONE
        RepeatMode.ONE -> RepeatMode.OFF
    }

    fun nextIndex(
        currentIndex: Int,
        size: Int,
        repeatMode: RepeatMode,
        shuffle: Boolean,
        randomSeedIndex: Int? = null,
    ): Int {
        if (size <= 0) return -1
        val safeCurrent = currentIndex.coerceIn(0, size - 1)
        if (repeatMode == RepeatMode.ONE) return safeCurrent
        if (shuffle && size > 1) {
            val candidate = (randomSeedIndex ?: ((safeCurrent + 1) % size)).coerceIn(0, size - 1)
            return if (candidate == safeCurrent) (safeCurrent + 1) % size else candidate
        }
        return when {
            safeCurrent + 1 < size -> safeCurrent + 1
            repeatMode == RepeatMode.ALL -> 0
            else -> -1
        }
    }

    fun previousIndex(
        currentIndex: Int,
        size: Int,
        positionMs: Long,
        repeatMode: RepeatMode,
    ): Int {
        if (size <= 0) return -1
        val safeCurrent = currentIndex.coerceIn(0, size - 1)
        if (positionMs > 3000L) return safeCurrent
        return when {
            safeCurrent > 0 -> safeCurrent - 1
            repeatMode == RepeatMode.ALL -> size - 1
            else -> 0
        }
    }

    fun presetCurveMb(preset: EqPreset, bandCount: Int): List<Int> {
        val base = when (preset) {
            EqPreset.FLAT, EqPreset.CUSTOM -> listOf(0, 0, 0, 0, 0)
            EqPreset.BASS_BOOST -> listOf(500, 350, 0, 100, 150)
            EqPreset.VOCAL -> listOf(-150, 100, 450, 350, 50)
            EqPreset.ACOUSTIC -> listOf(250, 150, 100, 250, 300)
            EqPreset.LATE_NIGHT -> listOf(-250, -50, 250, 100, -150)
        }
        if (bandCount <= 0) return emptyList()
        return List(bandCount) { idx ->
            val mapped = ((idx * base.lastIndex.coerceAtLeast(0)) / (bandCount - 1).coerceAtLeast(1))
                .coerceIn(0, base.lastIndex)
            base[mapped]
        }
    }

    fun defaultEqBands(): List<EqBandUi> {
        val freqs = listOf(60, 230, 910, 3600, 14000)
        return freqs.mapIndexed { index, hz ->
            EqBandUi(index = index, centerFreqHz = hz, levelMb = 0, minMb = -1500, maxMb = 1500)
        }
    }

    fun formatDurationMs(ms: Long): String {
        val totalSecs = (ms.coerceAtLeast(0L)) / 1000L
        val mins = totalSecs / 60L
        val secs = totalSecs % 60L
        return String.format(Locale.US, "%d:%02d", mins, secs)
    }

    fun formatFreqLabel(hz: Int): String =
        if (hz >= 1000) "${hz / 1000}k" else "${hz}Hz"
}

/** Accumulates played media time across pauses without crediting seeks or a restored position. */
internal class ListeningSession(val itemId: String, val hourOfDay: Int) {
    private var startMs: Long? = null
    private var listenedMs = 0L
    private var started = false

    fun playingChanged(playing: Boolean, positionMs: Long) {
        startMs?.let { listenedMs += (positionMs - it).coerceAtLeast(0L) }
        startMs = positionMs.takeIf { playing }
        started = started || playing
    }

    fun seek(fromMs: Long, toMs: Long) {
        if (startMs == null) return
        playingChanged(false, fromMs)
        playingChanged(true, toMs)
    }

    fun finish(positionMs: Long): Long? {
        playingChanged(false, positionMs)
        return if (started) listenedMs / 1000L else null
    }
}

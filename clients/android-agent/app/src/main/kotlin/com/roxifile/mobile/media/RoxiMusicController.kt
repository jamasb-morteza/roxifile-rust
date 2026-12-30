package com.roxifile.mobile.media

import android.content.ComponentName
import android.content.Context
import androidx.core.content.ContextCompat
import androidx.core.net.toUri
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.roxifile.mobile.core.ItemSummary
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File
import java.util.Calendar
import kotlin.random.Random

/**
 * Full Media3 playback controller bound to [RoxiPlaybackService] (with safe local ExoPlayer
 * fallback), managing queue, shuffle, repeat, crossfade, 5-band EQ, speed, and durable resume.
 */
class RoxiMusicController(
    context: Context,
    private val scope: CoroutineScope,
    private val resolveLocalPath: (String) -> String?,
    private val onListen: (itemId: String, listenedSecs: Long, durationSecs: Long?, hour: Int) -> Unit,
    private val onPersistPlaybackState: (currentItemId: String?, positionMs: Long, queueIds: List<String>) -> Unit,
) {
    private val appContext = context.applicationContext
    private var mediaController: MediaController? = null
    private var fallbackPlayer: ExoPlayer? = null
    private var progressJob: Job? = null
    private var lastPersistAtMs = 0L
    private var listening: ListeningSession? = null

    private val _state = MutableStateFlow(MusicPlayerUiState())
    val state: StateFlow<MusicPlayerUiState> = _state.asStateFlow()

    private val playerListener = object : Player.Listener {
        override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
            if (reason == Player.DISCONTINUITY_REASON_SEEK || reason == Player.DISCONTINUITY_REASON_SEEK_ADJUSTMENT) {
                listening?.seek(oldPosition.positionMs, newPosition.positionMs)
            }
        }

        override fun onIsPlayingChanged(isPlaying: Boolean) {
            activePlayer()?.let { player ->
                if (isPlaying && listening == null) {
                    player.currentMediaItem?.mediaId?.let { id ->
                        listening = ListeningSession(id, Calendar.getInstance().get(Calendar.HOUR_OF_DAY))
                    }
                }
                listening?.playingChanged(isPlaying, player.currentPosition)
            }
            _state.update { it.copy(isPlaying = isPlaying, error = null) }
            if (isPlaying) {
                startProgressLoop()
            } else {
                persistNow()
            }
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_READY) {
                val dur = activePlayer()?.duration?.takeIf { it > 0L } ?: 0L
                _state.update { it.copy(durationMs = dur, error = null) }
            } else if (playbackState == Player.STATE_ENDED) {
                handleTrackEnded()
            }
        }

        override fun onPlayerError(error: PlaybackException) {
            listening = null
            _state.update {
                it.copy(
                    isPlaying = false,
                    error = error.message ?: "Playback error",
                )
            }
        }
    }

    init {
        RoxiPlaybackService.onEqBandsReady = { bands ->
            _state.update { it.copy(eqBands = bands, eqSupported = bands.isNotEmpty()) }
        }
        connectToService()
    }

    private fun connectToService() {
        runCatching {
            val token = SessionToken(appContext, ComponentName(appContext, RoxiPlaybackService::class.java))
            val future = MediaController.Builder(appContext, token).buildAsync()
            future.addListener(
                {
                    runCatching {
                        val controller = future.get()
                        mediaController = controller
                        controller.addListener(playerListener)
                        controller.setPlaybackSpeed(_state.value.playbackSpeed)
                        RoxiPlaybackService.currentBands()?.let { bands ->
                            _state.update { it.copy(eqBands = bands, eqSupported = bands.isNotEmpty()) }
                        }
                    }
                },
                ContextCompat.getMainExecutor(appContext),
            )
        }
    }

    private fun activePlayer(): Player? = mediaController ?: fallbackPlayer

    private fun ensurePlayer(): Player {
        mediaController?.let { return it }
        fallbackPlayer?.let { return it }
        return ExoPlayer.Builder(appContext).build().also { exo ->
            exo.addListener(playerListener)
            exo.setPlaybackSpeed(_state.value.playbackSpeed)
            fallbackPlayer = exo
        }
    }

    fun restoreSavedState(allAudioItems: List<ItemSummary>, currentItemId: String?, positionMs: Long, queueIds: List<String>) {
        if (_state.value.queue.isNotEmpty() || queueIds.isEmpty()) return
        val byId = allAudioItems.associateBy { it.id }
        val restoredQueue = queueIds.mapNotNull { byId[it] }
        if (restoredQueue.isEmpty()) return
        val idx = restoredQueue.indexOfFirst { it.id == currentItemId }.coerceAtLeast(0)
        _state.update {
            it.copy(
                queue = restoredQueue,
                queueIndex = idx,
                currentItem = restoredQueue[idx],
                positionMs = positionMs.coerceAtLeast(0L),
            )
        }
    }

    fun playQueue(items: List<ItemSummary>, startIndex: Int): Boolean {
        if (items.isEmpty()) return false
        val safeIdx = startIndex.coerceIn(0, items.lastIndex)
        val target = items[safeIdx]
        val path = resolveLocalPath(target.id) ?: return false
        if (!File(path).isFile) return false
        _state.update {
            it.copy(
                queue = items,
                queueIndex = safeIdx,
                currentItem = target,
                positionMs = 0L,
                error = null,
            )
        }
        startItem(target, path, seekMs = 0L)
        return true
    }

    fun playSingleItem(item: ItemSummary, filePath: String) {
        val current = _state.value.queue
        val existingIdx = current.indexOfFirst { it.id == item.id }
        val nextQueue = if (existingIdx >= 0) current else current + item
        val nextIdx = if (existingIdx >= 0) existingIdx else nextQueue.lastIndex
        _state.update {
            it.copy(
                queue = nextQueue,
                queueIndex = nextIdx,
                currentItem = item,
                positionMs = 0L,
                error = null,
            )
        }
        startItem(item, filePath, seekMs = 0L)
    }

    fun addToQueue(item: ItemSummary) {
        _state.update { cur ->
            if (cur.queue.any { it.id == item.id }) cur else cur.copy(queue = cur.queue + item)
        }
        persistNow()
    }

    fun removeFromQueue(index: Int) {
        _state.update { cur ->
            if (index !in cur.queue.indices) return@update cur
            val next = cur.queue.toMutableList().apply { removeAt(index) }
            val nextIdx = when {
                next.isEmpty() -> -1
                index < cur.queueIndex -> cur.queueIndex - 1
                index == cur.queueIndex -> cur.queueIndex.coerceAtMost(next.lastIndex)
                else -> cur.queueIndex
            }
            cur.copy(
                queue = next,
                queueIndex = nextIdx,
                currentItem = next.getOrNull(nextIdx),
            )
        }
        persistNow()
    }

    fun moveQueueItem(fromIndex: Int, toIndex: Int) {
        _state.update { cur ->
            if (fromIndex !in cur.queue.indices || toIndex !in cur.queue.indices || fromIndex == toIndex) {
                return@update cur
            }
            val currentId = cur.currentItem?.id
            val next = cur.queue.toMutableList()
            val moved = next.removeAt(fromIndex)
            next.add(toIndex, moved)
            val nextIdx = currentId?.let { id -> next.indexOfFirst { it.id == id } } ?: cur.queueIndex
            cur.copy(queue = next, queueIndex = nextIdx)
        }
        persistNow()
    }

    fun clearQueue() {
        stop()
        _state.update {
            it.copy(queue = emptyList(), queueIndex = -1, currentItem = null, positionMs = 0L, durationMs = 0L)
        }
        persistNow()
    }

    fun togglePlayPause() {
        val player = activePlayer()
        val cur = _state.value.currentItem
        if (player == null || (player.currentMediaItem == null && cur != null)) {
            if (cur != null) {
                val path = resolveLocalPath(cur.id)
                if (path != null && File(path).isFile) {
                    startItem(cur, path, seekMs = _state.value.positionMs)
                }
            }
            return
        }
        if (player.isPlaying) {
            player.pause()
        } else {
            player.play()
        }
    }

    fun skipNext() {
        val cur = _state.value
        val nextIdx = QueueNavigator.nextIndex(
            currentIndex = cur.queueIndex,
            size = cur.queue.size,
            repeatMode = cur.repeatMode,
            shuffle = cur.shuffle,
            randomSeedIndex = if (cur.queue.size > 1) Random.nextInt(cur.queue.size) else null,
        )
        if (nextIdx >= 0) {
            val target = cur.queue[nextIdx]
            val path = resolveLocalPath(target.id) ?: return
            _state.update { it.copy(queueIndex = nextIdx, currentItem = target, positionMs = 0L) }
            startItem(target, path, seekMs = 0L)
        }
    }

    fun skipPrevious() {
        val cur = _state.value
        val prevIdx = QueueNavigator.previousIndex(
            currentIndex = cur.queueIndex,
            size = cur.queue.size,
            positionMs = cur.positionMs,
            repeatMode = cur.repeatMode,
        )
        if (prevIdx < 0) return
        if (prevIdx == cur.queueIndex && cur.positionMs > 3000L) {
            seekTo(0L)
            return
        }
        val target = cur.queue[prevIdx]
        val path = resolveLocalPath(target.id) ?: return
        _state.update { it.copy(queueIndex = prevIdx, currentItem = target, positionMs = 0L) }
        startItem(target, path, seekMs = 0L)
    }

    fun seekTo(positionMs: Long) {
        val clamped = positionMs.coerceAtLeast(0L)
        activePlayer()?.seekTo(clamped)
        _state.update { it.copy(positionMs = clamped) }
        persistNow()
    }

    fun toggleShuffle() {
        _state.update { it.copy(shuffle = !it.shuffle) }
    }

    fun cycleRepeatMode() {
        _state.update { it.copy(repeatMode = QueueNavigator.nextRepeatMode(it.repeatMode)) }
    }

    fun setPlaybackSpeed(speed: Float) {
        val safe = speed.coerceIn(0.5f, 2.0f)
        activePlayer()?.setPlaybackSpeed(safe)
        _state.update { it.copy(playbackSpeed = safe) }
    }

    fun setCrossfadeSecs(secs: Int) {
        val clamped = QueueNavigator.clampCrossfadeSecs(secs)
        RoxiPlaybackService.updateCrossfade(clamped)
        _state.update { it.copy(crossfadeSecs = clamped) }
    }

    fun setEqEnabled(enabled: Boolean) {
        _state.update { cur ->
            RoxiPlaybackService.updateEqualizer(enabled, cur.eqBands.map { it.levelMb })
            cur.copy(eqEnabled = enabled)
        }
    }

    fun applyEqPreset(preset: EqPreset) {
        _state.update { cur ->
            val curve = QueueNavigator.presetCurveMb(preset, cur.eqBands.size)
            val updatedBands = cur.eqBands.mapIndexed { idx, band ->
                band.copy(levelMb = curve.getOrElse(idx) { 0 }.coerceIn(band.minMb, band.maxMb))
            }
            RoxiPlaybackService.updateEqualizer(true, updatedBands.map { it.levelMb })
            cur.copy(eqEnabled = true, eqPreset = preset, eqBands = updatedBands)
        }
    }

    fun setEqBandLevel(bandIndex: Int, levelMb: Int) {
        _state.update { cur ->
            val updatedBands = cur.eqBands.map { band ->
                if (band.index == bandIndex) band.copy(levelMb = levelMb.coerceIn(band.minMb, band.maxMb)) else band
            }
            RoxiPlaybackService.updateEqualizer(cur.eqEnabled, updatedBands.map { it.levelMb })
            cur.copy(eqPreset = EqPreset.CUSTOM, eqBands = updatedBands)
        }
    }

    fun stop() {
        finishListening()
        progressJob?.cancel()
        progressJob = null
        activePlayer()?.stop()
        _state.update { it.copy(isPlaying = false, positionMs = 0L) }
    }

    fun release() {
        finishListening()
        persistNow()
        progressJob?.cancel()
        progressJob = null
        RoxiPlaybackService.onEqBandsReady = null
        mediaController?.removeListener(playerListener)
        mediaController?.release()
        mediaController = null
        fallbackPlayer?.release()
        fallbackPlayer = null
    }

    private fun finishListening() {
        val session = listening ?: return
        listening = null
        val player = activePlayer() ?: return
        val seconds = session.finish(player.currentPosition) ?: return
        val duration = player.duration.takeIf { it > 0L }?.div(1000L)
        onListen(session.itemId, seconds, duration, session.hourOfDay)
    }

    private fun handleTrackEnded() {
        finishListening()
        val cur = _state.value
        if (cur.repeatMode == RepeatMode.ONE && cur.currentItem != null) {
            seekTo(0L)
            activePlayer()?.play()
            return
        }
        val nextIdx = QueueNavigator.nextIndex(
            currentIndex = cur.queueIndex,
            size = cur.queue.size,
            repeatMode = cur.repeatMode,
            shuffle = cur.shuffle,
            randomSeedIndex = if (cur.queue.size > 1) Random.nextInt(cur.queue.size) else null,
        )
        if (nextIdx >= 0) {
            val target = cur.queue[nextIdx]
            val path = resolveLocalPath(target.id)
            if (path != null) {
                _state.update { it.copy(queueIndex = nextIdx, currentItem = target, positionMs = 0L) }
                startItem(target, path, seekMs = 0L)
            }
        } else {
            _state.update { it.copy(isPlaying = false, positionMs = 0L) }
        }
    }

    private fun startItem(item: ItemSummary, filePath: String, seekMs: Long) {
        finishListening()
        val player = ensurePlayer()
        val metadata = MediaMetadata.Builder()
            .setTitle(item.name)
            .setArtist(item.artist ?: "")
            .setAlbumTitle(item.album ?: "")
            .build()
        val mediaItem = MediaItem.Builder()
            .setMediaId(item.id)
            .setUri(File(filePath).toUri())
            .setMediaMetadata(metadata)
            .build()
        player.setMediaItem(mediaItem)
        if (seekMs > 0L) {
            player.seekTo(seekMs)
        }
        player.setPlaybackSpeed(_state.value.playbackSpeed)
        player.prepare()
        player.play()
        persistNow()
        startProgressLoop()
    }

    private fun startProgressLoop() {
        if (progressJob?.isActive == true) return
        progressJob = scope.launch(Dispatchers.Main.immediate) {
            while (isActive) {
                val player = activePlayer()
                if (player != null) {
                    val pos = player.currentPosition.coerceAtLeast(0L)
                    val dur = player.duration.takeIf { it > 0L } ?: _state.value.durationMs
                    _state.update { it.copy(positionMs = pos, durationMs = dur) }
                    val now = System.currentTimeMillis()
                    if (player.isPlaying && now - lastPersistAtMs > 5000L) {
                        lastPersistAtMs = now
                        persistNow()
                    }
                }
                delay(400L)
            }
        }
    }

    private fun persistNow() {
        val cur = _state.value
        onPersistPlaybackState(cur.currentItem?.id, cur.positionMs, cur.queue.map { it.id })
    }
}

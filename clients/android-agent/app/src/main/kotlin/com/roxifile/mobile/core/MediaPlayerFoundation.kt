package com.roxifile.mobile.core

import android.content.Context
import androidx.core.net.toUri
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

data class MiniPlayerState(
    val itemId: String? = null,
    val title: String = "",
    val isPlaying: Boolean = false,
    val error: String? = null,
)

/**
 * Lightweight Media3 ExoPlayer foundation (`ROXI-MOBILE.05`).
 * Full lock-screen/Bluetooth MediaSessionService, crossfade, and EQ land in M2-B (`ROXI-MOBILE.07`).
 */
class MediaPlayerFoundation(context: Context) {
    private val appContext = context.applicationContext
    private var player: ExoPlayer? = null
    private val _state = MutableStateFlow(MiniPlayerState())
    val state: StateFlow<MiniPlayerState> = _state.asStateFlow()

    fun playLocalFile(itemId: String, title: String, filePath: String) {
        val exo = ensurePlayer()
        val file = File(filePath)
        if (!file.isFile) {
            _state.value = MiniPlayerState(itemId = itemId, title = title, isPlaying = false, error = "Local file missing")
            return
        }
        val mediaItem = MediaItem.fromUri(file.toUri())
        exo.setMediaItem(mediaItem)
        exo.prepare()
        exo.play()
        _state.value = MiniPlayerState(itemId = itemId, title = title, isPlaying = true, error = null)
    }

    fun togglePlayPause() {
        val exo = player ?: return
        if (exo.isPlaying) {
            exo.pause()
        } else {
            exo.play()
        }
    }

    fun stop() {
        player?.stop()
        _state.value = MiniPlayerState()
    }

    fun release() {
        player?.release()
        player = null
        _state.value = MiniPlayerState()
    }

    private fun ensurePlayer(): ExoPlayer {
        player?.let { return it }
        return ExoPlayer.Builder(appContext).build().also { exo ->
            exo.addListener(
                object : Player.Listener {
                    override fun onIsPlayingChanged(isPlaying: Boolean) {
                        val cur = _state.value
                        if (cur.itemId != null) {
                            _state.value = cur.copy(isPlaying = isPlaying, error = null)
                        }
                    }

                    override fun onPlayerError(error: PlaybackException) {
                        _state.value = _state.value.copy(
                            isPlaying = false,
                            error = error.message ?: "Playback error",
                        )
                    }
                },
            )
            player = exo
        }
    }
}

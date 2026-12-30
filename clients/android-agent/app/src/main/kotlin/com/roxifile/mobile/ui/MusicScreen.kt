package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AudioFile
import androidx.compose.material.icons.outlined.GraphicEq
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.Pause
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.QueueMusic
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.RoxiAppUiState

@Composable
fun MusicScreen(
    state: RoxiAppUiState,
    strings: AppStrings,
    onPlayTrack: (ItemSummary) -> Unit,
    onTogglePlayPause: () -> Unit,
    modifier: Modifier = Modifier,
) {
    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            Text(
                text = strings.musicTitle,
                style = MaterialTheme.typography.titleLarge,
                color = MaterialTheme.colorScheme.onBackground,
            )
        }
        item {
            InfoBanner(
                icon = Icons.Outlined.GraphicEq,
                title = strings.musicTitle,
                body = strings.musicFoundationNotice,
            )
        }
        if (state.playlists.isNotEmpty()) {
            item {
                Text(
                    text = strings.musicPlaylistsLabel,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
            items(state.playlists, key = { it.id }) { pl ->
                RoxiCard {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.QueueMusic,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = pl.name,
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (pl.description.isNotBlank()) {
                                Text(
                                    text = pl.description,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }
        }
        if (state.allAudioItems.isEmpty()) {
            item {
                EmptyStatePanel(
                    icon = Icons.Outlined.LibraryMusic,
                    title = strings.musicEmptyTitle,
                    body = strings.musicEmptyBody,
                )
            }
        } else {
            items(state.allAudioItems, key = { it.id }) { track ->
                val isCurrent = state.miniPlayer.itemId == track.id
                AudioTrackRow(
                    track = track,
                    isCurrent = isCurrent,
                    isPlaying = isCurrent && state.miniPlayer.isPlaying,
                    language = state.language,
                    strings = strings,
                    onClick = { if (isCurrent) onTogglePlayPause() else onPlayTrack(track) },
                )
            }
        }
    }
}

@Composable
private fun AudioTrackRow(
    track: ItemSummary,
    isCurrent: Boolean,
    isPlaying: Boolean,
    language: AppLanguage,
    strings: AppStrings,
    onClick: () -> Unit,
) {
    RoxiCard(onClick = onClick) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Surface(
                color = if (isCurrent) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant,
                contentColor = if (isCurrent) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.size(40.dp),
            ) {
                Icon(
                    imageVector = Icons.Outlined.AudioFile,
                    contentDescription = null,
                    modifier = Modifier.padding(9.dp),
                )
            }
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    text = track.name,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = listOfNotNull(
                            track.artist?.takeIf { it.isNotBlank() },
                            Formatters.formatBytes(track.sizeBytes, language),
                        ).joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (track.isProtected) {
                        ProtectionBadge(isProtected = true, strings = strings)
                    }
                }
            }
            IconButton(onClick = onClick) {
                Icon(
                    imageVector = if (isPlaying) Icons.Outlined.Pause else Icons.Outlined.PlayArrow,
                    contentDescription = strings.actionPlayAudio,
                    tint = MaterialTheme.colorScheme.primary,
                )
            }
        }
    }
}

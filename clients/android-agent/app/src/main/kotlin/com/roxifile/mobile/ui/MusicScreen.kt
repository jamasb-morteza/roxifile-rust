package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.AudioFile
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Favorite
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.outlined.OfflinePin
import androidx.compose.material.icons.outlined.Pause
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.PlaylistAdd
import androidx.compose.material.icons.outlined.QueueMusic
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.core.OnDeviceMixSummary
import com.roxifile.mobile.core.PlaylistSummary
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.RoxiAppUiState
import com.roxifile.mobile.ui.theme.LocalRoxiSemanticColors

private enum class MusicSubTab { TRACKS, PLAYLISTS, DISCOVER, QUEUE }

@Composable
fun MusicScreen(
    state: RoxiAppUiState,
    strings: AppStrings,
    onPlayQueue: (List<ItemSummary>, Int) -> Unit,
    onTogglePlayPause: () -> Unit,
    onAddToQueue: (ItemSummary) -> Unit,
    onRemoveFromQueue: (Int) -> Unit,
    onMoveQueueItem: (Int, Int) -> Unit,
    onClearQueue: () -> Unit,
    onToggleFavorite: (ItemSummary) -> Unit,
    onSetRating: (ItemSummary, Int?) -> Unit,
    onRequestSyncAudioFolder: () -> Unit,
    onCreatePlaylist: (String, String, List<String>) -> Unit,
    onDeletePlaylist: (PlaylistSummary) -> Unit,
    onAddTrackToPlaylist: (PlaylistSummary, ItemSummary) -> Unit,
    onPlayPlaylist: (PlaylistSummary) -> Unit,
    onPinPlaylistOffline: (PlaylistSummary) -> Unit,
    onShareItem: (ItemSummary) -> Unit,
    onRefreshCloudMusic: () -> Unit,
    onDiscoverPlaylistsQuery: (String) -> Unit,
    onCreateCloudPlaylist: (String, String, Boolean) -> Unit,
    onToggleFollowPlaylist: (String) -> Unit,
    onToggleLikePlaylist: (String) -> Unit,
    onAddPlaylistCollaborator: (String, String) -> Unit,
    onRefreshOnDeviceMixes: () -> Unit,
    onPlayRecommendedMix: (OnDeviceMixSummary) -> Unit,
    onSyncTasteSignals: () -> Unit,
    onWithdrawTasteSignals: () -> Unit,
    onComputeWrapped: (String) -> com.roxifile.mobile.core.ListeningWrappedSummary,
    modifier: Modifier = Modifier,
) {
    val semantic = LocalRoxiSemanticColors.current
    val context = androidx.compose.ui.platform.LocalContext.current
    var subTab by remember { mutableStateOf(MusicSubTab.TRACKS) }
    var showCreatePlaylistDialog by remember { mutableStateOf(false) }
    var showWrappedDialog by remember { mutableStateOf(false) }
    var wrappedPeriod by remember { mutableStateOf("monthly") }
    var saveQueueAsPlaylist by remember { mutableStateOf(false) }
    var addToPlaylistTarget by remember { mutableStateOf<ItemSummary?>(null) }

    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = strings.musicTitle,
                    style = MaterialTheme.typography.titleLarge,
                    color = MaterialTheme.colorScheme.onBackground,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedButton(
                        onClick = { showWrappedDialog = true },
                        shape = RoundedCornerShape(10.dp),
                    ) {
                        Text(strings.wrappedActionLabel, maxLines = 1)
                    }
                    OutlinedButton(
                        onClick = onRequestSyncAudioFolder,
                        shape = RoundedCornerShape(10.dp),
                    ) {
                        Icon(Icons.Outlined.FolderOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(strings.musicSyncFolderAction)
                    }
                }
            }
        }

        item {
            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                SegmentedButton(
                    selected = subTab == MusicSubTab.TRACKS,
                    onClick = { subTab = MusicSubTab.TRACKS },
                    shape = SegmentedButtonDefaults.itemShape(0, 4),
                ) { Text(strings.musicTabTracks, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                SegmentedButton(
                    selected = subTab == MusicSubTab.PLAYLISTS,
                    onClick = {
                        subTab = MusicSubTab.PLAYLISTS
                        if (state.serverLink != null) onRefreshCloudMusic()
                    },
                    shape = SegmentedButtonDefaults.itemShape(1, 4),
                ) { Text(strings.musicTabPlaylists, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                SegmentedButton(
                    selected = subTab == MusicSubTab.DISCOVER,
                    onClick = {
                        subTab = MusicSubTab.DISCOVER
                        onRefreshOnDeviceMixes()
                        if (state.serverLink != null) onRefreshCloudMusic()
                    },
                    shape = SegmentedButtonDefaults.itemShape(2, 4),
                ) { Text(strings.musicTabDiscover, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                SegmentedButton(
                    selected = subTab == MusicSubTab.QUEUE,
                    onClick = { subTab = MusicSubTab.QUEUE },
                    shape = SegmentedButtonDefaults.itemShape(3, 4),
                ) { Text("${strings.musicTabQueue} (${state.musicPlayer.queue.size})", maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }

        when (subTab) {
            MusicSubTab.TRACKS -> {
                if (state.allAudioItems.isEmpty()) {
                    item {
                        EmptyStatePanel(
                            icon = Icons.Outlined.LibraryMusic,
                            title = strings.musicEmptyTitle,
                            body = strings.musicEmptyBody,
                        )
                    }
                } else {
                    itemsIndexed(state.allAudioItems, key = { _, t -> t.id }) { idx, track ->
                        val isCurrent = state.musicPlayer.currentItem?.id == track.id
                        AudioTrackRow(
                            track = track,
                            isCurrent = isCurrent,
                            isPlaying = isCurrent && state.musicPlayer.isPlaying,
                            isCached = track.id in state.cachedItemIds,
                            language = state.language,
                            strings = strings,
                            onPlay = {
                                if (isCurrent) onTogglePlayPause() else onPlayQueue(state.allAudioItems, idx)
                            },
                            onAddToQueue = { onAddToQueue(track) },
                            onAddToPlaylist = { addToPlaylistTarget = track },
                            onToggleFavorite = { onToggleFavorite(track) },
                            onSetRating = { r -> onSetRating(track, r) },
                            onShare = { onShareItem(track) },
                        )
                    }
                }
            }

            MusicSubTab.PLAYLISTS -> {
                item {
                    Button(
                        onClick = {
                            saveQueueAsPlaylist = false
                            showCreatePlaylistDialog = true
                        },
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(strings.musicCreatePlaylistAction)
                    }
                }
                if (state.playlists.isEmpty()) {
                    item {
                        EmptyStatePanel(
                            icon = Icons.Outlined.QueueMusic,
                            title = strings.musicPlaylistsLabel,
                            body = strings.musicPlaylistsEmpty,
                        )
                    }
                } else {
                    items(state.playlists, key = { it.id }) { pl ->
                        val count = state.playlistTrackCounts[pl.id] ?: 0
                        RoxiCard {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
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
                                        Text(
                                            text = listOfNotNull(
                                                "$count",
                                                pl.description.takeIf { it.isNotBlank() },
                                            ).joinToString(" · "),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    IconButton(onClick = { onDeletePlaylist(pl) }) {
                                        Icon(
                                            imageVector = Icons.Outlined.DeleteOutline,
                                            contentDescription = strings.actionDelete,
                                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Button(
                                        onClick = { onPlayPlaylist(pl) },
                                        enabled = count > 0,
                                        modifier = Modifier.weight(1f),
                                    ) {
                                        Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(modifier = Modifier.size(4.dp))
                                        Text(strings.musicPlayPlaylist)
                                    }
                                    OutlinedButton(
                                        onClick = { onPinPlaylistOffline(pl) },
                                        enabled = count > 0,
                                        modifier = Modifier.weight(1f),
                                    ) {
                                        Icon(Icons.Outlined.OfflinePin, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(modifier = Modifier.size(4.dp))
                                        Text(strings.musicPinPlaylistOffline)
                                    }
                                }
                            }
                        }
                    }
                }
                if (state.serverLink != null) {
                    item {
                        var cloudName by remember { mutableStateOf("") }
                        var cloudVis by remember { mutableStateOf("public") }
                        var cloudCollab by remember { mutableStateOf(true) }
                        var collabEmail by remember { mutableStateOf("") }
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            HorizontalDivider()
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(strings.musicCloudPlaylistsTitle, style = MaterialTheme.typography.titleMedium)
                                IconButton(onClick = onRefreshCloudMusic) {
                                    Icon(Icons.Outlined.Refresh, contentDescription = strings.settingsRefreshSnapshot)
                                }
                            }
                            RoxiCard {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    OutlinedTextField(
                                        value = cloudName,
                                        onValueChange = { cloudName = it },
                                        label = { Text(strings.musicPlaylistNameLabel) },
                                        singleLine = true,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                    OutlinedTextField(
                                        value = cloudVis,
                                        onValueChange = { cloudVis = it.trim().lowercase() },
                                        label = { Text(strings.musicVisibilityLabel) },
                                        singleLine = true,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(strings.musicCollaborativeLabel, style = MaterialTheme.typography.bodySmall)
                                        Switch(checked = cloudCollab, onCheckedChange = { cloudCollab = it })
                                    }
                                    Button(
                                        onClick = {
                                            if (cloudName.isNotBlank()) {
                                                onCreateCloudPlaylist(cloudName.trim(), cloudVis, cloudCollab)
                                                cloudName = ""
                                            }
                                        },
                                        enabled = !state.cloudMusic.busy && cloudName.isNotBlank(),
                                        modifier = Modifier.fillMaxWidth(),
                                    ) { Text(strings.musicCloudPlaylistCreate) }
                                }
                            }
                            state.cloudMusic.cloudPlaylists.forEach { cp ->
                                RoxiCard {
                                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Text(cp.name, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                                StatusPill(cp.visibility, semantic.okBg, semantic.okFg)
                                                if (cp.allowContributorCopy) {
                                                    StatusPill(strings.musicCopyAuthorizedBadge, semantic.okBg, semantic.okFg)
                                                }
                                            }
                                        }
                                        if (cp.collaborative) {
                                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                                                OutlinedTextField(
                                                    value = collabEmail,
                                                    onValueChange = { collabEmail = it },
                                                    label = { Text(strings.musicCollaboratorEmailHint) },
                                                    singleLine = true,
                                                    modifier = Modifier.weight(1f),
                                                )
                                                OutlinedButton(
                                                    onClick = {
                                                        if (collabEmail.contains("@")) {
                                                            onAddPlaylistCollaborator(cp.id, collabEmail.trim())
                                                            collabEmail = ""
                                                        }
                                                    },
                                                ) { Text(strings.actionAdd) }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            MusicSubTab.DISCOVER -> {
                val mixes = state.recommendations.onDeviceMixes
                item {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(
                            modifier = Modifier.weight(1f),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(strings.recOnDeviceTitle, modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                            StatusPill(strings.recOnDeviceBadge, semantic.okBg, semantic.okFg)
                        }
                        IconButton(onClick = onRefreshOnDeviceMixes) {
                            Icon(Icons.Outlined.Refresh, contentDescription = strings.settingsRefreshSnapshot)
                        }
                    }
                }
                if (mixes.isEmpty()) {
                    item {
                        Text(
                            text = strings.recNoLocalMixesHint,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                } else {
                    items(mixes, key = { "mix_${it.id}" }) { mix ->
                        val title = if (state.language == AppLanguage.FA) mix.titleFa else mix.titleEn
                        val subtitle = if (state.language == AppLanguage.FA) mix.subtitleFa else mix.subtitleEn
                        RoxiCard {
                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(title, modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Button(onClick = { onPlayRecommendedMix(mix) }, enabled = mix.tracks.any { it.itemId in state.cachedItemIds }) {
                                        Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(modifier = Modifier.size(4.dp))
                                        Text(strings.recPlayMixAction)
                                    }
                                }
                                Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                if (mix.tracks.none { it.itemId in state.cachedItemIds }) {
                                    Text(strings.msgAudioNotCached, style = MaterialTheme.typography.labelSmall)
                                }
                                Text(
                                    text = "${mix.tracks.size} · ${mix.tracks.take(3).joinToString(", ") { it.name }}",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }

                if (state.serverLink == null) {
                    item {
                        EmptyStatePanel(
                            icon = Icons.Outlined.QueueMusic,
                            title = strings.hubNotConnectedTitle,
                            body = strings.hubNotConnectedBody,
                        )
                    }
                } else {
                    val cloudRec = state.recommendations.cloudRecommendations
                    item {
                        RoxiCard {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(strings.recTasteGraphTitle, modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                                    StatusPill(
                                        label = when (cloudRec?.tasteConsentGranted) {
                                            true -> strings.recTasteConsentOn
                                            false -> strings.recTasteConsentOff
                                            null -> strings.recTasteUnknown
                                        },
                                        backgroundColor = if (cloudRec?.tasteConsentGranted == true) semantic.okBg else semantic.warnBg,
                                        contentColor = if (cloudRec?.tasteConsentGranted == true) semantic.okFg else semantic.warnFg,
                                    )
                                }
                                Text(
                                    text = strings.recTasteDisclosure,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    val busy = state.recommendations.loading || state.recommendations.syncingTaste
                                    if (cloudRec?.tasteConsentGranted == true) {
                                        OutlinedButton(
                                            onClick = onSyncTasteSignals,
                                            enabled = !busy,
                                            modifier = Modifier.weight(1f),
                                        ) { Text(strings.recSyncTasteAction, maxLines = 1) }
                                        OutlinedButton(
                                            onClick = onWithdrawTasteSignals,
                                            enabled = !busy,
                                            modifier = Modifier.weight(1f),
                                        ) { Text(strings.recWithdrawTasteAction, maxLines = 1) }
                                    } else {
                                        OutlinedButton(onClick = onRefreshCloudMusic, enabled = !busy) {
                                            Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                                            Spacer(modifier = Modifier.size(4.dp))
                                            Text(strings.settingsRefreshSnapshot)
                                        }
                                    }
                                }
                                state.recommendations.lastStatus?.let { status ->
                                    Text(status, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                if (cloudRec?.tasteConsentGranted == true && cloudRec.collaborativeClusters.isNotEmpty()) {
                                    Text(
                                        text = cloudRec.collaborativeClusters.take(4).joinToString(" · ") {
                                            "${it.label} (${it.contributorCount})"
                                        },
                                        style = MaterialTheme.typography.bodySmall,
                                    )
                                }
                            }
                        }
                    }

                    if (cloudRec != null && cloudRec.curatorPlaylists.isNotEmpty()) {
                        item {
                            Text(strings.recCuratedTitle, style = MaterialTheme.typography.titleMedium)
                        }
                        items(cloudRec.curatorPlaylists, key = { "cur_${it.playlist.id}" }) { cur ->
                            val pl = cur.playlist
                            val followed = pl.id in state.cloudMusic.followedIds
                            val liked = pl.id in state.cloudMusic.likedIds
                            RoxiCard {
                                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(pl.name, modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        StatusPill("${strings.recMatchScorePrefix}: ${cur.matchScore}", semantic.okBg, semantic.okFg)
                                    }
                                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                        Text(
                                            text = "${strings.recCuratorPrefix}: ${cur.curatorName}",
                                            modifier = Modifier.weight(1f),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        if (pl.trackCount > 0 && cur.copyAuthorizedTracks == pl.trackCount && pl.allowContributorCopy) {
                                            StatusPill(strings.musicCopyAuthorizedBadge, semantic.okBg, semantic.okFg)
                                        }
                                    }
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                        OutlinedButton(onClick = { onToggleFollowPlaylist(pl.id) }, modifier = Modifier.weight(1f)) {
                                            Text("${if (followed) strings.musicUnfollowAction else strings.musicFollowAction} (${pl.followerCount})", maxLines = 1)
                                        }
                                        OutlinedButton(onClick = { onToggleLikePlaylist(pl.id) }, modifier = Modifier.weight(1f)) {
                                            Text("${if (liked) strings.musicUnlikeAction else strings.musicLikeAction} (${pl.likeCount})", maxLines = 1)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    item {
                        var queryDraft by remember(state.cloudMusic.discoverQuery) { mutableStateOf(state.cloudMusic.discoverQuery) }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            OutlinedTextField(
                                value = queryDraft,
                                onValueChange = { queryDraft = it },
                                label = { Text(strings.musicDiscoverSearchHint) },
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                            )
                            OutlinedButton(onClick = { onDiscoverPlaylistsQuery(queryDraft.trim()) }) {
                                Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                    if (state.cloudMusic.verifiedCurators.isNotEmpty()) {
                        item {
                            Text(
                                strings.musicVerifiedCuratorsTitle,
                                style = MaterialTheme.typography.titleSmall,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        items(state.cloudMusic.verifiedCurators, key = { "cur_${it.handle}" }) { cur ->
                            RoxiCard {
                                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            "${cur.displayName} (@${cur.handle})",
                                            style = MaterialTheme.typography.titleMedium,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        StatusPill(strings.musicCuratorVerifiedBadge, semantic.okBg, semantic.okFg)
                                    }
                                    if (cur.bio.isNotBlank()) {
                                        Text(cur.bio, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                    Text(
                                        "${cur.publicPlaylistCount} playlists · ${cur.followerCount} followers" +
                                            if (cur.acceptsFanSupport) " · ${strings.musicCuratorSupportsFans}" else "",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }
                    }
                    if (state.cloudMusic.discoveredPlaylists.isEmpty()) {
                        item {
                            EmptyStatePanel(
                                icon = Icons.Outlined.LibraryMusic,
                                title = strings.musicTabDiscover,
                                body = strings.musicDiscoverEmpty,
                            )
                        }
                    } else {
                        items(state.cloudMusic.discoveredPlaylists, key = { "disc_${it.id}" }) { pl ->
                            val followed = pl.id in state.cloudMusic.followedIds
                            val liked = pl.id in state.cloudMusic.likedIds
                            RoxiCard {
                                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(pl.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        if (pl.allowContributorCopy) {
                                            StatusPill(strings.musicCopyAuthorizedBadge, semantic.okBg, semantic.okFg)
                                        }
                                    }
                                    if (pl.description.isNotBlank()) {
                                        Text(pl.description, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                        OutlinedButton(onClick = { onToggleFollowPlaylist(pl.id) }, modifier = Modifier.weight(1f)) {
                                            Text("${if (followed) strings.musicUnfollowAction else strings.musicFollowAction} (${pl.followerCount})", maxLines = 1)
                                        }
                                        OutlinedButton(onClick = { onToggleLikePlaylist(pl.id) }, modifier = Modifier.weight(1f)) {
                                            Icon(
                                                imageVector = if (liked) Icons.Outlined.Favorite else Icons.Outlined.FavoriteBorder,
                                                contentDescription = null,
                                                modifier = Modifier.size(16.dp),
                                            )
                                            Spacer(modifier = Modifier.size(4.dp))
                                            Text("${if (liked) strings.musicUnlikeAction else strings.musicLikeAction} (${pl.likeCount})", maxLines = 1)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            MusicSubTab.QUEUE -> {
                if (state.musicPlayer.queue.isEmpty()) {
                    item {
                        EmptyStatePanel(
                            icon = Icons.Outlined.QueueMusic,
                            title = strings.musicTabQueue,
                            body = strings.musicQueueEmpty,
                        )
                    }
                } else {
                    item {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(
                                onClick = {
                                    saveQueueAsPlaylist = true
                                    showCreatePlaylistDialog = true
                                },
                                modifier = Modifier.weight(1f),
                            ) { Text(strings.musicSaveQueueAsPlaylist) }
                            OutlinedButton(
                                onClick = onClearQueue,
                            ) { Text(strings.musicClearQueue) }
                        }
                    }
                    itemsIndexed(state.musicPlayer.queue, key = { idx, t -> "${t.id}:$idx" }) { idx, track ->
                        val isCurrent = idx == state.musicPlayer.queueIndex
                        RoxiCard(onClick = { onPlayQueue(state.musicPlayer.queue, idx) }) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = "${idx + 1}.",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = if (isCurrent) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                Text(
                                    text = track.name,
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = if (isCurrent) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                IconButton(
                                    onClick = { onMoveQueueItem(idx, idx - 1) },
                                    enabled = idx > 0,
                                    modifier = Modifier.size(32.dp),
                                ) { Icon(Icons.Outlined.ArrowUpward, contentDescription = null, modifier = Modifier.size(16.dp)) }
                                IconButton(
                                    onClick = { onMoveQueueItem(idx, idx + 1) },
                                    enabled = idx < state.musicPlayer.queue.lastIndex,
                                    modifier = Modifier.size(32.dp),
                                ) { Icon(Icons.Outlined.ArrowDownward, contentDescription = null, modifier = Modifier.size(16.dp)) }
                                IconButton(
                                    onClick = { onRemoveFromQueue(idx) },
                                    modifier = Modifier.size(32.dp),
                                ) { Icon(Icons.Outlined.Close, contentDescription = null, modifier = Modifier.size(16.dp)) }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showWrappedDialog) {
        val wrapped = remember(wrappedPeriod, state.language, state.allAudioItems.size) {
            runCatching { onComputeWrapped(wrappedPeriod) }.getOrNull()
        }
        AlertDialog(
            onDismissRequest = { showWrappedDialog = false },
            title = { Text(strings.wrappedTitle) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(
                            onClick = { wrappedPeriod = "monthly" },
                            modifier = Modifier.weight(1f),
                        ) { Text(strings.wrappedMonthly, maxLines = 1) }
                        OutlinedButton(
                            onClick = { wrappedPeriod = "yearly" },
                            modifier = Modifier.weight(1f),
                        ) { Text(strings.wrappedYearly, maxLines = 1) }
                    }
                    if (wrapped != null) {
                        Text(
                            text = "${wrapped.periodLabel} · ${wrapped.totalPlays} plays · ${wrapped.totalListenedMinutes} min · ${wrapped.uniqueTracks} tracks (${wrapped.completionRatePct}%)",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        if (wrapped.topArtists.isNotEmpty()) {
                            Text(
                                text = wrapped.topArtists.take(3).joinToString(" · ") { "${it.label} (${it.plays})" },
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        if (wrapped.excludedProtectedCount > 0L) {
                            Text(
                                text = "${strings.wrappedExcludedNote}: ${wrapped.excludedProtectedCount}",
                                style = MaterialTheme.typography.labelSmall,
                                color = semantic.okFg,
                            )
                        } else {
                            Text(
                                text = strings.wrappedExcludedNote,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            },
            dismissButton = {
                TextButton(onClick = { showWrappedDialog = false }) { Text(strings.wrappedClose) }
            },
            confirmButton = {
                Button(
                    enabled = wrapped != null,
                    onClick = {
                        wrapped?.let { w ->
                            val text = com.roxifile.mobile.plg.PlgDeepLinkParser.buildWrappedShareText(
                                w,
                                isFa = state.language == AppLanguage.FA,
                            )
                            val sendIntent = android.content.Intent(android.content.Intent.ACTION_SEND).apply {
                                type = "text/plain"
                                putExtra(android.content.Intent.EXTRA_TEXT, text)
                            }
                            context.startActivity(android.content.Intent.createChooser(sendIntent, strings.wrappedTitle))
                        }
                    },
                ) { Text(strings.wrappedShareTextAction) }
            },
        )
    }

    if (showCreatePlaylistDialog) {
        var name by remember { mutableStateOf("") }
        var desc by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showCreatePlaylistDialog = false },
            title = { Text(strings.musicCreatePlaylistAction) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = name,
                        onValueChange = { name = it },
                        label = { Text(strings.musicPlaylistNameLabel) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = desc,
                        onValueChange = { desc = it },
                        label = { Text(strings.musicPlaylistDescLabel) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { showCreatePlaylistDialog = false }) { Text(strings.actionCancel) }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val trimmed = name.trim()
                        if (trimmed.isNotEmpty()) {
                            val ids = if (saveQueueAsPlaylist) state.musicPlayer.queue.map { it.id } else emptyList()
                            onCreatePlaylist(trimmed, desc.trim(), ids)
                            showCreatePlaylistDialog = false
                        }
                    },
                ) { Text(strings.actionCreate) }
            },
        )
    }

    addToPlaylistTarget?.let { track ->
        AlertDialog(
            onDismissRequest = { addToPlaylistTarget = null },
            title = { Text(strings.musicAddToPlaylist) },
            text = {
                if (state.playlists.isEmpty()) {
                    Text(strings.musicPlaylistsEmpty, style = MaterialTheme.typography.bodySmall)
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        state.playlists.forEach { pl ->
                            OutlinedButton(
                                onClick = {
                                    onAddTrackToPlaylist(pl, track)
                                    addToPlaylistTarget = null
                                },
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text(pl.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { addToPlaylistTarget = null }) { Text(strings.actionClose) }
            },
        )
    }
}

@Composable
private fun AudioTrackRow(
    track: ItemSummary,
    isCurrent: Boolean,
    isPlaying: Boolean,
    isCached: Boolean,
    language: AppLanguage,
    strings: AppStrings,
    onPlay: () -> Unit,
    onAddToQueue: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onToggleFavorite: () -> Unit,
    onSetRating: (Int?) -> Unit,
    onShare: () -> Unit,
) {
    val semantic = LocalRoxiSemanticColors.current
    RoxiCard(onClick = onPlay) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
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
                                if (track.playCount > 0L) "${track.playCount} ${strings.musicPlaysSuffix}" else null,
                            ).joinToString(" · "),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                IconButton(onClick = onPlay) {
                    Icon(
                        imageVector = if (isPlaying) Icons.Outlined.Pause else Icons.Outlined.PlayArrow,
                        contentDescription = strings.actionPlayAudio,
                        tint = MaterialTheme.colorScheme.primary,
                    )
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (isCached) {
                        StatusPill(
                            label = strings.musicCachedBadge,
                            backgroundColor = semantic.okBg,
                            contentColor = semantic.okFg,
                            icon = Icons.Outlined.OfflinePin,
                        )
                    }
                    if (track.isProtected) {
                        ProtectionBadge(isProtected = true, strings = strings)
                    }
                    for (star in 1..5) {
                        val filled = (track.rating ?: 0) >= star
                        IconButton(
                            onClick = { onSetRating(if (track.rating == star) null else star) },
                            modifier = Modifier.size(24.dp),
                        ) {
                            Icon(
                                imageVector = if (filled) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                                contentDescription = "$star",
                                tint = if (filled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(15.dp),
                            )
                        }
                    }
                }
                Row {
                    IconButton(onClick = onToggleFavorite, modifier = Modifier.size(32.dp)) {
                        Icon(
                            imageVector = if (track.favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                            contentDescription = strings.actionFavorite,
                            tint = if (track.favorite) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                    IconButton(onClick = onAddToQueue, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.QueueMusic, contentDescription = strings.musicAddToQueue, modifier = Modifier.size(18.dp))
                    }
                    IconButton(onClick = onAddToPlaylist, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.PlaylistAdd, contentDescription = strings.musicAddToPlaylist, modifier = Modifier.size(18.dp))
                    }
                    IconButton(onClick = onShare, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.Share, contentDescription = strings.musicShareTrack, modifier = Modifier.size(18.dp))
                    }
                }
            }
        }
    }
}

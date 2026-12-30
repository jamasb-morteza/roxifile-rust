package com.roxifile.mobile.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Backup
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.NavigateBefore
import androidx.compose.material.icons.outlined.NavigateNext
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material.icons.outlined.Videocam
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.roxifile.mesh.SafStorageBridge
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.gallery.CameraBackupPolicy
import com.roxifile.mobile.gallery.LocalThumbnailLoader
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.RoxiAppUiState
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private enum class GalleryFilter { ALL, PHOTOS, VIDEOS, PROTECTED }

@Composable
fun GalleryScreen(
    state: RoxiAppUiState,
    strings: AppStrings,
    thumbnailLoader: LocalThumbnailLoader?,
    onToggleFavorite: (ItemSummary) -> Unit,
    onUpdateCameraBackup: (CameraBackupPolicy) -> Unit,
    onPickCameraFolder: () -> Unit,
    onRunCameraBackupNow: () -> Unit,
    onOpenVaultForDrive: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    var filter by remember { mutableStateOf(GalleryFilter.ALL) }
    var backupExpanded by remember { mutableStateOf(false) }
    var lightboxIndex by remember { mutableStateOf<Int?>(null) }

    val filtered = remember(state.allMediaItems, filter) {
        when (filter) {
            GalleryFilter.ALL -> state.allMediaItems
            GalleryFilter.PHOTOS -> state.allMediaItems.filter { it.kind == ItemKind.IMAGE && !it.isProtected }
            GalleryFilter.VIDEOS -> state.allMediaItems.filter { it.kind == ItemKind.VIDEO && !it.isProtected }
            GalleryFilter.PROTECTED -> state.allMediaItems.filter { it.isProtected }
        }
    }
    val dateFmt = remember { SimpleDateFormat("yyyy-MM-dd", Locale.US) }
    val grouped = remember(filtered) {
        filtered.groupBy { dateFmt.format(Date(it.createdAtUnix * 1000L)) }
            .entries
            .sortedByDescending { it.key }
    }

    LazyVerticalGrid(
        columns = GridCells.Adaptive(minSize = 148.dp),
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            Text(
                text = strings.galleryTitle,
                style = MaterialTheme.typography.titleLarge,
                color = MaterialTheme.colorScheme.onBackground,
            )
        }

        item(span = { GridItemSpan(maxLineSpan) }) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilterChip(filter == GalleryFilter.ALL, { filter = GalleryFilter.ALL }, { Text(strings.galleryFilterAll) })
                FilterChip(filter == GalleryFilter.PHOTOS, { filter = GalleryFilter.PHOTOS }, { Text(strings.galleryFilterPhotos) })
                FilterChip(filter == GalleryFilter.VIDEOS, { filter = GalleryFilter.VIDEOS }, { Text(strings.galleryFilterVideos) })
                FilterChip(filter == GalleryFilter.PROTECTED, { filter = GalleryFilter.PROTECTED }, { Text(strings.galleryFilterProtected) })
            }
        }

        item(span = { GridItemSpan(maxLineSpan) }) {
            CameraBackupCard(
                policy = state.cameraBackup,
                drives = state.drives,
                expanded = backupExpanded,
                strings = strings,
                onToggleExpanded = { backupExpanded = !backupExpanded },
                onUpdatePolicy = onUpdateCameraBackup,
                onPickFolder = onPickCameraFolder,
                onRunNow = onRunCameraBackupNow,
            )
        }

        if (filtered.isEmpty()) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                EmptyStatePanel(
                    icon = Icons.Outlined.Image,
                    title = strings.galleryEmptyTitle,
                    body = strings.galleryEmptyBody,
                )
            }
        } else {
            grouped.forEach { (dateLabel, itemsInDay) ->
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        text = "$dateLabel (${itemsInDay.size})",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 6.dp),
                    )
                }
                items(itemsInDay, key = { it.id }) { media ->
                    val globalIdx = filtered.indexOfFirst { it.id == media.id }
                    GalleryTileCard(
                        media = media,
                        state = state,
                        strings = strings,
                        thumbnailLoader = thumbnailLoader,
                        onClick = {
                            if (media.isProtected) {
                                onOpenVaultForDrive(media.driveId)
                            } else if (globalIdx >= 0) {
                                lightboxIndex = globalIdx
                            }
                        },
                    )
                }
            }
        }
    }

    val openIdx = lightboxIndex
    if (openIdx != null && openIdx in filtered.indices) {
        MediaLightboxDialog(
            items = filtered,
            currentIndex = openIdx,
            state = state,
            strings = strings,
            thumbnailLoader = thumbnailLoader,
            onDismiss = { lightboxIndex = null },
            onNavigate = { nextIdx -> lightboxIndex = nextIdx },
            onToggleFavorite = onToggleFavorite,
        )
    }
}

@Composable
private fun GalleryTileCard(
    media: ItemSummary,
    state: RoxiAppUiState,
    strings: AppStrings,
    thumbnailLoader: LocalThumbnailLoader?,
    onClick: () -> Unit,
) {
    var thumb by remember(media.id) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(media.id, media.isProtected) {
        thumb = if (!media.isProtected && thumbnailLoader != null) {
            thumbnailLoader.loadThumbnail(media)
        } else {
            null
        }
    }
    RoxiCard(onClick = onClick) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(4f / 3f),
                color = MaterialTheme.colorScheme.surfaceVariant,
                shape = RoundedCornerShape(10.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    val bmp = thumb
                    if (bmp != null && !media.isProtected) {
                        Image(
                            bitmap = bmp.asImageBitmap(),
                            contentDescription = media.name,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else {
                        Icon(
                            imageVector = when {
                                media.isProtected -> Icons.Outlined.Lock
                                media.kind == ItemKind.VIDEO -> Icons.Outlined.Videocam
                                else -> Icons.Outlined.Image
                            },
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(30.dp),
                        )
                    }
                }
            }
            Text(
                text = media.name,
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = Formatters.formatBytes(media.sizeBytes, state.language),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (media.isProtected) {
                    ProtectionBadge(isProtected = true, strings = strings)
                }
            }
        }
    }
}

@Composable
private fun CameraBackupCard(
    policy: CameraBackupPolicy,
    drives: List<com.roxifile.mobile.core.DriveSummary>,
    expanded: Boolean,
    strings: AppStrings,
    onToggleExpanded: () -> Unit,
    onUpdatePolicy: (CameraBackupPolicy) -> Unit,
    onPickFolder: () -> Unit,
    onRunNow: () -> Unit,
) {
    RoxiCard(onClick = onToggleExpanded) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(Icons.Outlined.Backup, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                    Column {
                        Text(strings.galleryBackupTitle, style = MaterialTheme.typography.titleMedium)
                        Text(
                            text = policy.lastStatusMessage ?: strings.galleryBackupOffHint,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Icon(
                    imageVector = if (expanded) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
                    contentDescription = null,
                )
            }
            if (expanded) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(strings.galleryBackupEnabled, style = MaterialTheme.typography.bodySmall)
                    Switch(
                        checked = policy.enabled,
                        onCheckedChange = { checked -> onUpdatePolicy(policy.copy(enabled = checked)) },
                    )
                }
                OutlinedButton(
                    onClick = onPickFolder,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Outlined.FolderOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(
                        text = policy.sourceTreeUri?.let { SafStorageBridge.friendlyTreeLabel(it) }
                            ?: strings.galleryBackupPickFolder,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (drives.isNotEmpty()) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        drives.forEach { d ->
                            FilterChip(
                                selected = policy.destinationDriveId == d.id,
                                onClick = { onUpdatePolicy(policy.copy(destinationDriveId = d.id)) },
                                label = { Text(d.label, maxLines = 1) },
                            )
                        }
                    }
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    FilterChip(policy.wifiOnly, { onUpdatePolicy(policy.copy(wifiOnly = !policy.wifiOnly)) }, { Text(strings.galleryBackupWifiOnly) })
                    FilterChip(policy.chargingOnly, { onUpdatePolicy(policy.copy(chargingOnly = !policy.chargingOnly)) }, { Text(strings.galleryBackupChargingOnly) })
                    FilterChip(policy.includeVideos, { onUpdatePolicy(policy.copy(includeVideos = !policy.includeVideos)) }, { Text(strings.galleryBackupIncludeVideos) })
                }
                Button(
                    onClick = onRunNow,
                    enabled = policy.enabled && !policy.sourceTreeUri.isNullOrBlank() && !policy.destinationDriveId.isNullOrBlank(),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(strings.galleryBackupRunNow)
                }
            }
        }
    }
}

@Composable
private fun MediaLightboxDialog(
    items: List<ItemSummary>,
    currentIndex: Int,
    state: RoxiAppUiState,
    strings: AppStrings,
    thumbnailLoader: LocalThumbnailLoader?,
    onDismiss: () -> Unit,
    onNavigate: (Int) -> Unit,
    onToggleFavorite: (ItemSummary) -> Unit,
) {
    val item = items[currentIndex]
    var fullBitmap by remember(item.id) { mutableStateOf<Bitmap?>(null) }
    var scale by remember(item.id) { mutableFloatStateOf(1f) }
    LaunchedEffect(item.id) {
        fullBitmap = if (!item.isProtected && thumbnailLoader != null) {
            thumbnailLoader.loadFullImage(item)
        } else {
            null
        }
    }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.96f)),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .pointerInput(item.id) {
                        detectTapGestures(onDoubleTap = { scale = if (scale > 1.2f) 1f else 2.5f })
                    }
                    .pointerInput(item.id) {
                        detectTransformGestures { _, _, zoom, _ ->
                            scale = (scale * zoom).coerceIn(1f, 4f)
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                val bmp = fullBitmap
                if (bmp != null) {
                    Image(
                        bitmap = bmp.asImageBitmap(),
                        contentDescription = item.name,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxSize()
                            .graphicsLayer(scaleX = scale, scaleY = scale),
                    )
                } else {
                    Text(
                        text = if (item.isProtected) strings.galleryProtectedPreviewBlocked else item.name,
                        color = Color.White,
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(12.dp)
                    .align(Alignment.TopCenter),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Outlined.Close, contentDescription = strings.actionClose, tint = Color.White)
                }
                Text(
                    text = item.name,
                    color = Color.White,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                )
                IconButton(onClick = { onToggleFavorite(item) }) {
                    Icon(
                        imageVector = if (item.favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                        contentDescription = strings.actionFavorite,
                        tint = Color.White,
                    )
                }
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(16.dp)
                    .align(Alignment.BottomCenter),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(
                    onClick = { onNavigate((currentIndex - 1).coerceAtLeast(0)) },
                    enabled = currentIndex > 0,
                ) {
                    Icon(Icons.Outlined.NavigateBefore, contentDescription = null, tint = Color.White)
                }
                Text(
                    text = "${Formatters.formatBytes(item.sizeBytes, state.language)} · ${item.mimeType}",
                    color = Color.White.copy(alpha = 0.85f),
                    style = MaterialTheme.typography.bodySmall,
                )
                IconButton(
                    onClick = { onNavigate((currentIndex + 1).coerceAtMost(items.lastIndex)) },
                    enabled = currentIndex < items.lastIndex,
                ) {
                    Icon(Icons.Outlined.NavigateNext, contentDescription = null, tint = Color.White)
                }
            }
        }
    }
}

package com.roxifile.mobile.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AudioFile
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.CreateNewFolder
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.DriveFileRenameOutline
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Label
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.RestoreFromTrash
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material.icons.outlined.UploadFile
import androidx.compose.material.icons.outlined.Videocam
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.FolderSummary
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.RoxiAppUiState

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FilesScreen(
    state: RoxiAppUiState,
    strings: AppStrings,
    onSelectDrive: (String) -> Unit,
    onGoToDrives: () -> Unit,
    onSearchQueryChange: (String) -> Unit,
    onToggleTrash: () -> Unit,
    onOpenFolder: (FolderSummary) -> Unit,
    onNavigateBreadcrumb: (Int) -> Unit,
    onCreateFolder: (String) -> Unit,
    onDeleteFolder: (FolderSummary) -> Unit,
    onRequestImportFile: () -> Unit,
    onRequestScanSaf: () -> Unit,
    onOpenVault: () -> Unit,
    onToggleFavorite: (ItemSummary) -> Unit,
    onRenameItem: (ItemSummary, String) -> Unit,
    onLoadItemTags: (String) -> Unit,
    onSaveItemTags: (ItemSummary, List<String>) -> Unit,
    onSetItemOfflinePinned: (ItemSummary, Boolean) -> Unit,
    onPlayAudio: (ItemSummary) -> Unit,
    onShareItem: (ItemSummary) -> Unit,
    onOpenSharingHub: () -> Unit,
    onSetItemTrashed: (ItemSummary, Boolean) -> Unit,
    onDeleteItemPermanently: (ItemSummary) -> Unit,
    modifier: Modifier = Modifier,
) {
    var showNewFolderDialog by remember { mutableStateOf(false) }
    var inspectedItem by remember { mutableStateOf<ItemSummary?>(null) }
    var renameTarget by remember { mutableStateOf<ItemSummary?>(null) }
    var tagsTarget by remember { mutableStateOf<ItemSummary?>(null) }
    var deleteTarget by remember { mutableStateOf<ItemSummary?>(null) }

    val isSearching = state.searchQuery.isNotBlank()
    val visibleItems = if (isSearching) state.searchResults else state.items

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
                    text = strings.filesTitle,
                    style = MaterialTheme.typography.titleLarge,
                    color = MaterialTheme.colorScheme.onBackground,
                )
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = onOpenSharingHub) {
                        Icon(
                            imageVector = Icons.Outlined.Share,
                            contentDescription = strings.hubTitle,
                        )
                    }
                    FilterChip(
                        selected = state.showTrash,
                        onClick = onToggleTrash,
                        label = { Text(strings.filesTrashToggle) },
                        leadingIcon = {
                            Icon(
                                imageVector = Icons.Outlined.DeleteOutline,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                        },
                    )
                }
            }
        }

        if (state.drives.isEmpty()) {
            item {
                EmptyStatePanel(
                    icon = Icons.Outlined.FolderOpen,
                    title = strings.filesNoDrivesTitle,
                    body = strings.filesNoDrivesBody,
                    action = {
                        Button(onClick = onGoToDrives) {
                            Text(strings.drivesAddButton)
                        }
                    },
                )
            }
        } else {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    state.drives.forEach { drive ->
                        FilterChip(
                            selected = drive.id == state.selectedDriveId,
                            onClick = { onSelectDrive(drive.id) },
                            label = { Text(drive.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        )
                    }
                }
            }

            item {
                OutlinedTextField(
                    value = state.searchQuery,
                    onValueChange = onSearchQueryChange,
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    placeholder = { Text(strings.filesSearchHint, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
                )
            }

            if (isSearching) {
                item {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier.padding(horizontal = 4.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Lock,
                            contentDescription = null,
                            modifier = Modifier.size(14.dp),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            text = strings.filesSearchPrivacyNote,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            if (!isSearching && !state.showTrash) {
                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TextButton(onClick = { onNavigateBreadcrumb(-1) }) {
                            Text(strings.filesRootBreadcrumb)
                        }
                        state.folderStack.forEachIndexed { idx, crumb ->
                            Icon(
                                imageVector = Icons.Outlined.ChevronRight,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            TextButton(onClick = { onNavigateBreadcrumb(idx) }) {
                                Text(crumb.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }

                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Button(
                            onClick = onRequestImportFile,
                            shape = RoundedCornerShape(10.dp),
                        ) {
                            Icon(Icons.Outlined.UploadFile, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(6.dp))
                            Text(strings.filesImportAction)
                        }
                        OutlinedButton(
                            onClick = { showNewFolderDialog = true },
                            shape = RoundedCornerShape(10.dp),
                        ) {
                            Icon(Icons.Outlined.CreateNewFolder, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(6.dp))
                            Text(strings.filesNewFolderAction)
                        }
                        if (state.selectedDrive?.kind == DriveKind.LOCAL_FOLDER) {
                            OutlinedButton(
                                onClick = onRequestScanSaf,
                                shape = RoundedCornerShape(10.dp),
                            ) {
                                Icon(Icons.Outlined.FolderOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.size(6.dp))
                                Text(strings.filesScanSafAction)
                            }
                        }
                        OutlinedButton(
                            onClick = onOpenVault,
                            shape = RoundedCornerShape(10.dp),
                        ) {
                            Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(6.dp))
                            Text(strings.vaultActionOpen)
                        }
                    }
                }

                items(state.folders, key = { "folder:${it.id}" }) { folder ->
                    RoxiCard(onClick = { onOpenFolder(folder) }) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Surface(
                                color = MaterialTheme.colorScheme.primaryContainer,
                                contentColor = MaterialTheme.colorScheme.primary,
                                shape = RoundedCornerShape(10.dp),
                                modifier = Modifier.size(38.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.Folder,
                                    contentDescription = null,
                                    modifier = Modifier.padding(8.dp),
                                )
                            }
                            Text(
                                text = folder.name,
                                style = MaterialTheme.typography.titleMedium,
                                modifier = Modifier.weight(1f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            IconButton(onClick = { onDeleteFolder(folder) }) {
                                Icon(
                                    imageVector = Icons.Outlined.DeleteOutline,
                                    contentDescription = strings.actionDeleteFolder,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }
            }

            if (visibleItems.isEmpty() && (isSearching || state.showTrash || state.folders.isEmpty())) {
                item {
                    val emptyTitle = when {
                        isSearching -> strings.filesEmptySearchTitle
                        state.showTrash -> strings.filesEmptyTrashTitle
                        else -> strings.filesEmptyFolderTitle
                    }
                    val emptyBody = if (!isSearching && !state.showTrash) strings.filesEmptyFolderBody else null
                    EmptyStatePanel(
                        icon = if (state.showTrash) Icons.Outlined.DeleteOutline else Icons.Outlined.Description,
                        title = emptyTitle,
                        body = emptyBody,
                    )
                }
            } else {
                items(visibleItems, key = { "item:${it.id}" }) { item ->
                    FileItemCard(
                        item = item,
                        state = state,
                        strings = strings,
                        onOpen = {
                            onLoadItemTags(item.id)
                            inspectedItem = item
                        },
                        onToggleFavorite = { onToggleFavorite(item) },
                    )
                }
            }
        }
    }

    if (showNewFolderDialog) {
        var folderName by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showNewFolderDialog = false },
            title = { Text(strings.dialogNewFolderTitle) },
            text = {
                OutlinedTextField(
                    value = folderName,
                    onValueChange = { folderName = it },
                    label = { Text(strings.dialogFolderNameLabel) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            dismissButton = {
                TextButton(onClick = { showNewFolderDialog = false }) {
                    Text(strings.actionCancel)
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val trimmed = folderName.trim()
                        if (trimmed.isNotEmpty()) {
                            onCreateFolder(trimmed)
                            showNewFolderDialog = false
                        }
                    },
                ) {
                    Text(strings.actionCreate)
                }
            },
        )
    }

    inspectedItem?.let { current ->
        val latest = visibleItems.firstOrNull { it.id == current.id } ?: current
        val tags = state.itemTags[latest.id].orEmpty()
        ModalBottomSheet(onDismissRequest = { inspectedItem = null }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 28.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = latest.name,
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.weight(1f),
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(modifier = Modifier.size(8.dp))
                    ProtectionBadge(isProtected = latest.isProtected, strings = strings)
                }
                Text(
                    text = "${strings.itemInspectorSize}: ${Formatters.formatBytes(latest.sizeBytes, state.language)} · ${strings.itemInspectorMime}: ${latest.mimeType}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = "${strings.itemInspectorSha}: ${latest.sha256Hex.take(24)}…",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (tags.isNotEmpty()) {
                    Text(
                        text = tags.joinToString(", ") { "#$it" },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
                HorizontalDivider()
                if (latest.kind == ItemKind.AUDIO && latest.trashedAtUnix == null) {
                    SheetActionRow(Icons.Outlined.PlayArrow, strings.actionPlayAudio) {
                        inspectedItem = null
                        onPlayAudio(latest)
                    }
                }
                SheetActionRow(
                    icon = if (latest.favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                    label = if (latest.favorite) strings.actionUnfavorite else strings.actionFavorite,
                ) {
                    onToggleFavorite(latest)
                }
                SheetActionRow(Icons.Outlined.DriveFileRenameOutline, strings.actionRename) {
                    inspectedItem = null
                    renameTarget = latest
                }
                SheetActionRow(Icons.Outlined.Label, strings.actionTags) {
                    onLoadItemTags(latest.id)
                    inspectedItem = null
                    tagsTarget = latest
                }
                SheetActionRow(Icons.Outlined.Share, strings.shareSheetTitle) {
                    inspectedItem = null
                    onShareItem(latest)
                }
                SheetActionRow(Icons.Outlined.PushPin, strings.actionPinOffline) {
                    onSetItemOfflinePinned(latest, true)
                }
                if (latest.trashedAtUnix == null) {
                    SheetActionRow(Icons.Outlined.DeleteOutline, strings.actionMoveToTrash) {
                        inspectedItem = null
                        onSetItemTrashed(latest, true)
                    }
                } else {
                    SheetActionRow(Icons.Outlined.RestoreFromTrash, strings.actionRestore) {
                        inspectedItem = null
                        onSetItemTrashed(latest, false)
                    }
                    SheetActionRow(Icons.Outlined.Delete, strings.actionDeletePermanently) {
                        inspectedItem = null
                        deleteTarget = latest
                    }
                }
            }
        }
    }

    renameTarget?.let { target ->
        var draftName by remember(target.id) { mutableStateOf(target.name) }
        AlertDialog(
            onDismissRequest = { renameTarget = null },
            title = { Text(strings.dialogRenameTitle) },
            text = {
                OutlinedTextField(
                    value = draftName,
                    onValueChange = { draftName = it },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            dismissButton = {
                TextButton(onClick = { renameTarget = null }) { Text(strings.actionCancel) }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val trimmed = draftName.trim()
                        if (trimmed.isNotEmpty()) {
                            onRenameItem(target, trimmed)
                            renameTarget = null
                        }
                    },
                ) { Text(strings.actionSave) }
            },
        )
    }

    tagsTarget?.let { target ->
        val existingTags = state.itemTags[target.id].orEmpty().joinToString(", ")
        var draftTags by remember(target.id, existingTags) { mutableStateOf(existingTags) }
        AlertDialog(
            onDismissRequest = { tagsTarget = null },
            title = { Text(strings.dialogTagsTitle) },
            text = {
                OutlinedTextField(
                    value = draftTags,
                    onValueChange = { draftTags = it },
                    label = { Text(strings.dialogTagsHint) },
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            dismissButton = {
                TextButton(onClick = { tagsTarget = null }) { Text(strings.actionCancel) }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val parsed = draftTags.split(',').map { it.trim() }.filter { it.isNotEmpty() }.distinct()
                        onSaveItemTags(target, parsed)
                        tagsTarget = null
                    },
                ) { Text(strings.actionSave) }
            },
        )
    }

    deleteTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { deleteTarget = null },
            title = { Text(strings.dialogConfirmDeleteTitle) },
            text = { Text("${target.name}\n${strings.dialogConfirmDeleteBody}") },
            dismissButton = {
                TextButton(onClick = { deleteTarget = null }) { Text(strings.actionCancel) }
            },
            confirmButton = {
                Button(
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    onClick = {
                        onDeleteItemPermanently(target)
                        deleteTarget = null
                    },
                ) { Text(strings.actionDelete) }
            },
        )
    }
}

@Composable
private fun FileItemCard(
    item: ItemSummary,
    state: RoxiAppUiState,
    strings: AppStrings,
    onOpen: () -> Unit,
    onToggleFavorite: () -> Unit,
) {
    val icon = when (item.kind) {
        ItemKind.AUDIO -> Icons.Outlined.AudioFile
        ItemKind.IMAGE -> Icons.Outlined.Image
        ItemKind.VIDEO -> Icons.Outlined.Videocam
        ItemKind.FILE -> Icons.Outlined.Description
    }
    RoxiCard(onClick = onOpen) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Surface(
                color = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.size(40.dp),
            ) {
                Icon(icon, contentDescription = null, modifier = Modifier.padding(9.dp))
            }
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    text = item.name,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = Formatters.formatBytes(item.sizeBytes, state.language),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    ProtectionBadge(isProtected = item.isProtected, strings = strings)
                }
            }
            IconButton(onClick = onToggleFavorite) {
                Icon(
                    imageVector = if (item.favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                    contentDescription = if (item.favorite) strings.actionUnfavorite else strings.actionFavorite,
                    tint = if (item.favorite) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            IconButton(onClick = onOpen) {
                Icon(
                    imageVector = Icons.Outlined.MoreVert,
                    contentDescription = strings.itemInspectorDetails,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun SheetActionRow(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    onClick: () -> Unit,
) {
    TextButton(
        onClick = onClick,
        modifier = Modifier
            .fillMaxWidth()
            .height(44.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(20.dp))
            Text(
                text = label,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
            )
        }
    }
}

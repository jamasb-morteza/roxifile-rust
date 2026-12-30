package com.roxifile.mobile.ui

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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Hub
import androidx.compose.material.icons.outlined.PhonelinkLock
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Send
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material.icons.outlined.WifiTethering
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mesh.PairingLinkParser
import com.roxifile.mobile.core.DriveKind
import com.roxifile.mobile.core.DriveSummary
import com.roxifile.mobile.core.ProxyCheckResult
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.DrivesSubTab
import com.roxifile.mobile.state.MeshBadgeTone
import com.roxifile.mobile.state.RoxiAppUiState
import com.roxifile.mobile.ui.theme.LocalRoxiSemanticColors

@Composable
fun DrivesScreen(
    state: RoxiAppUiState,
    strings: AppStrings,
    onSelectSubTab: (DrivesSubTab) -> Unit,
    onConsumeOpenAddDrive: () -> Unit,
    onValidateProxy: (String) -> Result<ProxyCheckResult>,
    onAddDrive: (
        kind: DriveKind,
        label: String,
        peerId: String?,
        botToken: String?,
        proxyUrl: String?,
    ) -> Unit,
    onToggleDriveEnabled: (DriveSummary, Boolean) -> Unit,
    onDeleteDrive: (DriveSummary) -> Unit,
    onOpenVaultForDrive: (DriveSummary) -> Unit,
    onLanStartReceive: () -> Unit,
    onLanStopReceive: () -> Unit,
    onLanCopyShareLink: (String) -> Unit,
    onLanPeerLinkChange: (String) -> Unit,
    onLanRequestSendFile: () -> Unit,
    onLanImportReceived: (String) -> Unit,
    onMeshScanQr: () -> Unit,
    onMeshApplyLink: (String) -> Unit,
    onMeshToggleManual: () -> Unit,
    onMeshToggleConnectCard: () -> Unit,
    onMeshServerInputChange: (String) -> Unit,
    onMeshCodeInputChange: (String) -> Unit,
    onMeshNameInputChange: (String) -> Unit,
    onMeshProbeServer: (String) -> Unit,
    onMeshPair: () -> Unit,
    onMeshPickFolder: () -> Unit,
    onMeshWifiOnlyChange: (Boolean) -> Unit,
    onMeshSyncNow: () -> Unit,
    onMeshToggleLog: () -> Unit,
    onMeshClearLog: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var showAddDriveDialog by remember { mutableStateOf(false) }
    var deleteDriveTarget by remember { mutableStateOf<DriveSummary?>(null) }
    var showPasteLinkDialog by remember { mutableStateOf(false) }

    LaunchedEffect(state.openAddDriveOnEntry) {
        if (state.openAddDriveOnEntry) {
            showAddDriveDialog = true
            onConsumeOpenAddDrive()
        }
    }

    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                SegmentedButton(
                    selected = state.drivesSubTab == DrivesSubTab.DIRECT,
                    onClick = { onSelectSubTab(DrivesSubTab.DIRECT) },
                    shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                ) {
                    Text(strings.drivesTabDirect)
                }
                SegmentedButton(
                    selected = state.drivesSubTab == DrivesSubTab.MESH,
                    onClick = { onSelectSubTab(DrivesSubTab.MESH) },
                    shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                ) {
                    Text(strings.drivesTabMesh)
                }
            }
        }

        if (state.drivesSubTab == DrivesSubTab.DIRECT) {
            item {
                InfoBanner(
                    icon = Icons.Outlined.PhonelinkLock,
                    title = strings.drivesDisclosureTitle,
                    body = strings.drivesDisclosureBody,
                )
            }
            item {
                Button(
                    onClick = { showAddDriveDialog = true },
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(12.dp),
                ) {
                    Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.drivesAddButton)
                }
            }
            if (state.drives.isEmpty()) {
                item {
                    EmptyStatePanel(
                        icon = Icons.Outlined.Send,
                        title = strings.drivesEmptyTitle,
                        body = strings.drivesEmptyBody,
                    )
                }
            } else {
                items(state.drives, key = { it.id }) { drive ->
                    DriveCard(
                        drive = drive,
                        hasKeystoreSecret = drive.id in state.secretSavedDriveIds,
                        strings = strings,
                        onToggleEnabled = { enabled -> onToggleDriveEnabled(drive, enabled) },
                        onOpenVault = { onOpenVaultForDrive(drive) },
                        onDelete = { deleteDriveTarget = drive },
                    )
                }
            }
        } else {
            item {
                DirectLanP2pCard(
                    state = state,
                    strings = strings,
                    onStartReceive = onLanStartReceive,
                    onStopReceive = onLanStopReceive,
                    onCopyShareLink = onLanCopyShareLink,
                    onPeerLinkChange = onLanPeerLinkChange,
                    onScanQr = onMeshScanQr,
                    onRequestSendFile = onLanRequestSendFile,
                    onImportReceived = onLanImportReceived,
                )
            }
            item {
                MeshAgentContent(
                    state = state,
                    strings = strings,
                    onScanQr = onMeshScanQr,
                    onOpenPasteDialog = { showPasteLinkDialog = true },
                    onToggleManual = onMeshToggleManual,
                    onToggleConnectCard = onMeshToggleConnectCard,
                    onServerInputChange = onMeshServerInputChange,
                    onCodeInputChange = onMeshCodeInputChange,
                    onNameInputChange = onMeshNameInputChange,
                    onProbeServer = onMeshProbeServer,
                    onPair = onMeshPair,
                    onPickFolder = onMeshPickFolder,
                    onWifiOnlyChange = onMeshWifiOnlyChange,
                    onSyncNow = onMeshSyncNow,
                    onToggleLog = onMeshToggleLog,
                    onClearLog = onMeshClearLog,
                )
            }
        }
    }

    if (showAddDriveDialog) {
        AddDriveDialog(
            deviceModel = state.deviceModel,
            strings = strings,
            onValidateProxy = onValidateProxy,
            onDismiss = { showAddDriveDialog = false },
            onConfirm = { kind, label, peerId, botToken, proxyUrl ->
                onAddDrive(kind, label, peerId, botToken, proxyUrl)
                showAddDriveDialog = false
            },
        )
    }

    deleteDriveTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { deleteDriveTarget = null },
            title = { Text(strings.deleteDriveTitle) },
            text = { Text("${target.label}\n${strings.deleteDriveBody}") },
            dismissButton = {
                TextButton(onClick = { deleteDriveTarget = null }) { Text(strings.actionCancel) }
            },
            confirmButton = {
                Button(
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    onClick = {
                        onDeleteDrive(target)
                        deleteDriveTarget = null
                    },
                ) { Text(strings.actionDelete) }
            },
        )
    }

    if (showPasteLinkDialog) {
        var rawLink by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showPasteLinkDialog = false },
            title = { Text(strings.meshPasteDialogTitle) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(strings.meshPasteDialogBody, style = MaterialTheme.typography.bodySmall)
                    OutlinedTextField(
                        value = rawLink,
                        onValueChange = { rawLink = it },
                        placeholder = { Text("roxifile://pair?server=...&code=rxp_...") },
                        maxLines = 4,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { showPasteLinkDialog = false }) { Text(strings.actionCancel) }
            },
            confirmButton = {
                Button(
                    onClick = {
                        onMeshApplyLink(rawLink)
                        showPasteLinkDialog = false
                    },
                ) { Text(strings.meshConnectButton) }
            },
        )
    }
}

@Composable
private fun DriveCard(
    drive: DriveSummary,
    hasKeystoreSecret: Boolean,
    strings: AppStrings,
    onToggleEnabled: (Boolean) -> Unit,
    onOpenVault: () -> Unit,
    onDelete: () -> Unit,
) {
    val semantic = LocalRoxiSemanticColors.current
    val maskedProxy = Formatters.maskProxyForDisplay(drive.proxyUrl) ?: strings.driveProxyNone
    RoxiCard {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = drive.label,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = Formatters.driveKindTitle(drive.kind, strings),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(checked = drive.enabled, onCheckedChange = onToggleEnabled)
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                StatusPill(
                    label = if (drive.enabled) strings.driveEnabledLabel else strings.driveDisabledLabel,
                    backgroundColor = if (drive.enabled) semantic.okBg else semantic.warnBg,
                    contentColor = if (drive.enabled) semantic.okFg else semantic.warnFg,
                )
                if (hasKeystoreSecret) {
                    StatusPill(
                        label = strings.driveSecretSavedBadge,
                        backgroundColor = semantic.protectedBg,
                        contentColor = semantic.protectedFg,
                        icon = Icons.Outlined.Shield,
                    )
                }
            }
            Text(
                text = "${strings.driveKeystorePrefix}: ${drive.keystoreAlias}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                text = "${strings.driveProxyPrefix}: $maskedProxy",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (!drive.telegramPeerId.isNullOrBlank()) {
                Text(
                    text = "Peer ID: ${drive.telegramPeerId}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "${strings.addDriveSessionIdentityLabel}: ${drive.sessionLabel}",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                TextButton(onClick = onOpenVault) {
                    Text(strings.vaultActionOpen)
                }
                IconButton(onClick = onDelete) {
                    Icon(
                        imageVector = Icons.Outlined.DeleteOutline,
                        contentDescription = strings.actionDelete,
                        tint = MaterialTheme.colorScheme.error,
                    )
                }
            }
        }
    }
}

@Composable
private fun AddDriveDialog(
    deviceModel: String,
    strings: AppStrings,
    onValidateProxy: (String) -> Result<ProxyCheckResult>,
    onDismiss: () -> Unit,
    onConfirm: (
        kind: DriveKind,
        label: String,
        peerId: String?,
        botToken: String?,
        proxyUrl: String?,
    ) -> Unit,
) {
    var selectedKind by remember { mutableStateOf(DriveKind.LOCAL_FOLDER) }
    var label by remember { mutableStateOf("") }
    var peerId by remember { mutableStateOf("") }
    var botToken by remember { mutableStateOf("") }
    var proxyUrl by remember { mutableStateOf("") }
    var proxyFeedback by remember { mutableStateOf<Pair<Boolean, String>?>(null) }

    val orderedKinds = remember { Formatters.orderedDriveKindsForPicker() }
    val needsProxy = selectedKind != DriveKind.LOCAL_FOLDER

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(strings.addDriveDialogTitle) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                orderedKinds.forEach { kind ->
                    Surface(
                        onClick = { selectedKind = kind },
                        shape = RoundedCornerShape(10.dp),
                        color = if (selectedKind == kind) {
                            MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.6f)
                        } else {
                            MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f)
                        },
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 8.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = selectedKind == kind,
                                onClick = { selectedKind = kind },
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = Formatters.driveKindTitle(kind, strings),
                                    style = MaterialTheme.typography.labelMedium,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                Text(
                                    text = Formatters.driveKindDesc(kind, strings),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }
                OutlinedTextField(
                    value = label,
                    onValueChange = { label = it },
                    label = { Text(strings.addDriveLabelField) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (selectedKind == DriveKind.PRIVATE_CHANNEL) {
                    OutlinedTextField(
                        value = peerId,
                        onValueChange = { peerId = it },
                        label = { Text(strings.addDriveChannelPeerField) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (selectedKind == DriveKind.BOT_TOKEN) {
                    OutlinedTextField(
                        value = botToken,
                        onValueChange = { botToken = it },
                        label = { Text(strings.addDriveBotTokenField) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (needsProxy) {
                    OutlinedTextField(
                        value = proxyUrl,
                        onValueChange = {
                            proxyUrl = it
                            proxyFeedback = null
                        },
                        label = { Text(strings.addDriveProxyField) },
                        placeholder = { Text(strings.addDriveProxyHint) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        trailingIcon = {
                            TextButton(
                                onClick = {
                                    val trimmed = proxyUrl.trim()
                                    if (trimmed.isEmpty()) {
                                        proxyFeedback = true to strings.driveProxyNone
                                    } else {
                                        val res = onValidateProxy(trimmed)
                                        proxyFeedback = res.fold(
                                            onSuccess = { true to "${strings.addDriveProxyValid}: ${it.kind} (${it.host}:${it.port})" },
                                            onFailure = { false to (it.message ?: strings.addDriveProxyInvalid) },
                                        )
                                    }
                                },
                            ) {
                                Text(strings.addDriveValidateProxy)
                            }
                        },
                    )
                    proxyFeedback?.let { (ok, msg) ->
                        Text(
                            text = msg,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (ok) LocalRoxiSemanticColors.current.okFg else MaterialTheme.colorScheme.error,
                        )
                    }
                    InfoBanner(
                        icon = Icons.Outlined.Send,
                        title = "${strings.addDriveSessionIdentityLabel}: $deviceModel",
                        body = strings.addDriveMtprotoNotice,
                    )
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(strings.actionCancel) }
        },
        confirmButton = {
            Button(
                onClick = {
                    val trimmedLabel = label.trim().ifEmpty { Formatters.driveKindTitle(selectedKind, strings) }
                    val trimmedProxy = proxyUrl.trim().takeIf { it.isNotEmpty() }
                    if (trimmedProxy != null && onValidateProxy(trimmedProxy).isFailure) {
                        proxyFeedback = false to strings.addDriveProxyInvalid
                        return@Button
                    }
                    onConfirm(
                        selectedKind,
                        trimmedLabel,
                        peerId.trim().takeIf { it.isNotEmpty() },
                        botToken.trim().takeIf { it.isNotEmpty() },
                        trimmedProxy,
                    )
                },
            ) { Text(strings.actionAdd) }
        },
    )
}

@Composable
private fun DirectLanP2pCard(
    state: RoxiAppUiState,
    strings: AppStrings,
    onStartReceive: () -> Unit,
    onStopReceive: () -> Unit,
    onCopyShareLink: (String) -> Unit,
    onPeerLinkChange: (String) -> Unit,
    onScanQr: () -> Unit,
    onRequestSendFile: () -> Unit,
    onImportReceived: (String) -> Unit,
) {
    val lan = state.directLan
    val semantic = LocalRoxiSemanticColors.current
    RoxiCard {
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
                    Icon(Icons.Outlined.WifiTethering, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                    Text(strings.lanDirectTitle, style = MaterialTheme.typography.titleMedium)
                }
                if (lan.receiving) {
                    StatusPill(
                        label = "${strings.lanListeningAt} :${lan.port}",
                        backgroundColor = semantic.okBg,
                        contentColor = semantic.okFg,
                    )
                }
            }
            Text(
                text = strings.lanDirectBody,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                text = strings.lanPlatformScopeNote,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (lan.busy) {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
            if (!lan.receiving) {
                Button(
                    onClick = onStartReceive,
                    enabled = !lan.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Outlined.WifiTethering, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.lanStartReceive)
                }
            } else {
                val shareLink = lan.shareLink.orEmpty()
                if (shareLink.isNotBlank()) {
                    Text(
                        text = "${lan.ipHint}:${lan.port}",
                        style = MaterialTheme.typography.bodySmall,
                        fontWeight = FontWeight.Medium,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(
                            onClick = { onCopyShareLink(shareLink) },
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Outlined.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(4.dp))
                            Text(strings.lanCopyLink, maxLines = 1)
                        }
                        OutlinedButton(
                            onClick = onStopReceive,
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(strings.lanStopReceive, maxLines = 1)
                        }
                    }
                }
            }
            HorizontalDivider()
            OutlinedTextField(
                value = lan.peerLinkInput,
                onValueChange = onPeerLinkChange,
                label = { Text(strings.lanPeerLinkLabel) },
                placeholder = { Text(strings.lanPeerLinkHint) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = onScanQr,
                    enabled = !lan.busy,
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(4.dp))
                    Text(strings.lanScanQrButton, maxLines = 1)
                }
                Button(
                    onClick = onRequestSendFile,
                    enabled = !lan.busy && lan.peerLinkInput.isNotBlank(),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Outlined.Send, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(4.dp))
                    Text(strings.lanSendFileButton, maxLines = 1)
                }
            }
            lan.lastStatus?.let { msg ->
                Text(
                    text = msg,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            Text(strings.lanReceivedTitle, style = MaterialTheme.typography.labelMedium)
            if (lan.receivedFiles.isEmpty()) {
                Text(
                    text = strings.lanReceivedEmpty,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                lan.receivedFiles.forEach { fileName ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = fileName,
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        TextButton(onClick = { onImportReceived(fileName) }) {
                            Text(strings.lanImportToDrive)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun MeshAgentContent(
    state: RoxiAppUiState,
    strings: AppStrings,
    onScanQr: () -> Unit,
    onOpenPasteDialog: () -> Unit,
    onToggleManual: () -> Unit,
    onToggleConnectCard: () -> Unit,
    onServerInputChange: (String) -> Unit,
    onCodeInputChange: (String) -> Unit,
    onNameInputChange: (String) -> Unit,
    onProbeServer: (String) -> Unit,
    onPair: () -> Unit,
    onPickFolder: () -> Unit,
    onWifiOnlyChange: (Boolean) -> Unit,
    onSyncNow: () -> Unit,
    onToggleLog: () -> Unit,
    onClearLog: () -> Unit,
) {
    val mesh = state.mesh
    val semantic = LocalRoxiSemanticColors.current
    val (badgeBg, badgeFg) = when (mesh.badgeTone) {
        MeshBadgeTone.OK -> semantic.okBg to semantic.okFg
        MeshBadgeTone.WARN -> semantic.warnBg to semantic.warnFg
        MeshBadgeTone.ERR -> semantic.errBg to semantic.errFg
    }
    val powerText = "${if (mesh.onWifi) "Wi-Fi" else "Metered"} · ${mesh.batteryPercent}% (${if (mesh.charging) "charging" else "battery"})"

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        RoxiCard {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(Icons.Outlined.Hub, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                        Text(strings.meshHeaderTitle, style = MaterialTheme.typography.titleMedium)
                    }
                    StatusPill(
                        label = mesh.badgeText.ifBlank {
                            if (mesh.connected) strings.meshStatusConnected else strings.meshStatusReady
                        },
                        backgroundColor = badgeBg,
                        contentColor = badgeFg,
                    )
                }
                Text(
                    text = strings.meshHeaderSubtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (mesh.busy) {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
                mesh.bannerMessage?.let { banner ->
                    Text(
                        text = banner,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }
        }

        if (mesh.connected) {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = "${strings.meshConnectedAs}: ${mesh.deviceName}",
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Text(
                        text = PairingLinkParser.friendlyServerHost(mesh.serverUrl),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(
                        text = powerText,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(
                            onClick = onToggleConnectCard,
                            enabled = !mesh.busy,
                        ) { Text(strings.meshSwitchServer) }
                        OutlinedButton(
                            onClick = { onProbeServer(mesh.serverUrl) },
                            enabled = !mesh.busy,
                        ) { Text(strings.meshTestButton) }
                        Button(
                            onClick = onSyncNow,
                            enabled = !mesh.busy,
                        ) {
                            Icon(Icons.Outlined.Sync, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(4.dp))
                            Text(strings.meshSyncNow)
                        }
                    }
                }
            }
        }

        if (mesh.showConnectCard || !mesh.connected) {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Button(
                            onClick = onScanQr,
                            enabled = !mesh.busy,
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(6.dp))
                            Text(strings.meshScanQr, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        OutlinedButton(
                            onClick = onOpenPasteDialog,
                            enabled = !mesh.busy,
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Outlined.ContentPaste, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(6.dp))
                            Text(strings.meshPasteLink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    FilterChip(
                        selected = mesh.showManualSetup,
                        onClick = onToggleManual,
                        label = { Text(strings.meshManualSetup) },
                        leadingIcon = { Icon(Icons.Outlined.Tune, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    )
                    if (mesh.showManualSetup) {
                        OutlinedTextField(
                            value = mesh.serverInput,
                            onValueChange = onServerInputChange,
                            label = { Text(strings.meshServerUrlLabel) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = mesh.pairingCodeInput,
                            onValueChange = onCodeInputChange,
                            label = { Text(strings.meshPairingCodeLabel) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = mesh.deviceNameInput,
                            onValueChange = onNameInputChange,
                            label = { Text(strings.meshDeviceNameLabel) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(
                                onClick = { onProbeServer(mesh.serverInput.trim().trimEnd('/')) },
                                enabled = !mesh.busy,
                                modifier = Modifier.weight(1f),
                            ) { Text(strings.meshTestButton) }
                            Button(
                                onClick = onPair,
                                enabled = !mesh.busy,
                                modifier = Modifier.weight(1f),
                            ) { Text(strings.meshPairButton) }
                        }
                    }
                }
            }
        }

        RoxiCard {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(strings.meshSharedFolderTitle, style = MaterialTheme.typography.titleMedium)
                Text(
                    text = mesh.sharedFolderLabel.ifBlank { strings.meshNoFolderSelected },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = powerText,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedButton(
                    onClick = onPickFolder,
                    enabled = !mesh.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Outlined.FolderOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.meshChooseFolder)
                }
                HorizontalDivider()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(strings.meshWifiOnlyLabel, style = MaterialTheme.typography.bodyMedium)
                    Switch(checked = mesh.wifiOnly, onCheckedChange = onWifiOnlyChange)
                }
            }
        }

        RoxiCard {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(strings.meshActivityLog, style = MaterialTheme.typography.titleMedium)
                    Row {
                        if (mesh.logExpanded) {
                            TextButton(onClick = onClearLog) { Text(strings.meshClearLog) }
                        }
                        TextButton(onClick = onToggleLog) {
                            Text(if (mesh.logExpanded) strings.meshHideLog else strings.meshShowLog)
                        }
                    }
                }
                if (mesh.logExpanded) {
                    Text(
                        text = if (mesh.logs.isEmpty()) strings.meshNoActivity else mesh.logs.joinToString("\n"),
                        style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(140.dp)
                            .verticalScroll(rememberScrollState()),
                    )
                }
            }
        }
    }
}

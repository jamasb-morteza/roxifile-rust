package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudUpload
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Lan
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Web
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.ShareDeliveryPathKind
import com.roxifile.mobile.core.SharePathOptionSummary
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.state.ShareItemUiState
import com.roxifile.mobile.ui.theme.LocalRoxiSemanticColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShareItemSheet(
    shareState: ShareItemUiState,
    strings: AppStrings,
    onDismiss: () -> Unit,
    onToggleRecipientOffline: (Boolean) -> Unit,
    onToggleRecipientHasApp: (Boolean) -> Unit,
    onCopyChannelReference: (String, Long, String?) -> Unit,
    onSendViaDirectLan: () -> Unit,
    onOpenSharingHub: () -> Unit,
) {
    val item = shareState.item ?: return
    val plan = shareState.plan
    val semantic = LocalRoxiSemanticColors.current
    var peerDraft by remember(item.id) { mutableStateOf("") }
    var msgIdDraft by remember(item.id) { mutableStateOf("") }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(Icons.Outlined.Share, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Column {
                    Text(strings.shareSheetTitle, style = MaterialTheme.typography.titleMedium)
                    Text(
                        item.name,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            Text(
                strings.shareSheetSubtitle,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            if (plan?.e2eePreserved == true) {
                StatusPill(
                    label = strings.shareE2eePreserved,
                    backgroundColor = semantic.okBg,
                    contentColor = semantic.okFg,
                )
            }

            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            strings.shareRecipientOfflineToggle,
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                        )
                        Switch(
                            checked = shareState.recipientOffline24x7,
                            onCheckedChange = onToggleRecipientOffline,
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            strings.shareRecipientHasAppToggle,
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                        )
                        Switch(
                            checked = shareState.recipientHasRoxifileApp,
                            onCheckedChange = onToggleRecipientHasApp,
                        )
                    }
                }
            }

            plan?.options?.forEach { opt ->
                SharePathCard(
                    opt = opt,
                    strings = strings,
                    semanticOkBg = semantic.okBg,
                    semanticOkFg = semantic.okFg,
                    semanticWarnBg = semantic.warnBg,
                    semanticWarnFg = semantic.warnFg,
                )
            }

            if (!item.isProtected) {
                HorizontalDivider()
                Text(strings.sharePathChannelRef, style = MaterialTheme.typography.titleSmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = peerDraft,
                        onValueChange = { peerDraft = it },
                        label = { Text(strings.shareChannelPeerLabel) },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = msgIdDraft,
                        onValueChange = { v -> msgIdDraft = v.filter { it.isDigit() } },
                        label = { Text(strings.shareChannelMsgIdLabel) },
                        singleLine = true,
                        modifier = Modifier.weight(0.65f),
                    )
                }
                OutlinedButton(
                    onClick = {
                        val msgId = msgIdDraft.toLongOrNull() ?: return@OutlinedButton
                        onCopyChannelReference(peerDraft.trim(), msgId, item.name)
                    },
                    enabled = peerDraft.isNotBlank() && (msgIdDraft.toLongOrNull() ?: 0L) > 0L,
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(10.dp),
                ) {
                    Icon(Icons.Outlined.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.shareCopyChannelUri)
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(
                    onClick = onSendViaDirectLan,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(10.dp),
                ) {
                    Icon(Icons.Outlined.Lan, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.shareSendViaLan, maxLines = 1)
                }
                OutlinedButton(
                    onClick = onOpenSharingHub,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(10.dp),
                ) {
                    Icon(Icons.Outlined.CloudUpload, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.shareOpenCloudHub, maxLines = 1)
                }
            }

            plan?.honestScopeNote?.let { note ->
                RoxiCard {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.Top,
                    ) {
                        Icon(
                            Icons.Outlined.Info,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(16.dp),
                        )
                        Text(
                            text = note,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SharePathCard(
    opt: SharePathOptionSummary,
    strings: AppStrings,
    semanticOkBg: androidx.compose.ui.graphics.Color,
    semanticOkFg: androidx.compose.ui.graphics.Color,
    semanticWarnBg: androidx.compose.ui.graphics.Color,
    semanticWarnFg: androidx.compose.ui.graphics.Color,
) {
    val (title, icon) = pathMeta(opt.path, strings)
    val bwLabel = when (opt.serverBandwidthTier) {
        "zero" -> strings.shareBandwidthZero
        "signaling_only" -> strings.shareBandwidthSignaling
        "metered_ttl" -> strings.shareBandwidthMetered
        else -> strings.shareBandwidthProxy
    }
    RoxiCard {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = if (opt.available) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
                Text(
                    text = title,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                )
                if (opt.recommended) {
                    StatusPill(
                        label = strings.shareRecommendedBadge,
                        backgroundColor = semanticOkBg,
                        contentColor = semanticOkFg,
                    )
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                StatusPill(
                    label = bwLabel,
                    backgroundColor = if (opt.available) semanticOkBg else semanticWarnBg,
                    contentColor = if (opt.available) semanticOkFg else semanticWarnFg,
                )
                if (opt.requiresExplicitOptIn) {
                    StatusPill(
                        label = strings.shareOptInRequired,
                        backgroundColor = semanticWarnBg,
                        contentColor = semanticWarnFg,
                    )
                }
            }
            if (!opt.available || opt.reasonCode.contains("protected")) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (opt.reasonCode.contains("protected")) {
                        Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(12.dp))
                    }
                    Text(
                        text = opt.reasonCode,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

private fun pathMeta(path: ShareDeliveryPathKind, strings: AppStrings): Pair<String, ImageVector> = when (path) {
    ShareDeliveryPathKind.CHANNEL_REFERENCE -> strings.sharePathChannelRef to Icons.Outlined.Public
    ShareDeliveryPathKind.DIRECT_MESH_P2P -> strings.sharePathMeshP2p to Icons.Outlined.Lan
    ShareDeliveryPathKind.CLOUD_SHARE_BRIDGE -> strings.sharePathCloudBridge to Icons.Outlined.CloudUpload
    ShareDeliveryPathKind.CONNECTED_WEB_SESSION -> strings.sharePathWebSession to Icons.Outlined.Web
}

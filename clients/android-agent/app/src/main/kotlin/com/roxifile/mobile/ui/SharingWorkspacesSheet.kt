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
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.UploadFile
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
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
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.state.RoxiAppUiState
import com.roxifile.mobile.ui.theme.LocalRoxiSemanticColors

private enum class HubTab { LINKS, REQUESTS, WORKSPACES, GRANTS }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SharingWorkspacesSheet(
    state: RoxiAppUiState,
    strings: AppStrings,
    onDismiss: () -> Unit,
    onRefresh: () -> Unit,
    onCreateShareLink: (Long, String, Long?) -> Unit,
    onRevokeShareLink: (String) -> Unit,
    onSaveIncomingShare: (String, String) -> Unit,
    onCreateFileRequest: (String, Int?) -> Unit,
    onRevokeFileRequest: (String) -> Unit,
    onRevokeEncryptedGrant: (String) -> Unit,
    onCreateWorkspace: (String) -> Unit,
    onSelectWorkspace: (String) -> Unit,
    onInviteWorkspaceMember: (String, String, String) -> Unit,
    onAcceptWorkspaceInvitation: (String) -> Unit,
    onPostWorkspaceComment: (String, String) -> Unit,
    onMarkWorkspaceRead: (String) -> Unit,
) {
    val hub = state.sharingHub
    val semantic = LocalRoxiSemanticColors.current
    var tab by remember { mutableStateOf(HubTab.LINKS) }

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
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(strings.hubTitle, style = MaterialTheme.typography.titleMedium)
                if (state.serverLink != null) {
                    IconButton(onClick = onRefresh, enabled = !hub.busy) {
                        Icon(Icons.Outlined.Refresh, contentDescription = strings.settingsRefreshSnapshot)
                    }
                }
            }

            if (state.serverLink == null) {
                EmptyStatePanel(
                    icon = Icons.Outlined.CloudOff,
                    title = strings.hubNotConnectedTitle,
                    body = strings.hubNotConnectedBody,
                )
            } else {
                hub.lastCreatedToken?.let { tok ->
                    RoxiCard {
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(strings.hubTokenCreatedLabel, style = MaterialTheme.typography.labelMedium)
                            Text(tok, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                        }
                    }
                }

                hub.errorMessage?.let { err ->
                    Text(err, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
                }

                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    SegmentedButton(
                        selected = tab == HubTab.LINKS,
                        onClick = { tab = HubTab.LINKS },
                        shape = SegmentedButtonDefaults.itemShape(0, 4),
                    ) { Text(strings.hubTabLinks, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    SegmentedButton(
                        selected = tab == HubTab.REQUESTS,
                        onClick = { tab = HubTab.REQUESTS },
                        shape = SegmentedButtonDefaults.itemShape(1, 4),
                    ) { Text(strings.hubTabRequests, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    SegmentedButton(
                        selected = tab == HubTab.WORKSPACES,
                        onClick = { tab = HubTab.WORKSPACES },
                        shape = SegmentedButtonDefaults.itemShape(2, 4),
                    ) { Text(strings.hubTabWorkspaces, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    SegmentedButton(
                        selected = tab == HubTab.GRANTS,
                        onClick = { tab = HubTab.GRANTS },
                        shape = SegmentedButtonDefaults.itemShape(3, 4),
                    ) { Text(strings.hubTabGrants, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                }

                when (tab) {
                    HubTab.LINKS -> {
                        var fileIdDraft by remember { mutableStateOf("") }
                        var audienceDraft by remember { mutableStateOf("public") }
                        var recipientDraft by remember { mutableStateOf("") }
                        RoxiCard {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(strings.hubCreateLinkTitle, style = MaterialTheme.typography.titleSmall)
                                OutlinedTextField(
                                    value = fileIdDraft,
                                    onValueChange = { v -> fileIdDraft = v.filter { it.isDigit() } },
                                    label = { Text(strings.hubTargetFileIdLabel) },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    OutlinedTextField(
                                        value = audienceDraft,
                                        onValueChange = { audienceDraft = it.trim().lowercase() },
                                        label = { Text(strings.hubAudienceLabel) },
                                        singleLine = true,
                                        modifier = Modifier.weight(1f),
                                    )
                                    if (audienceDraft == "recipient") {
                                        OutlinedTextField(
                                            value = recipientDraft,
                                            onValueChange = { v -> recipientDraft = v.filter { it.isDigit() } },
                                            label = { Text(strings.hubRecipientIdLabel) },
                                            singleLine = true,
                                            modifier = Modifier.weight(0.8f),
                                        )
                                    }
                                }
                                Button(
                                    onClick = {
                                        val fid = fileIdDraft.toLongOrNull() ?: return@Button
                                        onCreateShareLink(fid, audienceDraft, recipientDraft.toLongOrNull())
                                        fileIdDraft = ""
                                    },
                                    enabled = !hub.busy && (fileIdDraft.toLongOrNull() ?: 0L) > 0L,
                                    modifier = Modifier.fillMaxWidth(),
                                    shape = RoundedCornerShape(10.dp),
                                ) { Text(strings.hubCreateButton) }
                            }
                        }

                        Text(strings.hubOutgoingTitle, style = MaterialTheme.typography.titleSmall)
                        hub.outgoingLinks.forEach { link ->
                            RoxiCard {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Icon(Icons.Outlined.Link, contentDescription = null, modifier = Modifier.size(18.dp))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text("${link.targetKind} #${link.targetId} · ${link.audience}", style = MaterialTheme.typography.bodyMedium)
                                        Text(
                                            "dl: ${link.downloadCount}${link.maxDownloads?.let { "/$it" } ?: ""}",
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    if (link.revokedAtUnix == null) {
                                        OutlinedButton(onClick = { onRevokeShareLink(link.id) }) {
                                            Text(strings.hubRevokeButton)
                                        }
                                    } else {
                                        StatusPill(strings.hubRevokeButton, semantic.warnBg, semantic.warnFg)
                                    }
                                }
                            }
                        }

                        HorizontalDivider()
                        Text(strings.hubIncomingTitle, style = MaterialTheme.typography.titleSmall)
                        var saveNameDraft by remember { mutableStateOf("saved-shared-file") }
                        if (hub.incomingShares.isNotEmpty()) {
                            OutlinedTextField(
                                value = saveNameDraft,
                                onValueChange = { saveNameDraft = it },
                                label = { Text(strings.hubSavedCopiedLabel) },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                        hub.incomingShares.forEach { inc ->
                            RoxiCard {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text("${inc.targetKind} #${inc.targetId}", style = MaterialTheme.typography.bodyMedium)
                                        Text("from #${inc.ownerId}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                    if (inc.allowDownload && inc.targetKind == "file") {
                                        Button(
                                            onClick = { onSaveIncomingShare(inc.id, saveNameDraft.ifBlank { "shared-${inc.targetId}" }) },
                                            enabled = !hub.busy,
                                        ) { Text(strings.hubSaveToLibraryButton) }
                                    }
                                }
                            }
                        }
                    }

                    HubTab.REQUESTS -> {
                        var nameDraft by remember { mutableStateOf("") }
                        var maxDraft by remember { mutableStateOf("10") }
                        RoxiCard {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedTextField(
                                    value = nameDraft,
                                    onValueChange = { nameDraft = it },
                                    label = { Text(strings.hubRequestNameLabel) },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                OutlinedTextField(
                                    value = maxDraft,
                                    onValueChange = { v -> maxDraft = v.filter { it.isDigit() } },
                                    label = { Text(strings.hubMaxSubmissionsLabel) },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Button(
                                    onClick = {
                                        onCreateFileRequest(nameDraft.trim(), maxDraft.toIntOrNull())
                                        nameDraft = ""
                                    },
                                    enabled = !hub.busy && nameDraft.isNotBlank(),
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Icon(Icons.Outlined.UploadFile, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(modifier = Modifier.size(6.dp))
                                    Text(strings.hubCreateButton)
                                }
                            }
                        }
                        if (hub.fileRequests.isEmpty()) {
                            Text(strings.hubRequestsEmpty, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        } else {
                            hub.fileRequests.forEach { req ->
                                RoxiCard {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(req.name, style = MaterialTheme.typography.bodyMedium)
                                            Text(
                                                "subs: ${req.submissionCount}${req.maxSubmissions?.let { "/$it" } ?: ""}",
                                                style = MaterialTheme.typography.labelSmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                        if (req.revokedAtUnix == null) {
                                            OutlinedButton(onClick = { onRevokeFileRequest(req.id) }) {
                                                Text(strings.hubRevokeButton)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    HubTab.WORKSPACES -> {
                        var wsNameDraft by remember { mutableStateOf("") }
                        var inviteTokenDraft by remember { mutableStateOf("") }
                        RoxiCard {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedTextField(
                                    value = wsNameDraft,
                                    onValueChange = { wsNameDraft = it },
                                    label = { Text(strings.hubWorkspaceNameLabel) },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Button(
                                    onClick = {
                                        onCreateWorkspace(wsNameDraft.trim())
                                        wsNameDraft = ""
                                    },
                                    enabled = !hub.busy && wsNameDraft.isNotBlank(),
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Icon(Icons.Outlined.Groups, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(modifier = Modifier.size(6.dp))
                                    Text(strings.hubCreateButton)
                                }
                                HorizontalDivider()
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                                    OutlinedTextField(
                                        value = inviteTokenDraft,
                                        onValueChange = { inviteTokenDraft = it },
                                        label = { Text(strings.hubInviteTokenLabel) },
                                        singleLine = true,
                                        modifier = Modifier.weight(1f),
                                    )
                                    OutlinedButton(
                                        onClick = {
                                            onAcceptWorkspaceInvitation(inviteTokenDraft.trim())
                                            inviteTokenDraft = ""
                                        },
                                        enabled = !hub.busy && inviteTokenDraft.isNotBlank(),
                                    ) { Text(strings.hubAcceptInviteButton) }
                                }
                            }
                        }
                        if (hub.workspaces.isEmpty()) {
                            Text(strings.hubWorkspacesEmpty, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        } else {
                            hub.workspaces.forEach { ws ->
                                RoxiCard {
                                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                        ) {
                                            Text(ws.name, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                                            StatusPill("${ws.role}${if (ws.unreadCount > 0) " · ${ws.unreadCount}" else ""}", semantic.okBg, semantic.okFg)
                                        }
                                        OutlinedButton(onClick = { onSelectWorkspace(ws.id) }) {
                                            Text(ws.name, maxLines = 1)
                                        }
                                    }
                                }
                            }
                        }
                        hub.selectedWorkspace?.let { detail ->
                            var emailDraft by remember(detail.id) { mutableStateOf("") }
                            var commentDraft by remember(detail.id) { mutableStateOf("") }
                            RoxiCard {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text("${detail.name} (${detail.role})", style = MaterialTheme.typography.titleSmall)
                                        OutlinedButton(onClick = { onMarkWorkspaceRead(detail.id) }) {
                                            Text(strings.hubMarkReadButton)
                                        }
                                    }
                                    Text("${strings.hubMembersLabel}: ${detail.members.size}", style = MaterialTheme.typography.labelMedium)
                                    detail.members.forEach { m ->
                                        Text("${m.name} (${m.role})", style = MaterialTheme.typography.bodySmall)
                                    }
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                                        OutlinedTextField(
                                            value = emailDraft,
                                            onValueChange = { emailDraft = it },
                                            label = { Text(strings.hubInviteEmailLabel) },
                                            singleLine = true,
                                            modifier = Modifier.weight(1f),
                                        )
                                        OutlinedButton(
                                            onClick = {
                                                onInviteWorkspaceMember(detail.id, emailDraft.trim(), "uploader")
                                                emailDraft = ""
                                            },
                                            enabled = !hub.busy && emailDraft.contains("@"),
                                        ) { Text(strings.hubInviteButton) }
                                    }
                                    HorizontalDivider()
                                    Text("${strings.hubCommentsLabel}: ${detail.comments.size}", style = MaterialTheme.typography.labelMedium)
                                    detail.comments.takeLast(5).forEach { c ->
                                        Text("• ${c.body}", style = MaterialTheme.typography.bodySmall)
                                    }
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                                        OutlinedTextField(
                                            value = commentDraft,
                                            onValueChange = { commentDraft = it },
                                            label = { Text(strings.hubCommentHint) },
                                            singleLine = true,
                                            modifier = Modifier.weight(1f),
                                        )
                                        Button(
                                            onClick = {
                                                onPostWorkspaceComment(detail.id, commentDraft.trim())
                                                commentDraft = ""
                                            },
                                            enabled = !hub.busy && commentDraft.isNotBlank(),
                                        ) { Text(strings.hubPostCommentButton) }
                                    }
                                }
                            }
                        }
                    }

                    HubTab.GRANTS -> {
                        val allGrants = hub.encryptedGrants.outgoing + hub.encryptedGrants.incoming
                        if (allGrants.isEmpty()) {
                            Text(strings.hubGrantsEmpty, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        } else {
                            allGrants.forEach { g ->
                                RoxiCard {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(18.dp))
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text("file #${g.fileId} → dev #${g.recipientDeviceId}", style = MaterialTheme.typography.bodyMedium)
                                            Text("fp: ${g.recipientFingerprint.take(12)}…", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                        }
                                        if (g.revokedAtUnix == null) {
                                            OutlinedButton(onClick = { onRevokeEncryptedGrant(g.id) }) {
                                                Text(strings.hubRevokeButton)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if (hub.trustedRecipients.isNotEmpty()) {
                            HorizontalDivider()
                            Text(strings.hubTrustedRecipientsLabel, style = MaterialTheme.typography.titleSmall)
                            hub.trustedRecipients.forEach { tr ->
                                Text(
                                    "• #${tr.recipientUserId} dev #${tr.recipientDeviceId} (${tr.fingerprint.take(12)}…)",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

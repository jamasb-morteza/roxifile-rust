package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.EnhancedEncryption
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.Save
import androidx.compose.material.icons.outlined.UploadFile
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.core.ItemSummary
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.VaultUiState
import com.roxifile.mobile.ui.theme.LocalRoxiSemanticColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun VaultSheet(
    vault: VaultUiState,
    language: AppLanguage,
    strings: AppStrings,
    onDismiss: () -> Unit,
    onCreateVault: (String) -> Unit,
    onUnlockWithPassword: (String) -> Unit,
    onUnlockWithRecoveryJson: (String) -> Unit,
    onLockVault: () -> Unit,
    onRequestEncryptFile: () -> Unit,
    onRequestDecryptExport: (ItemSummary) -> Unit,
    onExportRecoveryKit: () -> Unit,
    onCopyRecoveryKit: (String) -> Unit,
    onSaveRecoveryKitFile: (String) -> Unit,
    onDismissRecoveryKitPreview: () -> Unit,
    onChangePassword: (String) -> Unit,
) {
    val semantic = LocalRoxiSemanticColors.current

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
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.EnhancedEncryption,
                        contentDescription = null,
                        tint = semantic.protectedFg,
                    )
                    Text(
                        text = strings.vaultTitle,
                        style = MaterialTheme.typography.titleLarge,
                    )
                }
                if (vault.unlocked) {
                    StatusPill(
                        label = strings.vaultUnlockedBadge,
                        backgroundColor = semantic.protectedBg,
                        contentColor = semantic.protectedFg,
                        icon = Icons.Outlined.LockOpen,
                    )
                } else {
                    ProtectionBadge(isProtected = true, strings = strings)
                }
            }

            if (!vault.driveLabel.isNullOrBlank()) {
                Text(
                    text = vault.driveLabel,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            // Mandatory irreversible-loss warning matching ROXI-TRUST.01.
            Surface(
                shape = RoundedCornerShape(12.dp),
                color = semantic.warnBg,
                contentColor = semantic.warnFg,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(12.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Icon(
                        imageVector = Icons.Outlined.WarningAmber,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            text = strings.vaultWarningTitle,
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            text = strings.vaultWarningBody,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }

            vault.errorMessage?.let { err ->
                Text(
                    text = err,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }

            val pendingKit = vault.pendingRecoveryKitJson
            if (pendingKit != null) {
                Text(strings.vaultRecoveryKitTitle, style = MaterialTheme.typography.titleMedium)
                Text(
                    text = strings.vaultRecoveryKitHint,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = pendingKit,
                        style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                        maxLines = 10,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(10.dp),
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = { onSaveRecoveryKitFile(pendingKit) },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Outlined.Save, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(strings.vaultSaveRecoveryKit)
                    }
                    OutlinedButton(
                        onClick = { onCopyRecoveryKit(pendingKit) },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Outlined.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(strings.vaultCopyRecoveryKit)
                    }
                }
                TextButton(
                    onClick = onDismissRecoveryKitPreview,
                    modifier = Modifier.align(Alignment.End),
                ) {
                    Text(strings.actionClose)
                }
            } else if (!vault.hasVault) {
                var pw by remember { mutableStateOf("") }
                var confirm by remember { mutableStateOf("") }
                var localError by remember { mutableStateOf<String?>(null) }
                Text(strings.vaultCreateTitle, style = MaterialTheme.typography.titleMedium)
                OutlinedTextField(
                    value = pw,
                    onValueChange = {
                        pw = it
                        localError = null
                    },
                    label = { Text(strings.vaultPasswordLabel) },
                    visualTransformation = PasswordVisualTransformation(),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = confirm,
                    onValueChange = {
                        confirm = it
                        localError = null
                    },
                    label = { Text(strings.vaultConfirmPasswordLabel) },
                    visualTransformation = PasswordVisualTransformation(),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                localError?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
                }
                Button(
                    onClick = {
                        when {
                            pw.length < 12 -> localError = strings.vaultPasswordTooShort
                            pw != confirm -> localError = strings.vaultPasswordMismatch
                            else -> onCreateVault(pw)
                        }
                    },
                    enabled = !vault.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.vaultCreateButton)
                }
            } else if (!vault.unlocked) {
                var useRecovery by remember { mutableStateOf(false) }
                var password by remember { mutableStateOf("") }
                var recoveryJson by remember { mutableStateOf("") }
                Text(strings.vaultUnlockTitle, style = MaterialTheme.typography.titleMedium)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = !useRecovery,
                        onClick = { useRecovery = false },
                        label = { Text(strings.vaultUnlockWithPassword) },
                    )
                    FilterChip(
                        selected = useRecovery,
                        onClick = { useRecovery = true },
                        label = { Text(strings.vaultUnlockWithRecovery) },
                    )
                }
                if (!useRecovery) {
                    OutlinedTextField(
                        value = password,
                        onValueChange = { password = it },
                        label = { Text(strings.vaultPasswordLabel) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                } else {
                    OutlinedTextField(
                        value = recoveryJson,
                        onValueChange = { recoveryJson = it },
                        label = { Text(strings.vaultRecoveryJsonLabel) },
                        maxLines = 6,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Button(
                    onClick = {
                        if (useRecovery) {
                            onUnlockWithRecoveryJson(recoveryJson)
                        } else {
                            onUnlockWithPassword(password)
                        }
                    },
                    enabled = !vault.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Outlined.LockOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(6.dp))
                    Text(strings.vaultUnlockButton)
                }
            } else {
                var showChangePassword by remember { mutableStateOf(false) }
                var newPassword by remember { mutableStateOf("") }
                var pwError by remember { mutableStateOf<String?>(null) }

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = onRequestEncryptFile,
                        enabled = !vault.busy,
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Outlined.UploadFile, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(strings.vaultEncryptFileButton)
                    }
                    OutlinedButton(
                        onClick = onLockVault,
                        enabled = !vault.busy,
                    ) {
                        Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.size(4.dp))
                        Text(strings.vaultLockButton)
                    }
                }

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        onClick = onExportRecoveryKit,
                        enabled = !vault.busy,
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Outlined.Key, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.size(4.dp))
                        Text(strings.vaultExportRecoveryButton, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    OutlinedButton(
                        onClick = { showChangePassword = !showChangePassword },
                        enabled = !vault.busy,
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(strings.vaultChangePasswordButton, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }

                if (showChangePassword) {
                    OutlinedTextField(
                        value = newPassword,
                        onValueChange = {
                            newPassword = it
                            pwError = null
                        },
                        label = { Text(strings.vaultNewPasswordLabel) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    pwError?.let {
                        Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
                    }
                    Button(
                        onClick = {
                            if (newPassword.length < 12) {
                                pwError = strings.vaultPasswordTooShort
                            } else {
                                onChangePassword(newPassword)
                                newPassword = ""
                                showChangePassword = false
                            }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(strings.actionSave) }
                }

                HorizontalDivider()

                if (vault.protectedItems.isEmpty()) {
                    Text(
                        text = strings.vaultEmptyProtected,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    vault.protectedItems.forEach { entry ->
                        RoxiCard {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text(
                                        text = entry.decryptedName,
                                        style = MaterialTheme.typography.titleMedium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        text = Formatters.formatBytes(entry.item.sizeBytes, language),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    if (entry.decryptedTags.isNotEmpty()) {
                                        Text(
                                            text = entry.decryptedTags.joinToString(", ") { "#$it" },
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.primary,
                                        )
                                    }
                                }
                                OutlinedButton(onClick = { onRequestDecryptExport(entry.item) }) {
                                    Icon(Icons.Outlined.Download, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(modifier = Modifier.size(4.dp))
                                    Text(strings.vaultDecryptExportButton, maxLines = 1)
                                }
                            }
                        }
                    }
                }
            }
            Spacer(modifier = Modifier.height(6.dp))
        }
    }
}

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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BatteryChargingFull
import androidx.compose.material.icons.outlined.CleaningServices
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppStrings
import com.roxifile.mobile.i18n.AppThemeMode
import com.roxifile.mobile.i18n.Formatters
import com.roxifile.mobile.state.RoxiAppUiState
import com.roxifile.mobile.ui.theme.LocalRoxiSemanticColors

@Composable
fun SettingsScreen(
    state: RoxiAppUiState,
    strings: AppStrings,
    onSelectLanguage: (AppLanguage) -> Unit,
    onSelectTheme: (AppThemeMode) -> Unit,
    onReconcileCache: () -> Unit,
    onConnectServer: (String, String) -> Unit,
    onRefreshServerSnapshot: () -> Unit,
    onDisconnectServerLink: () -> Unit,
    onSyncCrossDeviceNow: () -> Unit,
    onOpenSharingHub: () -> Unit,
    onSelectBillingMarket: (String) -> Unit,
    onRefreshBilling: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val semantic = LocalRoxiSemanticColors.current
    val budget = state.cacheUsage.budgetBytes.coerceAtLeast(1L)
    val usedRatio = (state.cacheUsage.usedBytes.toFloat() / budget.toFloat()).coerceIn(0f, 1f)

    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                text = strings.settingsTitle,
                style = MaterialTheme.typography.titleLarge,
                color = MaterialTheme.colorScheme.onBackground,
            )
        }

        item {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(strings.settingsLanguageSection, style = MaterialTheme.typography.titleMedium)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = state.language == AppLanguage.EN,
                            onClick = { onSelectLanguage(AppLanguage.EN) },
                            label = { Text("English (LTR)") },
                        )
                        FilterChip(
                            selected = state.language == AppLanguage.FA,
                            onClick = { onSelectLanguage(AppLanguage.FA) },
                            label = { Text("فارسی (RTL)") },
                        )
                    }
                }
            }
        }

        item {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(strings.settingsThemeSection, style = MaterialTheme.typography.titleMedium)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = state.themeMode == AppThemeMode.SYSTEM,
                            onClick = { onSelectTheme(AppThemeMode.SYSTEM) },
                            label = { Text(strings.settingsThemeSystem) },
                        )
                        FilterChip(
                            selected = state.themeMode == AppThemeMode.LIGHT,
                            onClick = { onSelectTheme(AppThemeMode.LIGHT) },
                            label = { Text(strings.settingsThemeLight) },
                        )
                        FilterChip(
                            selected = state.themeMode == AppThemeMode.DARK,
                            onClick = { onSelectTheme(AppThemeMode.DARK) },
                            label = { Text(strings.settingsThemeDark) },
                        )
                    }
                }
            }
        }

        item {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(strings.settingsCacheSection, style = MaterialTheme.typography.titleMedium)
                    LinearProgressIndicator(
                        progress = { usedRatio },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(8.dp)
                            .clip(RoundedCornerShape(999.dp)),
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "${strings.settingsCacheUsed}: ${Formatters.formatBytes(state.cacheUsage.usedBytes, state.language)} / ${Formatters.formatBytes(state.cacheUsage.budgetBytes, state.language)}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            text = "${strings.settingsCacheEntries}: ${state.cacheUsage.entryCount}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Text(
                        text = "${strings.settingsCachePinned}: ${Formatters.formatBytes(state.cacheUsage.pinnedBytes, state.language)}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    OutlinedButton(
                        onClick = onReconcileCache,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.CleaningServices,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Text(
                            text = "  ${strings.settingsReconcileCache}",
                        )
                    }
                }
            }
        }

        item {
            RoxiCard {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.BatteryChargingFull,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(strings.settingsPowerSection, style = MaterialTheme.typography.titleMedium)
                        Text(
                            text = "${strings.settingsWakeInterval}: ${state.recommendedWakeSecs}s",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        item {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(strings.settingsServerLinkSection, style = MaterialTheme.typography.titleMedium)
                    val link = state.serverLink
                    val cloud = state.serverCloud
                    val snapshot = cloud.snapshot
                    if (link == null) {
                        var serverUrlDraft by remember { mutableStateOf("") }
                        var tokenDraft by remember { mutableStateOf("") }
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.CloudOff,
                                contentDescription = null,
                                tint = semantic.okFg,
                                modifier = Modifier.size(18.dp),
                            )
                            Text(
                                text = strings.settingsStandaloneStatus,
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                        Text(
                            text = strings.settingsStandaloneHint,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        OutlinedTextField(
                            value = serverUrlDraft,
                            onValueChange = { serverUrlDraft = it },
                            label = { Text(strings.settingsServerUrlLabel) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = tokenDraft,
                            onValueChange = { tokenDraft = it },
                            label = { Text(strings.settingsApiTokenLabel) },
                            placeholder = { Text(strings.settingsApiTokenHint) },
                            visualTransformation = PasswordVisualTransformation(),
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        cloud.errorMessage?.let { err ->
                            Text(
                                text = err,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                        Button(
                            onClick = {
                                onConnectServer(serverUrlDraft, tokenDraft)
                                tokenDraft = ""
                            },
                            enabled = !cloud.connecting && serverUrlDraft.isNotBlank() && tokenDraft.isNotBlank(),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(strings.settingsConnectServer)
                        }
                    } else {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.CloudDone,
                                contentDescription = null,
                                tint = semantic.okFg,
                                modifier = Modifier.size(18.dp),
                            )
                            Text(
                                text = link.serverUrl,
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                        Text(
                            text = "${strings.driveKeystorePrefix}: ${link.tokenKeystoreAlias}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (snapshot != null) {
                            Text(
                                text = "${strings.settingsCloudSummary}: ${snapshot.filesCount} files · ${snapshot.directoriesCount} folders · ${snapshot.sharingLinksCount} shares · ${snapshot.workspacesCount} workspaces · rev ${snapshot.syncRevision}",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            if (snapshot.grantedScopes.isNotEmpty()) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .horizontalScroll(rememberScrollState()),
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    snapshot.grantedScopes.forEach { scope ->
                                        StatusPill(
                                            label = scope,
                                            backgroundColor = semantic.okBg,
                                            contentColor = semantic.okFg,
                                        )
                                    }
                                    snapshot.deniedScopes.forEach { scope ->
                                        StatusPill(
                                            label = "${strings.settingsDeniedScopes}: $scope",
                                            backgroundColor = semantic.warnBg,
                                            contentColor = semantic.warnFg,
                                        )
                                    }
                                }
                            }
                        }
                        cloud.errorMessage?.let { err ->
                            Text(
                                text = err,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                onClick = onSyncCrossDeviceNow,
                                enabled = !state.crossDeviceSync.syncing,
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(Icons.Outlined.Sync, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.size(4.dp))
                                Text(strings.syncNowAction, maxLines = 1)
                            }
                            OutlinedButton(
                                onClick = onOpenSharingHub,
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(Icons.Outlined.Groups, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.size(4.dp))
                                Text(strings.syncOpenSharingHub, maxLines = 1)
                            }
                        }
                        Text(
                            text = "${strings.syncCatalogCursorLabel}: ${state.crossDeviceSync.catalogCursorUnix} · ${strings.syncMirroredItemsLabel}: ${state.crossDeviceSync.mirroredItemCount} · ${strings.syncPlaybackRevLabel}: ${state.crossDeviceSync.playbackRevision}${state.crossDeviceSync.lastDeviceLabel.takeIf { it.isNotBlank() }?.let { " ($it)" } ?: ""}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        state.crossDeviceSync.lastStatus?.let { status ->
                            Text(
                                text = status,
                                style = MaterialTheme.typography.labelSmall,
                                color = semantic.okFg,
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(
                                onClick = onRefreshServerSnapshot,
                                enabled = !cloud.connecting,
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.size(4.dp))
                                Text(strings.settingsRefreshSnapshot)
                            }
                            OutlinedButton(
                                onClick = onDisconnectServerLink,
                                modifier = Modifier.weight(1f),
                                colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                            ) {
                                Icon(Icons.Outlined.LinkOff, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.size(4.dp))
                                Text(strings.settingsDisconnectServer, maxLines = 1)
                            }
                        }
                    }
                }
            }
        }

        item {
            val billing = state.billing
            val ent = billing.cachedEntitlements
            val channelLabel = if (billing.distributionChannel == "google_play") {
                strings.billingChannelGooglePlay
            } else {
                strings.billingChannelDirectApk
            }
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(strings.billingSectionTitle, style = MaterialTheme.typography.titleMedium)
                        StatusPill(
                            label = channelLabel,
                            backgroundColor = MaterialTheme.colorScheme.secondaryContainer,
                            contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                        )
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = billing.market == "iran",
                            onClick = { onSelectBillingMarket("iran") },
                            label = { Text(strings.billingMarketIran) },
                        )
                        FilterChip(
                            selected = billing.market == "international",
                            onClick = { onSelectBillingMarket("international") },
                            label = { Text(strings.billingMarketIntl) },
                        )
                    }
                    Text(
                        text = "${strings.billingTierLabel}: ${ent.planTier.uppercase()}${ent.subscriptionStatus?.let { " ($it)" } ?: ""}",
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Medium,
                    )
                    if (!ent.gatesEnforced) {
                        StatusPill(
                            label = strings.billingFreeLaunchBadge,
                            backgroundColor = semantic.okBg,
                            contentColor = semantic.okFg,
                        )
                        Text(
                            text = strings.billingFreeLaunchNote,
                            style = MaterialTheme.typography.labelSmall,
                            color = semantic.okFg,
                        )
                    } else {
                        Text(
                            text = strings.billingGatesEnforcedNote,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Text(
                        text = "${strings.billingS3EdgeLabel}: ${Formatters.formatBytes(ent.s3EdgeStorageBytes, state.language)} · ${strings.billingAiCreditsLabel}: ${ent.aiCreditsBalance}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (billing.allowedRails.isNotEmpty()) {
                        Text(
                            text = "${strings.billingAllowedRailsLabel}: ${billing.allowedRails.joinToString(", ")}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    billing.catalog?.offers?.take(4)?.forEach { offer ->
                        Text(
                            text = "${offer.sku}: ${offer.formattedPrice}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (state.serverLink == null) {
                        Text(
                            text = strings.billingStandaloneNote,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        OutlinedButton(
                            onClick = onRefreshBilling,
                            enabled = !billing.loading,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(4.dp))
                            Text(strings.billingRefreshAction)
                        }
                    }
                    billing.errorMessage?.let { err ->
                        Text(
                            text = err,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                    Text(
                        text = strings.billingZeroPrivacyNote,
                        style = MaterialTheme.typography.labelSmall,
                        color = semantic.okFg,
                    )
                }
            }
        }

        item {
            RoxiCard {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        text = "${strings.settingsIdentityLabel}: ${state.deviceModel}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(
                        text = "${strings.settingsVersionLabel}: 0.3.0 (ROXI-MOBILE M3)",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

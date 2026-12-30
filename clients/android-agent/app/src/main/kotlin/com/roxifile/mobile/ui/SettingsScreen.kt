package com.roxifile.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BatteryChargingFull
import androidx.compose.material.icons.outlined.CleaningServices
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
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
    onDisconnectServerLink: () -> Unit,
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
                    if (link == null) {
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
                    } else {
                        Text(
                            text = link.serverUrl,
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = FontWeight.Medium,
                        )
                        Text(
                            text = "User ID: ${link.userId} · ${strings.driveKeystorePrefix}: ${link.tokenKeystoreAlias}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        OutlinedButton(
                            onClick = onDisconnectServerLink,
                            modifier = Modifier.fillMaxWidth(),
                            colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.LinkOff,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                            Text("  ${strings.settingsDisconnectServer}")
                        }
                    }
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
                        text = "${strings.settingsVersionLabel}: 0.2.0 (ROXI-MOBILE M2-A)",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

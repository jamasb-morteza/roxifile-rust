package com.roxifile.mobile.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.sp
import com.roxifile.mobile.i18n.AppLanguage
import com.roxifile.mobile.i18n.AppThemeMode

@Immutable
data class RoxiSemanticColors(
    val protectedBg: Color,
    val protectedFg: Color,
    val standardBg: Color,
    val standardFg: Color,
    val okBg: Color,
    val okFg: Color,
    val warnBg: Color,
    val warnFg: Color,
    val errBg: Color,
    val errFg: Color,
    val subtleBorder: Color,
)

private val LightSemantic = RoxiSemanticColors(
    protectedBg = Color(0xFFDCFCE7),
    protectedFg = Color(0xFF166534),
    standardBg = Color(0xFFEEF2F7),
    standardFg = Color(0xFF334155),
    okBg = Color(0xFFDCFCE7),
    okFg = Color(0xFF15803D),
    warnBg = Color(0xFFFEF3C7),
    warnFg = Color(0xFFB45309),
    errBg = Color(0xFFFEE2E2),
    errFg = Color(0xFFB91C1C),
    subtleBorder = Color(0xFFE2E8F0),
)

private val DarkSemantic = RoxiSemanticColors(
    protectedBg = Color(0xFF064E3B),
    protectedFg = Color(0xFFA7F3D0),
    standardBg = Color(0xFF1E293B),
    standardFg = Color(0xFFCBD5E1),
    okBg = Color(0xFF14532D),
    okFg = Color(0xFF86EFAC),
    warnBg = Color(0xFF451A03),
    warnFg = Color(0xFFFCD34D),
    errBg = Color(0xFF450A0A),
    errFg = Color(0xFFFCA5A5),
    subtleBorder = Color(0xFF293548),
)

val LocalRoxiSemanticColors = staticCompositionLocalOf { LightSemantic }

private val LightScheme = lightColorScheme(
    primary = Color(0xFF4F46E5),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFEEF2FF),
    onPrimaryContainer = Color(0xFF312E81),
    secondary = Color(0xFF0F766E),
    onSecondary = Color.White,
    background = Color(0xFFF5F7FA),
    onBackground = Color(0xFF0F172A),
    surface = Color.White,
    onSurface = Color(0xFF0F172A),
    surfaceVariant = Color(0xFFEEF2F7),
    onSurfaceVariant = Color(0xFF475569),
    outline = Color(0xFFCBD5E1),
    outlineVariant = Color(0xFFE2E8F0),
    error = Color(0xFFB91C1C),
    onError = Color.White,
)

private val DarkScheme = darkColorScheme(
    primary = Color(0xFF818CF8),
    onPrimary = Color(0xFF0B1026),
    primaryContainer = Color(0xFF1E1B4B),
    onPrimaryContainer = Color(0xFFE0E7FF),
    secondary = Color(0xFF2DD4BF),
    onSecondary = Color(0xFF042F2E),
    background = Color(0xFF090D16),
    onBackground = Color(0xFFF8FAFC),
    surface = Color(0xFF111827),
    onSurface = Color(0xFFF8FAFC),
    surfaceVariant = Color(0xFF1E293B),
    onSurfaceVariant = Color(0xFF94A3B8),
    outline = Color(0xFF334155),
    outlineVariant = Color(0xFF293548),
    error = Color(0xFFF87171),
    onError = Color(0xFF450A0A),
)

private val RoxiTypography = Typography(
    headlineSmall = TextStyle(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold),
    titleLarge = TextStyle(fontSize = 18.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
    titleMedium = TextStyle(fontSize = 15.sp, lineHeight = 21.sp, fontWeight = FontWeight.SemiBold),
    bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 20.sp),
    bodySmall = TextStyle(fontSize = 12.sp, lineHeight = 17.sp),
    labelMedium = TextStyle(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium),
    labelSmall = TextStyle(fontSize = 11.sp, lineHeight = 14.sp, fontWeight = FontWeight.Medium),
)

@Composable
fun RoxiTheme(
    language: AppLanguage,
    themeMode: AppThemeMode,
    content: @Composable () -> Unit,
) {
    val isDark = when (themeMode) {
        AppThemeMode.SYSTEM -> isSystemInDarkTheme()
        AppThemeMode.LIGHT -> false
        AppThemeMode.DARK -> true
    }
    val direction = if (language.isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
    CompositionLocalProvider(
        LocalLayoutDirection provides direction,
        LocalRoxiSemanticColors provides if (isDark) DarkSemantic else LightSemantic,
    ) {
        MaterialTheme(
            colorScheme = if (isDark) DarkScheme else LightScheme,
            typography = RoxiTypography,
            content = content,
        )
    }
}

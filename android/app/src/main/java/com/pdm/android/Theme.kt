package com.pdm.android

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

enum class ThemeMode { System, Dark, Light }

/** PDM mobile tokens — same family as the desktop obsidian/daylight themes. */
data class PdmColors(
    val bg: Color,
    val surface: Color,
    val surface2: Color,
    val sidebar: Color,
    val border: Color,
    val text: Color,
    val muted: Color,
    val primary: Color,
    val primaryFg: Color,
    val accent: Color,
    val accentFg: Color,
    val success: Color,
    val warning: Color,
    val danger: Color,
    val dark: Boolean,
)

val DarkPdmColors = PdmColors(
    bg = Color(0xFF121317),
    surface = Color(0xFF16181E),
    surface2 = Color(0xFF1B1D24),
    sidebar = Color(0xFF0D0E11),
    border = Color(0xFF262A33),
    text = Color(0xFFE2E8F0),
    muted = Color(0xFF94A3B8),
    primary = Color(0xFF3B82F6),
    primaryFg = Color(0xFFFFFFFF),
    accent = Color(0xFF172554),
    accentFg = Color(0xFFBFDBFE),
    success = Color(0xFF10B981),
    warning = Color(0xFFF59E0B),
    danger = Color(0xFFF43F5E),
    dark = true,
)

val LightPdmColors = PdmColors(
    bg = Color(0xFFFFFFFF),
    surface = Color(0xFFF9FAFB),
    surface2 = Color(0xFFF3F4F6),
    sidebar = Color(0xFFF3F4F6),
    border = Color(0xFFE5E7EB),
    text = Color(0xFF111827),
    muted = Color(0xFF6B7280),
    primary = Color(0xFF2563EB),
    primaryFg = Color(0xFFFFFFFF),
    accent = Color(0xFFDBEAFE),
    accentFg = Color(0xFF1E40AF),
    success = Color(0xFF059669),
    warning = Color(0xFFD97706),
    danger = Color(0xFFE11D48),
    dark = false,
)

val LocalPdmColors = staticCompositionLocalOf { DarkPdmColors }

@Composable
fun pdmColors(): PdmColors = LocalPdmColors.current

@Composable
fun PdmTheme(mode: ThemeMode, content: @Composable () -> Unit) {
    val dark = when (mode) {
        ThemeMode.System -> isSystemInDarkTheme()
        ThemeMode.Dark -> true
        ThemeMode.Light -> false
    }
    val colors = if (dark) DarkPdmColors else LightPdmColors
    val scheme = if (dark) {
        darkColorScheme(
            primary = colors.primary,
            onPrimary = colors.primaryFg,
            background = colors.bg,
            onBackground = colors.text,
            surface = colors.surface,
            onSurface = colors.text,
            surfaceVariant = colors.surface2,
            onSurfaceVariant = colors.muted,
            outline = colors.border,
            error = colors.danger,
        )
    } else {
        lightColorScheme(
            primary = colors.primary,
            onPrimary = colors.primaryFg,
            background = colors.bg,
            onBackground = colors.text,
            surface = colors.surface,
            onSurface = colors.text,
            surfaceVariant = colors.surface2,
            onSurfaceVariant = colors.muted,
            outline = colors.border,
            error = colors.danger,
        )
    }
    CompositionLocalProvider(LocalPdmColors provides colors) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}

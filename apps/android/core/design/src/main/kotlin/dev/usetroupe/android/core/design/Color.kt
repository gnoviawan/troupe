package dev.usetroupe.android.core.design

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color

// Placeholder values, roughly the PWA's dark and light surfaces
// (src/renderer/index.css). The design-token unit replaces this file.

internal val TroupeDarkColors: ColorScheme = darkColorScheme(
    primary = Color(0xFF4A9DF5),
    onPrimary = Color(0xFF0B0D0F),
    background = Color(0xFF0E1012),
    onBackground = Color(0xFFE4E4E7),
    surface = Color(0xFF15171A),
    onSurface = Color(0xFFE4E4E7),
    onSurfaceVariant = Color(0xFF8E94A0),
    outline = Color(0xFF2A2D30),
)

internal val TroupeLightColors: ColorScheme = lightColorScheme(
    primary = Color(0xFF1F6FD1),
    onPrimary = Color(0xFFFFFFFF),
    background = Color(0xFFFFFFFF),
    onBackground = Color(0xFF18181B),
    surface = Color(0xFFF7F7F8),
    onSurface = Color(0xFF18181B),
    onSurfaceVariant = Color(0xFF6B7080),
    outline = Color(0xFFE2E3E6),
)

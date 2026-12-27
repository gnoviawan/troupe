package dev.usetroupe.android.core.design

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext

val LocalTroupeColors = staticCompositionLocalOf { TroupeColors.Dark }
val LocalTroupeTypography = staticCompositionLocalOf { TroupeTypography.Default }
val LocalTroupeShadows = staticCompositionLocalOf { TroupeShadows.Dark }

/**
 * Troupe's design system. Dark is the default, as on the PWA (`types/settings.ts:285`): the app
 * does not follow the OS scheme on its own. [reducedMotion] defaults to the system's "Remove
 * animations" setting.
 */
@Composable
fun TroupeTheme(
    dark: Boolean = true,
    reducedMotion: Boolean? = null,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val reduced = reducedMotion ?: remember(context) { context.animationsRemoved() }
    val colors = if (dark) TroupeColors.Dark else TroupeColors.Light
    val shadows = if (dark) TroupeShadows.Dark else TroupeShadows.Light
    val typography = TroupeTypography.Default
    CompositionLocalProvider(
        LocalTroupeColors provides colors,
        LocalTroupeTypography provides typography,
        LocalTroupeShadows provides shadows,
        LocalReducedMotion provides reduced,
    ) {
        MaterialTheme(
            colorScheme = colors.toMaterial(),
            typography = typography.toMaterial(),
            content = content,
        )
    }
}

/** The scaffold's original parameter name, kept so existing callers compile. */
@Composable
fun TroupeTheme(darkTheme: Boolean, content: @Composable () -> Unit) {
    TroupeTheme(dark = darkTheme, reducedMotion = null, content = content)
}

/** Reads the current Troupe tokens: `TroupeTheme.colors.popover`, `TroupeTheme.typography.row`. */
object TroupeTheme {
    val colors: TroupeColors
        @Composable @ReadOnlyComposable
        get() = LocalTroupeColors.current

    val typography: TroupeTypography
        @Composable @ReadOnlyComposable
        get() = LocalTroupeTypography.current

    val shadows: TroupeShadows
        @Composable @ReadOnlyComposable
        get() = LocalTroupeShadows.current

    val reducedMotion: Boolean
        @Composable @ReadOnlyComposable
        get() = LocalReducedMotion.current

    /** The moves of a phone page: instant when the system removes animations. */
    val motion: TroupeMotion
        @Composable @ReadOnlyComposable
        get() = TroupeMotion.of(LocalReducedMotion.current)

    val spacing: TroupeSpacing get() = TroupeSpacing
    val radii: TroupeRadii get() = TroupeRadii
}

/** Material slots filled from Troupe tokens, so stock Material components read the right colours. */
internal fun TroupeColors.toMaterial(): ColorScheme {
    val scheme = if (isDark) darkColorScheme() else lightColorScheme()
    return scheme.copy(
        primary = primaryFill,
        onPrimary = primaryForeground,
        primaryContainer = primaryFill,
        onPrimaryContainer = primaryForeground,
        secondary = secondary,
        onSecondary = secondaryForeground,
        secondaryContainer = muted,
        onSecondaryContainer = foreground,
        tertiary = done,
        onTertiary = doneForeground,
        background = background,
        onBackground = foreground,
        surface = background,
        onSurface = foreground,
        surfaceVariant = muted,
        onSurfaceVariant = mutedForeground,
        surfaceContainerLowest = background,
        surfaceContainerLow = card,
        surfaceContainer = card,
        surfaceContainerHigh = popover,
        surfaceContainerHighest = muted,
        inverseSurface = foreground,
        inverseOnSurface = background,
        inversePrimary = primary,
        error = destructive,
        onError = destructiveForeground,
        errorContainer = destructiveFill,
        onErrorContainer = destructiveForeground,
        outline = fieldBorder,
        outlineVariant = border,
        scrim = overlay,
    )
}

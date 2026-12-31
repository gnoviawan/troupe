package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember

/** At once: what draws an SVG here stops when it takes too long. */
@Composable
internal actual fun rememberLogo(key: LogoKey, isBundled: () -> Boolean, draw: () -> LogoPicture): LogoPicture? = remember(key) { draw() }

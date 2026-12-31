package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf

/** Whether something dark stands under the system bars, whose icons must then be light in the light theme too. */
@Stable
class DarkBars {
    internal var overStatus by mutableIntStateOf(0)
    internal var overNavigation by mutableIntStateOf(0)

    val status: Boolean get() = overStatus > 0
    val navigation: Boolean get() = overNavigation > 0
}

val LocalDarkBars = staticCompositionLocalOf { DarkBars() }

/** Call it in a scrim that reaches the status bar, and with [navigation] the navigation bar, while it is [up]. */
@Composable
fun DarkenBars(up: Boolean, navigation: Boolean) {
    if (!up) return
    val bars = LocalDarkBars.current
    DisposableEffect(bars, navigation) {
        bars.overStatus++
        if (navigation) bars.overNavigation++
        onDispose {
            bars.overStatus--
            if (navigation) bars.overNavigation--
        }
    }
}

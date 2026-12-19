package dev.usetroupe.android

import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.ui.NavDisplay

/** Top-level destinations. Feature units add routes here as their screens land. */
sealed interface Route {
    data object Placeholder : Route
}

@Composable
fun TroupeNavHost() {
    val backStack = remember { mutableStateListOf<Route>(Route.Placeholder) }
    NavDisplay(
        backStack = backStack,
        onBack = { backStack.removeLastOrNull() },
        entryProvider = { route ->
            when (route) {
                Route.Placeholder -> NavEntry(route) { PlaceholderScreen(BuildConfig.VERSION_NAME) }
            }
        },
    )
}

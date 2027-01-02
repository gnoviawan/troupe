package dev.usetroupe.android.nav

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.toMutableStateList
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.Gate

/**
 * The app's destinations. A signed-in app shows four tabs, each a back stack from its [TabRoot].
 * Every other screen belongs to a feature, whose sealed subinterface is in its own `*Pages.kt`.
 */
sealed interface Route {
    /** A tab's first screen: Home for Chats, the project-scoped screen for the others. */
    data class TabRoot(val tab: Tab) : Route {
        override val inWorkspace: Boolean get() = true
    }

    /** A screen of the shell: the chat on screen follows it ([chatOnScreen], null for none). */
    val inWorkspace: Boolean get() = false

    /** The chat this route shows or sits on: the chat screen keeps it open underneath. */
    val chatOnScreen: String? get() = null

    /** What makes this the same screen across a change of route, for NavDisplay and its saved state. */
    val screenKey: String get() = toString()

    companion object {
        fun root(gate: Gate): Route = when (gate) {
            Gate.Loading -> HostsRoute.Loading
            Gate.SignIn -> HostsRoute.SignIn
            Gate.NoHosts -> HostsRoute.NoHosts
            Gate.Shell -> TabRoot(Tab.Chats)
        }

        /** Lazy: a route's class loads this companion, so its forms cannot be built with it. */
        internal val screens: List<SavedScreen<*>> by lazy {
            listOf(screen<TabRoot>("tab", { it.tab.name }) { name -> Tab.entries.firstOrNull { it.name == name }?.let(::TabRoot) }) +
                hostsScreens + chatsScreens + terminalScreens + filesScreens + githubScreens + settingsScreens
        }

        /** The text [route] is saved as. An app update must still read it, so a form never changes. */
        fun encode(route: Route): String =
            screens.firstNotNullOfOrNull { it.encode(route) } ?: error("$route has no saved form in its *Pages.kt")

        fun decode(value: String): Route? {
            val name = value.substringBefore(':')
            val argument = value.substringAfter(':', missingDelimiterValue = "").takeIf { ':' in value }
            return screens.firstOrNull { it.name == name }?.decode(argument)
        }

        /** Keeps the back stack across rotation and process death (the saved-state bundle). */
        val StackSaver: Saver<SnapshotStateList<Route>, ArrayList<String>> = Saver(
            save = { stack -> ArrayList(stack.map(::encode)) },
            restore = { saved -> saved.mapNotNull(::decode).toMutableStateList() },
        )
    }
}

package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.scope
import dev.usetroupe.android.feature.projects.terminal.SnapshotsScreen
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionScreen
import dev.usetroupe.android.feature.projects.terminal.TerminalsScreen
import dev.usetroupe.android.ui.TerminalNav
import dev.usetroupe.android.ui.TerminalViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** The Terminal tab's pages, on its own stack. */
sealed interface TerminalRoute : Route {
    /** One terminal full screen. */
    data class TerminalSession(val terminalId: String) : TerminalRoute

    /** The project's snapshots. */
    data object TerminalSnapshots : TerminalRoute
}

internal val terminalScreens = listOf(
    screen<TerminalRoute.TerminalSession>("terminal", { it.terminalId }) { id -> id.ifEmpty { null }?.let(TerminalRoute::TerminalSession) },
    screen("terminal-snapshots", TerminalRoute.TerminalSnapshots),
)

@Composable
internal fun TerminalPage(app: NavScope, route: TerminalRoute) {
    when (route) {
        is TerminalRoute.TerminalSession -> TerminalSessionPane(app.vms.terminal, route.terminalId)
        TerminalRoute.TerminalSnapshots -> {
            val state by app.vms.terminal.snapshots.collectAsStateWithLifecycle()
            SnapshotsScreen(state, app.vms.terminal::onSnapshots)
        }
    }
}

@Composable
internal fun TerminalTab(app: NavScope, shell: ShellUiState, tabBar: @Composable () -> Unit) {
    val state by app.vms.terminal.list.collectAsStateWithLifecycle()
    TerminalsScreen(state, shell.scope(Tab.Terminal), app.vms.terminal::onList, tabBar)
}

internal fun CoroutineScope.collectTerminal(app: NavScope) {
    launch {
        app.vms.terminal.nav.collect { nav ->
            when (nav) {
                is TerminalNav.OpenSession -> app.nav.pushOn(Tab.Terminal, TerminalRoute.TerminalSession(nav.terminalId))
                is TerminalNav.ReplaceSession -> app.nav.editTab(Tab.Terminal) {
                    it.dropLastWhile { r -> r is TerminalRoute.TerminalSession } + TerminalRoute.TerminalSession(nav.terminalId)
                }
                TerminalNav.Back -> app.nav.editTab(Tab.Terminal, BackStack::pop)
                TerminalNav.OpenSnapshots -> app.nav.pushOn(Tab.Terminal, TerminalRoute.TerminalSnapshots)
                TerminalNav.OpenProjects -> app.vms.shell.onEvent(ShellEvent.OpenScope(Tab.Terminal))
                is TerminalNav.Copy -> app.copy(nav.text)
                is TerminalNav.NewChat -> {
                    app.vms.launcher.open(nav.projectId, nav.draft)
                    app.nav.openLauncher(nav.projectId)
                }
            }
        }
    }
}

/** One terminal full screen. Until its session is open here the screen is blank. */
@Composable
private fun TerminalSessionPane(vm: TerminalViewModel, terminalId: String) {
    DisposableEffect(terminalId) {
        vm.show(terminalId)
        onDispose { vm.hide(terminalId) }
    }
    val state by vm.session.collectAsStateWithLifecycle()
    val session = state
    if (session == null || session.id != terminalId) {
        Blank()
    } else {
        TerminalSessionScreen(session, vm::onSession)
    }
}

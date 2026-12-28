package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.feature.chat.github.GithubChecksScreen
import dev.usetroupe.android.feature.chat.github.GithubItemScreen
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeScreen
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.scope
import dev.usetroupe.android.ui.GithubNav
import dev.usetroupe.android.ui.GithubViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The GitHub tab's pages. */
sealed interface GithubRoute : Route {
    override val inWorkspace: Boolean get() = true

    /** A PR or an issue; [kind] is the host's word (`pr`, `issue`). */
    data class GithubItem(val kind: String, val number: Long) : GithubRoute

    /** A PR's checks and its failed job's log. */
    data class GithubChecks(val number: Long) : GithubRoute
}

internal val githubScreens = listOf(
    screen<GithubRoute.GithubItem>("github-item", { parts(it.kind, it.number.toString()) }) { saved ->
        split(saved, 2)?.let { (kind, number) -> number.toLongOrNull()?.let { GithubRoute.GithubItem(kind, it) } }
    },
    screen<GithubRoute.GithubChecks>("github-checks", { it.number.toString() }) { number -> number.toLongOrNull()?.let(GithubRoute::GithubChecks) },
)

@Composable
internal fun GithubPage(app: NavScope, route: GithubRoute) {
    when (route) {
        is GithubRoute.GithubItem -> GithubItemPane(app.vms.github, route)
        is GithubRoute.GithubChecks -> GithubChecksPane(app.vms.github, route.number)
    }
}

internal fun CoroutineScope.collectGithub(app: NavScope) {
    launch {
        app.vms.github.nav.collect { nav ->
            when (nav) {
                is GithubNav.OpenItem -> app.nav.openOn(Tab.GitHub, GithubRoute.GithubItem(nav.kind.wire, nav.number))
                is GithubNav.OpenChecks -> app.nav.openOn(Tab.GitHub, GithubRoute.GithubChecks(nav.number))
                GithubNav.OpenProjects -> app.vms.shell.onEvent(ShellEvent.OpenScope(Tab.GitHub))
                GithubNav.Back -> app.nav.editTab(Tab.GitHub, BackStack::pop)
                is GithubNav.Copy -> app.copy(nav.text)
                is GithubNav.OpenUrl -> app.openUrl(nav.url)
                is GithubNav.HandOff -> {
                    app.vms.launcher.open(nav.projectId, nav.draft)
                    app.nav.openLauncher(nav.projectId)
                }
            }
        }
    }
}

/** The GitHub tab root; the setup card checks the login again every 15 s while it shows. */
@Composable
internal fun GithubTab(github: GithubViewModel, shell: ShellUiState, tabBar: @Composable () -> Unit) {
    LaunchedEffect(Unit) { github.open() }
    val state by github.state.collectAsStateWithLifecycle()
    val setup = state.body is GithubHomeBody.Setup
    LaunchedEffect(setup) {
        while (setup) {
            delay(GITHUB_SETUP_POLL_MS)
            github.poll()
        }
    }
    GithubHomeScreen(state = state, scope = shell.scope(Tab.GitHub), onEvent = github::onEvent, tabBar = tabBar)
}

private const val GITHUB_SETUP_POLL_MS = 15_000L

@Composable
private fun GithubItemPane(github: GithubViewModel, route: GithubRoute.GithubItem) {
    val kind = if (route.kind == GithubItemKind.Pr.wire) GithubItemKind.Pr else GithubItemKind.Issue
    val flow = remember(route) { github.item(kind, route.number) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val s = state
    if (s == null) {
        Blank()
        return
    }
    GithubItemScreen(s, { github.onItem(kind, route.number, it) })
}

@Composable
private fun GithubChecksPane(github: GithubViewModel, number: Long) {
    val flow = remember(number) { github.checks(number) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val s = state
    if (s == null) {
        Blank()
        return
    }
    GithubChecksScreen(s, { github.onChecks(number, it) })
}

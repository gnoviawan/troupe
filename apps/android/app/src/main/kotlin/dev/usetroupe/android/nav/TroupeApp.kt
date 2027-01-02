package dev.usetroupe.android.nav

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.navigation3.ui.NavDisplay
import dev.usetroupe.android.core.design.LocalProjectLooks
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeToast
import dev.usetroupe.android.feature.hosts.DevicePendingScreen
import dev.usetroupe.android.feature.hosts.OfflineHostScreen
import dev.usetroupe.android.feature.hosts.RemotePolicyOffScreen
import dev.usetroupe.android.feature.projects.shell.LocalToastFloor
import dev.usetroupe.android.feature.projects.shell.ShellOverlays
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.ToastFloor
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import dev.usetroupe.android.feature.projects.shell.overToastFloor
import dev.usetroupe.android.feature.projects.shell.toastFloor
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.ui.Gate
import dev.usetroupe.android.ui.HostCover
import kotlinx.coroutines.flow.filterNotNull

/**
 * The single-activity navigation. The gate picks the root (sign in, no hosts, or the shell). The
 * shell is four tabs (Chats, Terminal, Files, GitHub), each with its own back stack ([TabStacks]);
 * a pushed screen (a chat, search, settings, the add-computer flow) covers the tab bar.
 * System and predictive back pop the tab on screen, a tab's root goes back to Chats, and back on
 * Home leaves the app, or returns to the tab that sent the reader there to start a chat. Sheets take back first because they register their handlers later in
 * composition. One sheet is open at a time: the shell's reducer keeps a single one.
 *
 * Each feature's screens, their saved form and what its view model opens are in its own
 * `*Pages.kt`. [AppNav] holds the back stacks.
 *
 * [lastChat] restores the chat that was on screen after process death, when the saved stack is gone.
 */
@Composable
fun TroupeApp(
    vms: AppViewModels,
    lastChat: suspend () -> String?,
    onOpenUrl: (String) -> Unit,
    onExit: () -> Unit,
    /** Chats asked for by a tapped notification, also the one that started the app. */
    noticeTaps: NoticeTaps = remember { NoticeTaps() },
    /** The chat on screen, or null. */
    onShowing: (chatId: String?) -> Unit = {},
    scanPreview: (@Composable (Modifier, Boolean, (String) -> Unit) -> Unit)? = null,
) {
    val context = LocalContext.current
    val nav = rememberAppNav(vms.hosts.gate)
    val openUrl by rememberUpdatedState(onOpenUrl)
    val app = remember(vms, nav, context, scanPreview) {
        NavScope(vms, nav, context, openUrl = { openUrl(it) }, scanPreview = scanPreview)
    }
    val gate by vms.hosts.gate.collectAsStateWithLifecycle()

    // A tapped notification says which chat opens at a cold start, before the last one.
    LaunchedEffect(gate) { nav.follow(gate) { lastChat().takeUnless { noticeTaps.tapped } } }

    LaunchedEffect(gate) {
        if (gate != Gate.Shell) return@LaunchedEffect
        noticeTaps.pending.filterNotNull().collect { place ->
            val switches = !vms.hosts.isShown(place.hostId)
            if (vms.hosts.show(place.hostId)) {
                if (switches || place.chatId == null) nav.startOver()
                place.chatId?.let(nav::openChat)
            }
            noticeTaps.done(place)
        }
    }

    LaunchedEffect(Unit) {
        collectHosts(app)
        collectChats(app)
        collectSettings(app)
        collectTerminal(app)
        collectFiles(app)
        collectGithub(app)
    }

    val visible = nav.visible(gate)

    // The chat on screen follows the top of the stack; a subagent or diff keeps its chat open.
    val top = visible.lastOrNull()
    // Two computers can have the same chat, and then only the computer changes.
    val shownHost by vms.hosts.shownHost.collectAsStateWithLifecycle()
    LaunchedEffect(top, shownHost) { onShowing(top?.chatOnScreen) }
    LaunchedEffect(top) {
        val chatId = top?.chatOnScreen
        if (top?.inWorkspace == true || chatId != null) {
            vms.chat.show(chatId)
            vms.shell.setChatOnScreen(chatId)
        }
        if (top == Route.TabRoot(Tab.Chats)) vms.chat.leftForHome()
    }

    if (visible.isEmpty()) {
        Blank()
        return
    }
    // NavDisplay owns back above a root.
    BackHandler(enabled = gate == Gate.Shell && nav.tabs.rootGoesBack && nav.tabs.visible.size == 1) { nav.back(gate) }
    val looks by vms.shell.projectLooks.collectAsStateWithLifecycle()
    CompositionLocalProvider(LocalToastFloor provides remember { ToastFloor() }, LocalProjectLooks provides looks) {
        Box(Modifier.fillMaxSize()) {
            val motion = rememberNavMotion()
            OwnLocals {
                NavDisplay(
                    backStack = visible,
                    entryDecorators = rememberScreenDecorators(),
                    transitionSpec = motion.change,
                    popTransitionSpec = motion.change,
                    predictivePopTransitionSpec = motion.swipeBack,
                    onBack = {
                        motion.onBack()
                        if (!nav.back(gate)) onExit()
                    },
                    entryProvider = { route -> routeEntry(route) { Page(app, route) } },
                )
            }
            if (gate == Gate.Shell) {
                ShellCover(app, covering = top?.inWorkspace == true)
                val shell by vms.shell.state.collectAsStateWithLifecycle()
                ShellOverlays(shell, app.onShell, changes = { vms.shell.projectChanges.collectAsStateWithLifecycle().value })
                val notice by vms.connectors.toast.collectAsStateWithLifecycle()
                TroupeToast(notice, vms.connectors::toastGone, Modifier.align(Alignment.BottomCenter).overToastFloor(), vms.connectors::toastAction)
                val unstarted by vms.launcher.toast.collectAsStateWithLifecycle()
                val atHome = top == Route.TabRoot(Tab.Chats)
                LaunchedEffect(unstarted, atHome) { if (atHome && unstarted != null) vms.launcher.toastGone() }
                TroupeToast(unstarted.takeUnless { atHome }, vms.launcher::toastGone, Modifier.align(Alignment.BottomCenter).overToastFloor())
            }
        }
    }
}

@Composable
internal fun Page(app: NavScope, route: Route) {
    when (route) {
        is Route.TabRoot -> TabPage(app, route.tab)
        is HostsRoute -> HostsPage(app, route)
        is ChatsRoute -> ChatsPage(app, route)
        is TerminalRoute -> TerminalPage(app, route)
        is FilesRoute -> FilesPage(app, route)
        is GithubRoute -> GithubPage(app, route)
        is SettingsRoute -> SettingsPage(app, route)
    }
}

/** A tab's first screen with the tab bar. Times and the branch are read again each time one shows. */
@Composable
private fun TabPage(app: NavScope, tab: Tab) {
    LaunchedEffect(tab) { app.vms.shell.tick() }
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(lifecycle) { lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { app.vms.home.followFailures() } }
    val shell by app.vms.shell.state.collectAsStateWithLifecycle()
    val tabBar = @Composable {
        TroupeTabBar(current = tab, attentionCount = shell.attentionCount, onSelect = app.nav::selectTab, modifier = Modifier.toastFloor())
    }
    when (tab) {
        Tab.Chats -> HomeTab(app, shell, tabBar)
        Tab.Terminal -> TerminalTab(app, shell, tabBar)
        Tab.Files -> FilesTab(app, shell, tabBar)
        Tab.GitHub -> GithubTab(app.vms.github, shell, tabBar)
    }
}

/**
 * A computer that does not let this phone in (pending approval, remote access off, pair again) covers
 * the shell's screens, but not the sheets and toasts above them. One that is only offline does not:
 * the pages keep what they show and the header says it.
 */
@Composable
private fun ShellCover(app: NavScope, covering: Boolean) {
    val cover by app.vms.hosts.cover.collectAsStateWithLifecycle()
    if (!covering) return
    when (val c = cover) {
        HostCover.None -> Unit
        is HostCover.Pending -> DevicePendingScreen(c.state, app.vms.hosts::onPending)
        is HostCover.PolicyOff -> RemotePolicyOffScreen(c.state, app.vms.hosts::onPolicyOff)
        is HostCover.Offline -> if (c.unreachable() == null) OfflineHostScreen(c.state, app.vms.hosts::onOffline)
    }
}

@Composable
internal fun Blank() {
    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background))
}

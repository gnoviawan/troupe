package dev.usetroupe.android.nav

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.usetroupe.android.AppGraph
import dev.usetroupe.android.core.design.DarkBars
import dev.usetroupe.android.core.design.LocalDarkBars
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.LocalDictationSettings
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.notifications.ChatPlace
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.platform.Phone
import dev.usetroupe.android.platform.PhoneServices
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectionReport
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellMapping
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.TerminalViewModel
import dev.usetroupe.android.ui.replyMediaLoader
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * The whole app in its one window: the theme, one of each screen model built from [graph], and the
 * navigation. The shell of each phone shows this and nothing else.
 *
 * A screen model outlives the window, so it gets [services] and never [phone].
 *
 * The shell itself opens the pages of [AppGraph.signInUrls] while its window is on screen. They are not
 * repeated, so it has to listen before the first frame, also when the window was made anew.
 */
@Composable
fun AppRoot(
    graph: AppGraph,
    services: PhoneServices,
    phone: Phone,
    noticeTaps: NoticeTaps,
    /** The computers' model, for what the shell hears from outside: a pairing link, and the return to the app. */
    onHosts: (HostsViewModel) -> Unit,
    /** Back on the first screen. */
    onExit: () -> Unit,
    /** The phone's own theme, which an app on System follows. */
    phoneIsDark: Boolean = isSystemInDarkTheme(),
) {
    val dark = graph.appearance.mode.collectAsStateWithLifecycle().value.isDark(phoneIsDark)
    val darkBars = remember { DarkBars() }
    LaunchedEffect(dark, darkBars.status, darkBars.navigation) { phone.followTheme(dark, dark || darkBars.status, dark || darkBars.navigation) }
    TroupeTheme(dark = dark) {
        val vms = appViewModels(graph, services, noticeTaps)
        LaunchedEffect(vms.connectors, dark) { vms.connectors.follow(dark) }
        LaunchedEffect(vms.connectors) {
            launch { vms.connectors.signInPages.collect(phone::openSignIn) }
            launch { vms.connectors.signedIn.collect { phone.closeSignIn() } }
        }
        LaunchedEffect(vms.hosts) { onHosts(vms.hosts) }
        CompositionLocalProvider(
            LocalDictationSettings provides graph.dictation,
            LocalMediaLoader provides vms.chat.mediaLoader,
            LocalDarkBars provides darkBars,
        ) {
            TroupeApp(
                vms = vms,
                phone = phone,
                lastChat = { graph.appState.load().chatId },
                onExit = onExit,
                noticeTaps = noticeTaps,
                onShowing = { chatId ->
                    val hostId = graph.sessions.activeHostId.value
                    graph.notifications.showing(if (chatId == null || hostId == null) null else ChatPlace(hostId, chatId))
                },
            )
        }
    }
}

@Composable
private fun appViewModels(graph: AppGraph, services: PhoneServices, noticeTaps: NoticeTaps): AppViewModels {
    val hosts = viewModel {
        HostsViewModel(
            graph.hosts,
            graph.sessions,
            graph.signIn,
            graph.appState,
            offlineChats = graph.offlineChats,
            deviceName = services.about.deviceName,
            askedFor = { noticeTaps.pending.value?.hostId },
        )
    }
    val computerName = remember { combine(graph.hosts.hosts, graph.sessions.activeHostId) { hosts, id -> hosts?.firstOrNull { it.hostId == id }?.name } }
    val connectors = viewModel { ConnectorsViewModel(graph.sessions, services.signInCallback) }
    val launcher = viewModel {
        LauncherViewModel(
            graph.sessions,
            computerName = computerName,
            lastPicks = graph.launchPicks,
            modelUses = graph.modelUses,
            drafts = graph.drafts,
            connectors = connectors,
        )
    }
    val shell = viewModel { ShellViewModel(graph.sessions, graph.hosts, graph.appState, starts = launcher.starts) }
    return AppViewModels(
        hosts = hosts,
        shell = shell,
        home = viewModel { HomeViewModel(graph.sessions, shell.state, shell.projectChanges, shell.failures, shell.seen) },
        chat = viewModel {
            ChatViewModel(
                graph.sessions,
                graph.appState,
                starts = launcher.starts,
                drafts = graph.drafts,
                computerName = computerName,
                connectors = connectors,
                modelUses = graph.modelUses,
                mediaLoader = graph.media ?: replyMediaLoader(graph.sessions, services.webMedia, services.videoReader),
            )
        },
        launcher = launcher,
        connectors = connectors,
        settings = viewModel {
            SettingsViewModel(
                settings = graph.settings,
                hosts = graph.hosts,
                sessions = graph.sessions,
                appearance = graph.appearance,
                about = services.about,
                computers = hosts.picker.map { picker -> picker.hosts.map(ShellMapping::settingsComputer) },
                rows = computerRows,
                phoneRows = if (services.notifies) phoneRows(graph.notifications.state) else emptyMap(),
                connectionReport = { ConnectionReport.build(graph.hosts, graph.sessions) },
                dictationLanguage = graph.dictation.language.map(services::dictationLanguageName),
            )
        },
        files = viewModel { FilesViewModel(graph.sessions, computerName = { shell.state.value.host?.name }, drafts = graph.drafts) },
        github = viewModel { GithubViewModel(graph.sessions, computerName = { shell.state.value.host?.name }) },
        terminal = viewModel { TerminalViewModel(graph.sessions, graph.terminals, graph.terminalNotes, shell.state) },
        notifications = viewModel { NotificationsViewModel(graph.notifications, graph.hosts, services.canAskToUnlock) },
    )
}

package dev.usetroupe.android.nav

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation3.ui.NavDisplay
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.files.CommitScreen
import dev.usetroupe.android.feature.chat.github.GithubChecksScreen
import dev.usetroupe.android.feature.chat.github.GithubItemScreen
import dev.usetroupe.android.feature.chat.files.FileSearchScreen
import dev.usetroupe.android.feature.chat.files.FileViewScreen
import dev.usetroupe.android.feature.chat.files.HistoryScreen
import dev.usetroupe.android.feature.chat.composer.ComposerOverlays
import dev.usetroupe.android.feature.chat.composer.HomeComposer
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherOverlays
import dev.usetroupe.android.feature.chat.composer.DictationLanguageSetting
import dev.usetroupe.android.feature.chat.composer.NewChatLauncherScreen
import dev.usetroupe.android.feature.chat.transcript.ChatOfflineState
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalLinkPreviews
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.OFFLINE_PLACEHOLDER
import dev.usetroupe.android.feature.chat.transcript.TranscriptOverlayBox
import dev.usetroupe.android.feature.chat.transcript.cards.CardHooks
import dev.usetroupe.android.feature.chat.transcript.cards.LocalCardHooks
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.FileDiffEvent
import dev.usetroupe.android.feature.chat.work.FileDiffScreen
import dev.usetroupe.android.feature.chat.work.NarrationContent
import dev.usetroupe.android.feature.chat.work.SubagentReadOnlyBar
import dev.usetroupe.android.feature.chat.work.SubagentRowContent
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.feature.chat.work.TranscriptWorkRow
import dev.usetroupe.android.feature.chat.work.agentText
import dev.usetroupe.android.feature.hosts.AddHostScreen
import dev.usetroupe.android.feature.hosts.BootLoadingScreen
import dev.usetroupe.android.feature.hosts.DevicePendingScreen
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.ComputersScreen
import dev.usetroupe.android.feature.hosts.HostPickerScreen
import dev.usetroupe.android.feature.hosts.NoComputersScreen
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.hosts.OfflineHostUiState
import dev.usetroupe.android.feature.hosts.OfflineWhy
import dev.usetroupe.android.feature.hosts.OfflineHostScreen
import dev.usetroupe.android.feature.hosts.PairedScreen
import dev.usetroupe.android.feature.hosts.PairingCodeScreen
import dev.usetroupe.android.feature.hosts.ReconnectStrip
import dev.usetroupe.android.feature.hosts.RemotePolicyOffScreen
import dev.usetroupe.android.feature.hosts.ResumingChatRow
import dev.usetroupe.android.feature.hosts.ScanQrEvent
import dev.usetroupe.android.feature.hosts.ScanQrScreen
import dev.usetroupe.android.feature.hosts.WelcomeScreen
import dev.usetroupe.android.feature.hosts.openAppSettings
import dev.usetroupe.android.feature.hosts.rememberCameraPermissionPrompt
import dev.usetroupe.android.feature.projects.files.FilesScreen
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeScreen
import dev.usetroupe.android.feature.projects.shell.ChatHeaderBar
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.feature.projects.shell.ChatRow
import dev.usetroupe.android.feature.projects.shell.ChatTopBar
import dev.usetroupe.android.feature.projects.shell.HomeScreen
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.SearchScreen
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellOverlays
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import dev.usetroupe.android.feature.projects.terminal.SnapshotsScreen
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionScreen
import dev.usetroupe.android.feature.projects.terminal.TerminalsScreen
import dev.usetroupe.android.ui.TerminalNav
import dev.usetroupe.android.ui.TerminalViewModel
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsScreen
import dev.usetroupe.android.ui.ChatNav
import dev.usetroupe.android.ui.FilesNav
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubNav
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.Gate
import dev.usetroupe.android.ui.HostCover
import dev.usetroupe.android.ui.HostsNav
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherNav
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.ui.NotificationsRoute
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.SettingsNav
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellNav
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.SubagentRows
import java.util.Locale
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import android.widget.Toast
import dev.usetroupe.android.ui.ReplyMediaLoader
import dev.usetroupe.android.ui.saveMedia
import dev.usetroupe.android.ui.shareMedia

/** The screen models the app shows; one of each per activity. */
class AppViewModels(
    val hosts: HostsViewModel,
    val shell: ShellViewModel,
    val chat: ChatViewModel,
    val launcher: LauncherViewModel,
    val settings: SettingsViewModel,
    val terminal: TerminalViewModel,
    val files: FilesViewModel,
    val github: GithubViewModel,
    val notifications: NotificationsViewModel,
)

/**
 * The single-activity navigation. The gate picks the root (sign in, no hosts, or the shell). The
 * shell is four tabs (Chats, Terminal, Files, GitHub), each with its own back stack ([TabStacks]);
 * a pushed screen (a chat, New chat, search, settings, the add-computer flow) covers the tab bar.
 * System and predictive back pop the tab on screen, a tab's root goes back to Chats, and back on
 * Home leaves the app. Sheets take back first because they register their handlers later in
 * composition. One sheet is open at a time: the shell's reducer keeps a single one.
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
    val outer: SnapshotStateList<Route> = rememberSaveable(saver = Route.StackSaver) { mutableStateListOf<Route>() }
    var tabs by rememberSaveable(stateSaver = TabStacks.Saver) { mutableStateOf(TabStacks.Initial) }
    var restored by rememberSaveable { mutableStateOf(false) }
    val gate by vms.hosts.gate.collectAsStateWithLifecycle()

    fun inShell() = vms.hosts.gate.value == Gate.Shell

    /** Edits the stack on screen: the tab's in the shell, the gate's otherwise. */
    fun edit(change: (List<Route>) -> List<Route>) {
        if (inShell()) tabs = tabs.edit(change = change) else BackStack.replace(outer, change(outer))
    }

    fun openChat(chatId: String) {
        tabs = tabs.openChat(chatId)
    }

    /** A new chat that got its id goes on as that chat; one that did not start gives way to its composer. */
    fun settleStarts() {
        val starts = vms.launcher.starts.value.mapValues { it.value.startedAs?.value }
        val top = tabs.stacks.getValue(Tab.Chats).lastOrNull()
        if (top is Route.Starting && top.startId !in starts) vms.launcher.keep(vms.chat.takeDraft())
        tabs = tabs.edit(Tab.Chats) { BackStack.settleStarts(it, starts) }
    }

    LaunchedEffect(gate) {
        val firstComputer = BackStack.firstComputer(outer, gate)
        BackStack.replace(outer, BackStack.forGate(outer, gate))
        // Signed out or every computer removed: the next sign-in starts on Home again.
        if (gate == Gate.SignIn || gate == Gate.NoHosts) tabs = TabStacks.Initial
        // The first computer (from sign-in or Your computers) lands on the connected screen.
        if (firstComputer) tabs = TabStacks.Paired
        // Cold start only: a saved stack (rotation, process death) already holds the chat.
        if (!restored && gate == Gate.Shell) {
            restored = true
            if (tabs == TabStacks.Initial && noticeTaps.pending.value == null) lastChat()?.let(::openChat)
        }
    }

    LaunchedEffect(gate) {
        if (gate != Gate.Shell) return@LaunchedEffect
        noticeTaps.pending.filterNotNull().collect { place ->
            restored = true
            val switches = !vms.hosts.isShown(place.hostId)
            if (vms.hosts.show(place.hostId)) {
                if (switches || place.chatId == null) tabs = TabStacks.Initial
                place.chatId?.let(::openChat)
            }
            noticeTaps.done(place)
        }
    }

    LaunchedEffect(Unit) {
        launch {
            vms.hosts.nav.collect { nav ->
                when (nav) {
                    HostsNav.AddHost -> edit { BackStack.push(it, Route.AddHost) }
                    HostsNav.ScanQr -> edit { BackStack.push(it, Route.ScanQr) }
                    HostsNav.PairingCode -> edit { BackStack.push(it, Route.PairingCode) }
                    HostsNav.Settings -> edit { BackStack.push(it, Route.Settings) }
                    HostsNav.Back -> edit(BackStack::pop)
                    // A new computer: every tab starts over on it.
                    HostsNav.BackToShell -> if (inShell()) tabs = TabStacks.Initial else edit(BackStack::toRoot)
                    // Every way to add a computer ends on the connected screen; every tab starts over on it.
                    HostsNav.Paired -> if (inShell()) tabs = TabStacks.Paired else edit(BackStack::paired)
                    HostsNav.AddAnother -> edit(BackStack::addAnother)
                    HostsNav.SwitchComputer -> vms.shell.onEvent(ShellEvent.OpenComputers)
                }
            }
        }
        launch { vms.hosts.clipboard.collect { copy(context, it) } }
        launch { vms.hosts.share.collect { share(context, it) } }
        launch {
            vms.shell.nav.collect { nav ->
                when (nav) {
                    is ShellNav.OpenChat -> {
                        val tappedFrom = tabs.current
                        vms.chat.showBeforePage(nav.chatId)
                        // A reader who picked another tab in between stays there.
                        if (tabs.current == tappedFrom) openChat(nav.chatId)
                    }
                    is ShellNav.NewChat -> {
                        if (nav.draft != null) vms.launcher.open(nav.projectId, nav.draft)
                        tabs = tabs.copy(current = Tab.Chats).edit(Tab.Chats) { BackStack.push(it, Route.Launcher(nav.projectId)) }
                    }
                    ShellNav.CloseChat -> tabs = tabs.edit(Tab.Chats, BackStack::toRoot)
                    ShellNav.ReloadChat -> vms.chat.reload()
                    ShellNav.AddHost -> edit { BackStack.push(it, Route.AddHost) }
                    ShellNav.OpenSettings -> edit { BackStack.push(it, Route.Settings) }
                    ShellNav.OpenComputers -> edit { BackStack.push(it, Route.Computers) }
                    ShellNav.OpenSearch -> tabs = tabs.copy(current = Tab.Chats).edit(Tab.Chats) { BackStack.push(it, Route.Search) }
                    is ShellNav.Copy -> copy(context, nav.text)
                    is ShellNav.OpenTerminal -> {
                        tabs = tabs.select(Tab.Terminal)
                        vms.terminal.openHere(nav.cwd)
                    }
                    ShellNav.OpenFiles -> tabs = tabs.select(Tab.Files)
                }
            }
        }
        launch {
            vms.chat.nav.collect { nav ->
                when (nav) {
                    is ChatNav.Copy -> copy(context, nav.text)
                    is ChatNav.OpenUrl -> onOpenUrl(nav.url)
                    is ChatNav.NewChat -> {
                        val project = vms.shell.state.value.project?.id
                        if (nav.draft != null) vms.launcher.open(project, nav.draft)
                        tabs = tabs.edit(Tab.Chats) { BackStack.push(it, Route.Launcher(project)) }
                    }
                    is ChatNav.Share -> share(context, nav.text)
                    ChatNav.CloseChat -> tabs = tabs.edit(Tab.Chats, BackStack::toRoot)
                    is ChatNav.OpenSubagent -> tabs = tabs.edit(Tab.Chats) { BackStack.push(it, Route.Subagent(nav.chatId, nav.toolCallId)) }
                    is ChatNav.OpenDiff ->
                        tabs = tabs.edit(Tab.Chats) { BackStack.openDiff(it, Route.Diff(nav.chatId, nav.path, nav.subagentId)) }
                    is ChatNav.OpenFile -> tabs = tabs.edit(Tab.Chats) { BackStack.push(it, Route.FileView(nav.path, nav.line)) }
                    is ChatNav.SaveMedia -> launch {
                        val saved = saveMedia(context, nav.item)
                        Toast.makeText(context, if (saved) "Saved to your device" else "Couldn't save this file", Toast.LENGTH_SHORT).show()
                    }
                    is ChatNav.ShareMedia -> launch {
                        if (!shareMedia(context, nav.item)) Toast.makeText(context, "Couldn't share this file", Toast.LENGTH_SHORT).show()
                    }
                    ChatNav.OpenGit -> tabs = tabs.copy(current = Tab.Files)
                    // The switched chat's new session replaces it on screen, so Back skips the old one.
                    is ChatNav.Continue -> tabs = tabs.edit(Tab.Chats) { BackStack.continueChat(it, nav.chatId) }
                }
            }
        }
        launch {
            vms.settings.nav.collect { nav ->
                when (nav) {
                    SettingsNav.Back -> edit(BackStack::pop)
                    // The gate moves to sign in; from the sign-in screen it already is there.
                    SettingsNav.SignedOut -> edit(BackStack::toRoot)
                    SettingsNav.Computers -> edit { BackStack.push(it, Route.Computers) }
                    SettingsNav.Notifications -> edit { BackStack.push(it, Route.Notifications) }
                    is SettingsNav.OpenUrl -> onOpenUrl(nav.url)
                }
            }
        }
        launch { vms.settings.clipboard.collect { copy(context, it) } }
        launch {
            vms.terminal.nav.collect { nav ->
                when (nav) {
                    is TerminalNav.OpenSession ->
                        tabs = tabs.edit(Tab.Terminal) { BackStack.push(it, Route.TerminalSession(nav.terminalId)) }
                    is TerminalNav.ReplaceSession ->
                        tabs = tabs.edit(Tab.Terminal) { it.dropLastWhile { r -> r is Route.TerminalSession } + Route.TerminalSession(nav.terminalId) }
                    TerminalNav.Back -> tabs = tabs.edit(Tab.Terminal, BackStack::pop)
                    TerminalNav.OpenSnapshots -> tabs = tabs.edit(Tab.Terminal) { BackStack.push(it, Route.TerminalSnapshots) }
                    TerminalNav.OpenProjects -> vms.shell.onEvent(ShellEvent.OpenProjects)
                    is TerminalNav.Copy -> copy(context, nav.text)
                    is TerminalNav.NewChat -> {
                        vms.launcher.open(nav.projectId, nav.draft)
                        tabs = tabs.copy(current = Tab.Chats).edit(Tab.Chats) { BackStack.push(it, Route.Launcher(nav.projectId)) }
                    }
                }
            }
        }
        launch {
            vms.files.nav.collect { nav ->
                fun push(route: Route) {
                    tabs = tabs.copy(current = Tab.Files).edit(Tab.Files) { BackStack.push(it, route) }
                }
                when (nav) {
                    is FilesNav.OpenFile -> push(Route.FileView(nav.path, nav.line))
                    FilesNav.OpenSearch -> push(Route.FileSearch)
                    FilesNav.OpenHistory -> push(Route.GitHistory)
                    is FilesNav.OpenChange -> push(Route.GitDiff(nav.path, nav.staged))
                    is FilesNav.OpenCommit -> push(Route.Commit(nav.hash))
                    is FilesNav.OpenCommitDiff -> push(Route.CommitDiff(nav.hash, nav.path))
                    FilesNav.OpenProjects -> vms.shell.onEvent(ShellEvent.OpenProjects)
                    FilesNav.Back -> tabs = tabs.edit(Tab.Files, BackStack::pop)
                    is FilesNav.Mention -> {
                        vms.launcher.mention(nav.projectId, nav.file)
                        tabs = tabs.copy(current = Tab.Chats).edit(Tab.Chats) { BackStack.push(it, Route.Launcher(nav.projectId)) }
                    }
                    is FilesNav.Copy -> copy(context, nav.text)
                    is FilesNav.OpenUrl -> onOpenUrl(nav.url)
                }
            }
        }
        launch {
            vms.github.nav.collect { nav ->
                fun push(route: Route) {
                    tabs = tabs.copy(current = Tab.GitHub).edit(Tab.GitHub) { BackStack.push(it, route) }
                }
                when (nav) {
                    is GithubNav.OpenItem -> push(Route.GithubItem(nav.kind.wire, nav.number))
                    is GithubNav.OpenChecks -> push(Route.GithubChecks(nav.number))
                    GithubNav.OpenProjects -> vms.shell.onEvent(ShellEvent.OpenProjects)
                    GithubNav.Back -> tabs = tabs.edit(Tab.GitHub, BackStack::pop)
                    is GithubNav.Copy -> copy(context, nav.text)
                    is GithubNav.OpenUrl -> onOpenUrl(nav.url)
                    is GithubNav.HandOff -> {
                        vms.launcher.open(nav.projectId, nav.draft)
                        tabs = tabs.copy(current = Tab.Chats).edit(Tab.Chats) { BackStack.push(it, Route.Launcher(nav.projectId)) }
                    }
                }
            }
        }
        launch {
            vms.launcher.nav.collect { nav ->
                when (nav) {
                    LauncherNav.Close -> if (tabs.visible.lastOrNull() is Route.Launcher) edit(BackStack::pop) else onExit()
                    is LauncherNav.Starting -> {
                        // The chat's state is ready before its page is, so the page's first frame has the message.
                        val sentFrom = tabs
                        vms.shell.setChatOnScreen(nav.startId)
                        vms.chat.showStart(nav.startId)
                        // A reader who went elsewhere in between stays there; the start goes on.
                        if (tabs == sentFrom) tabs = tabs.edit(Tab.Chats) { BackStack.openStart(it, nav.startId) }
                        settleStarts()
                    }
                    is LauncherNav.OpenChat -> openChat(nav.chatId)
                }
            }
        }
        launch { vms.launcher.starts.collect { settleStarts() } }
    }

    // Until the gate's effect has filled the stack, the first frame is blank, as it always was:
    // the shell composes a frame later instead of inside the cold start's first frame.
    val visible: List<Route> = when {
        outer.isEmpty() -> outer
        gate == Gate.Shell -> tabs.visible
        else -> outer
    }

    // The chat on screen follows the top of the stack; a subagent or diff keeps its chat open.
    val top = visible.lastOrNull()
    LaunchedEffect(top) {
        val chatId = top?.chatOnScreen
        onShowing(chatId)
        if (top?.inWorkspace == true || chatId != null) {
            vms.chat.show(chatId)
            vms.shell.setChatOnScreen(chatId)
        }
    }
    val pop = { edit(BackStack::pop) }

    if (visible.isEmpty()) {
        Blank()
        return
    }
    val onShell: (ShellEvent) -> Unit = { event ->
        if (event is ShellEvent.SelectHost) vms.hosts.onPicker(HostPickerEvent.SelectHost(event.hostId))
        vms.shell.onEvent(event)
    }
    val selectTab: (Tab) -> Unit = { tab -> tabs = tabs.select(tab) }
    // A tab's root other than Home: back goes to Chats. NavDisplay owns back above a root.
    BackHandler(enabled = gate == Gate.Shell && tabs.current != Tab.Chats && tabs.visible.size == 1) {
        tabs = tabs.copy(current = Tab.Chats)
    }
    Box(Modifier.fillMaxSize()) {
        val motion = rememberNavMotion()
        NavDisplay(
            backStack = visible,
            entryDecorators = rememberScreenDecorators(),
            transitionSpec = motion.change,
            popTransitionSpec = motion.change,
            predictivePopTransitionSpec = motion.swipeBack,
            onBack = {
                motion.onBack()
                if (gate == Gate.Shell) {
                    tabs.back()?.let { tabs = it } ?: onExit()
                } else if (outer.size > 1) {
                    outer.removeAt(outer.lastIndex)
                } else {
                    onExit()
                }
            },
            entryProvider = { route ->
                routeEntry(route) {
                    when (route) {
                        Route.Loading -> BootLoadingScreen()
                        Route.SignIn -> {
                            val state by vms.hosts.signInState.collectAsStateWithLifecycle()
                            WelcomeScreen(state, vms.hosts::onSignIn)
                        }
                        Route.NoHosts -> {
                            val state by vms.hosts.noComputers.collectAsStateWithLifecycle()
                            NoComputersScreen(state, vms.hosts::onNoComputers)
                        }
                        is Route.TabRoot -> TabRootPane(vms, route.tab, onShell, selectTab)
                        is Route.Chat, is Route.Starting -> ChatRoute(vms, onShell, onBack = pop)
                        is Route.Launcher -> LauncherPane(vms.launcher, route.projectId)
                        Route.Search -> {
                            val shell by vms.shell.state.collectAsStateWithLifecycle()
                            SearchScreen(shell, onShell, onBack = pop)
                        }
                        Route.AddHost -> {
                            val state by vms.hosts.addHost.collectAsStateWithLifecycle()
                            val entry by vms.hosts.code.collectAsStateWithLifecycle()
                            AddHostScreen(state, entry, vms.hosts::onAddHost, vms.hosts::onPairingCode)
                        }
                        Route.Paired -> {
                            val state by vms.hosts.paired.collectAsStateWithLifecycle()
                            // The link needs the user (pairing, policy, refusal): the shell's cover says what to do.
                            when (val s = state) {
                                null -> LaunchedEffect(Unit) { edit(BackStack::toRoot) }
                                else -> PairedScreen(s, vms.hosts::onPaired)
                            }
                        }
                        Route.PairingCode -> {
                            val state by vms.hosts.code.collectAsStateWithLifecycle()
                            PairingCodeScreen(state, vms.hosts::onPairingCode)
                        }
                        Route.ScanQr -> ScanRoute(vms.hosts, scanPreview)
                        Route.Settings -> {
                            val state by vms.settings.state.collectAsStateWithLifecycle()
                            SettingsScreen(state, vms.settings::onEvent)
                            DictationLanguageSetting(state.choosingDictationLanguage, onDismiss = { vms.settings.onEvent(SettingsEvent.CloseDictationLanguage) })
                        }
                        Route.Computers -> {
                            val state by vms.hosts.picker.collectAsStateWithLifecycle()
                            ComputersScreen(state, onBack = pop) { vms.hosts.onPicker(it) }
                        }
                        Route.Notifications -> NotificationsRoute(vms.notifications, onBack = pop)
                        is Route.Subagent -> SubagentPane(vms.chat, route, onBack = pop)
                        is Route.TerminalSession -> TerminalSessionPane(vms.terminal, route.terminalId)
                        Route.TerminalSnapshots -> {
                            val state by vms.terminal.snapshots.collectAsStateWithLifecycle()
                            SnapshotsScreen(state, vms.terminal::onSnapshots)
                        }
                        is Route.Diff -> DiffPane(vms.chat, route) { event ->
                            when (event) {
                                FileDiffEvent.Back -> pop()
                                is FileDiffEvent.Open -> {
                                    vms.chat.markSeen(event.path)
                                    edit { BackStack.openDiff(it, route.copy(path = event.path)) }
                                }
                            }
                        }
                        is Route.FileView -> FileViewPane(vms.files, route)
                        Route.FileSearch -> {
                            val state by vms.files.search.collectAsStateWithLifecycle()
                            FileSearchScreen(state, vms.files::onSearch)
                        }
                        Route.GitHistory -> {
                            LaunchedEffect(Unit) { vms.files.loadHistory() }
                            val state by vms.files.history.collectAsStateWithLifecycle()
                            HistoryScreen(state, vms.files::onHistory)
                        }
                        is Route.Commit -> CommitPane(vms.files, route.hash)
                        is Route.GitDiff -> GitDiffPane(vms.files, route) { event ->
                            when (event) {
                                FileDiffEvent.Back -> pop()
                                is FileDiffEvent.Open -> edit { BackStack.replaceTop(it, route.copy(path = event.path)) }
                            }
                        }
                        is Route.CommitDiff -> CommitDiffPane(vms.files, route) { event ->
                            when (event) {
                                FileDiffEvent.Back -> pop()
                                is FileDiffEvent.Open -> edit { BackStack.replaceTop(it, route.copy(path = event.path)) }
                            }
                        }
                        is Route.GithubItem -> GithubItemPane(vms.github, route)
                        is Route.GithubChecks -> GithubChecksPane(vms.github, route.number)
                    }
                }
            },
        )
        if (gate == Gate.Shell) {
            // An open chat shows its own offline state (v2 `I6`) under its header, so the cover skips it.
            ShellCover(vms, covering = top?.inWorkspace == true, chatOnTop = top is Route.Chat || top is Route.Starting)
            val shell by vms.shell.state.collectAsStateWithLifecycle()
            ShellOverlays(state = shell, onEvent = onShell)
        }
    }
}

/**
 * A computer that cannot serve this phone (offline, pending approval, remote access off) covers
 * the shell's screens, but not the sheets and toasts above them.
 */
@Composable
private fun ShellCover(vms: AppViewModels, covering: Boolean, chatOnTop: Boolean) {
    val cover by vms.hosts.cover.collectAsStateWithLifecycle()
    if (!covering) return
    when (val c = cover) {
        HostCover.None -> Unit
        is HostCover.Pending -> DevicePendingScreen(c.state, vms.hosts::onPending)
        is HostCover.PolicyOff -> RemotePolicyOffScreen(c.state, vms.hosts::onPolicyOff)
        is HostCover.Offline -> if (!chatOnTop || c.chatOffline() == null) OfflineHostScreen(c.state, vms.hosts::onOffline)
    }
    // Switch computer on a cover: the picker over it, since the cover hides the shell's sheet.
    val coverPicker by vms.hosts.coverPicker.collectAsStateWithLifecycle()
    if (cover != HostCover.None && coverPicker) {
        val picker by vms.hosts.picker.collectAsStateWithLifecycle()
        HostPickerScreen(picker, overlay = true) { vms.hosts.onPicker(it) }
    }
}

/** The 10 to 30 s reconnect strip (`ReconnectEscalation`): under Home's chip and a chat's top bar. */
@Composable
private fun LinkStrip(vms: AppViewModels) {
    val strip by vms.hosts.strip.collectAsStateWithLifecycle()
    ReconnectStrip(strip, vms.hosts::onStrip, Modifier.padding(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 8.dp))
}

/** A tab's first screen with the tab bar: Home on Chats, the coming-soon screen on the others. */
@Composable
private fun TabRootPane(
    vms: AppViewModels,
    tab: Tab,
    onShell: (ShellEvent) -> Unit,
    onSelectTab: (Tab) -> Unit,
) {
    val shell by vms.shell.state.collectAsStateWithLifecycle()
    val tabBar = @Composable { TroupeTabBar(current = tab, attentionCount = shell.attentionCount, onSelect = onSelectTab) }
    when (tab) {
        Tab.Chats -> HomeRoute(vms, shell, onShell, tabBar)
        Tab.Terminal -> {
            val state by vms.terminal.list.collectAsStateWithLifecycle()
            TerminalsScreen(state, vms.terminal::onList, tabBar)
        }
        Tab.Files -> {
            LaunchedEffect(Unit) { vms.files.open() }
            val files by vms.files.state.collectAsStateWithLifecycle()
            FilesScreen(state = files, project = shell.project, onEvent = vms.files::onEvent, tabBar = tabBar)
        }
        Tab.GitHub -> GithubTabPane(vms.github, shell, tabBar)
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
        Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background))
    } else {
        TerminalSessionScreen(session, vm::onSession)
    }
}

/**
 * Home, with the shared composer on the new-chat launcher's state: the draft, agent and project are
 * the launcher's, so New chat opens on them, and Send starts the chat (never an empty chat first).
 * The composer collects that state in its own slot, so typing does not recompose the chat list.
 * Relative times are read again each time Home shows.
 */
@Composable
private fun HomeRoute(vms: AppViewModels, shell: ShellUiState, onShell: (ShellEvent) -> Unit, tabBar: @Composable () -> Unit) {
    val target = shell.composerTarget
    LaunchedEffect(target.projectId) { vms.launcher.open(target.projectId) }
    LaunchedEffect(Unit) { vms.shell.tick() }
    val menuOpen by remember(vms) { vms.launcher.state.map { it.menu != null }.distinctUntilChanged() }.collectAsStateWithLifecycle(false)
    val settings by vms.settings.state.collectAsStateWithLifecycle()
    val onLauncher: (LauncherEvent) -> Unit = { event ->
        vms.launcher.onEvent(event)
        // Home's filter chips say where a new chat goes, so a project picked from `@` moves them too.
        if (event is LauncherEvent.PickProject) {
            onShell(ShellEvent.SetFilter(event.projectId?.let(ChatFilter::Project) ?: ChatFilter.Quick))
        }
    }
    Box(Modifier.fillMaxSize()) {
        HomeScreen(
            state = shell,
            onEvent = onShell,
            composer = { modifier ->
                val launcher by vms.launcher.state.collectAsStateWithLifecycle()
                HomeComposer(launcher, onLauncher, placeholder = target.placeholder, modifier = modifier)
            },
            accountInitials = initials(settings.connectLogin),
            tabBar = tabBar,
            banner = { LinkStrip(vms) },
            composerMenuOpen = menuOpen,
        )
        HomeSheets(vms.launcher, onLauncher)
    }
}

/** The composer's sheets, over the whole of Home and its tab bar. */
@Composable
private fun HomeSheets(launcher: LauncherViewModel, onEvent: (LauncherEvent) -> Unit) {
    val state by launcher.state.collectAsStateWithLifecycle()
    LauncherOverlays(state, onEvent)
}

/** The signed-in login's first two letters for the avatar; none when this phone only pairs. */
internal fun initials(login: String?): String? =
    login?.filter { it.isLetterOrDigit() }?.take(2)?.uppercase(Locale.ROOT)?.ifEmpty { null }

/** A chat full screen: its top bar (back, title, `logo · project · branch · status`, ⋮) over the chat. */
@Composable
private fun ChatRoute(vms: AppViewModels, onShell: (ShellEvent) -> Unit, onBack: () -> Unit) {
    val shell by vms.shell.state.collectAsStateWithLifecycle()
    val status by vms.chat.status.collectAsStateWithLifecycle()
    val branch by vms.chat.branch.collectAsStateWithLifecycle()
    val cover by vms.hosts.cover.collectAsStateWithLifecycle()
    // The transcript's actions sheet draws over the top bar too.
    TranscriptOverlayBox {
        Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background).statusBarsPadding()) {
            ChatTopBar(state = shell, onBack = onBack, onEvent = onShell, status = status, branch = branch)
            LinkStrip(vms)
            Box(Modifier.weight(1f).fillMaxWidth()) {
                val offline = cover.chatOffline()
                if (offline != null) {
                    OfflineChatPane(vms.chat, offline.hostName) { vms.hosts.onOffline(OfflineHostEvent.Retry) }
                } else {
                    ChatPane(vms.chat)
                }
            }
        }
    }
}

/** An unreachable computer the open chat explains itself (v2 `I6`); pairing and refusals keep the cover. */
private fun HostCover.chatOffline(): OfflineHostUiState? =
    (this as? HostCover.Offline)?.state?.takeIf { it.why is OfflineWhy.Offline || it.why is OfflineWhy.CantReach }

/** The chat's computer is offline (v2 `I6`): the empty state with Try again over a composer that cannot send. */
@Composable
private fun OfflineChatPane(chat: ChatViewModel, hostName: String, onRetry: () -> Unit) {
    val composer by chat.composer.collectAsStateWithLifecycle()
    Column(Modifier.fillMaxSize()) {
        ChatOfflineState(hostName, onRetry, Modifier.weight(1f))
        ChatComposer(composer.copy(enabled = false, disabledPlaceholder = OFFLINE_PLACEHOLDER), onEvent = {})
    }
}

/**
 * Narration between a turn's steps, drawn with the transcript's reply renderer
 * (`ChatMessage showHeader={false}`). Local paths stay plain: this client has no editor.
 */
private val MarkdownNarration: NarrationContent = { message, isLast ->
    AgentProse(
        markdown = agentText(message),
        streaming = message.streaming && isLast,
        filePathLinks = false,
        cardId = message.cardId,
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
    )
}

/** A subagent in the Work sheet is Home's chat row (U02 `ChatRow`). */
private val SubagentChatRow: SubagentRowContent = { row, onOpen, onLongPress ->
    ChatRow(SubagentRows.row(row), onClick = onOpen, onLongClick = onLongPress)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ChatPane(chat: ChatViewModel) {
    val banner by chat.banner.collectAsStateWithLifecycle()
    val transcript by chat.transcript.collectAsStateWithLifecycle()
    val composer by chat.composer.collectAsStateWithLifecycle()
    val work by chat.work.collectAsStateWithLifecycle()
    val cards by chat.cards.collectAsStateWithLifecycle()
    // The strip steps aside while the keyboard is up or the link is reconnecting (`ChatStatusChips.tsx`).
    // The reconnect strip above the pane says why; nothing is drawn over the transcript.
    val stripHidden = WindowInsets.isImeVisible || banner.transport != null
    Column(Modifier.fillMaxSize()) {
        if (banner.resuming) ResumingChatRow()
        Box(Modifier.fillMaxWidth().weight(1f)) {
            ChatWorkScreen(
                state = work.copy(stripHidden = stripHidden),
                onEvent = chat::onWork,
                subagentRow = SubagentChatRow,
            ) { strip ->
                // The composer lifts itself over the keyboard (it reads the raw IME inset), so the
                // transcript must not pad for it again. The live strip sits right above it.
                CompositionLocalProvider(LocalLinkPreviews provides chat.linkPreviews, LocalCardHooks provides cards) {
                ChatTranscriptScreen(
                    state = transcript,
                    onEvent = chat::onTranscript,
                    modifier = Modifier.consumeWindowInsets(WindowInsets.ime),
                    agentWork = { row -> TranscriptWorkRow(row, narration = MarkdownNarration) },
                    composer = { ChatComposer(composer.copy(reconnecting = banner.transport != null), chat::onComposer, dock = strip) },
                )
                }
            }
        }
    }
    ComposerOverlays(composer, chat::onComposer)
}

/**
 * A subagent as a chat of its own (mockup `d-subagent-detail`): the main chat's screen over the
 * subagent's part of the chat. Only three things differ: the subtitle reads "Subagent of <parent>"
 * after the logo of the agent that runs it, its prompt reads "From <parent agent>", and the strip's
 * Parent segment goes back. No composer: only the parent agent sends to a subagent, so a read-only
 * bar with Stop stands in for it. Back lands on the parent's Work sheet, still open on Subagents.
 */
@Composable
private fun SubagentPane(chat: ChatViewModel, route: Route.Subagent, onBack: () -> Unit) {
    val flow = remember(route.toolCallId) { chat.subagent(route.toolCallId) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val cards by chat.cards.collectAsStateWithLifecycle()
    val back by rememberUpdatedState(onBack)
    // Only the parent agent writes to a subagent, so a card's message goes to the parent chat, and the reader follows it.
    val subagentCards = remember(cards, route.toolCallId) {
        cards?.let { parent ->
            CardHooks(
                parent.store,
                chat = "${parent.chat}/${route.toolCallId}",
                onSend = {
                    parent.onSend(it)
                    back()
                },
                // The parent chat has the tools too.
                onReads = parent.onReads,
                onCall = parent.onCall,
            )
        }
    }
    var confirmStop by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            ChatHeaderBar(
                title = state?.title ?: "Subagent",
                place = state?.let { "Subagent of ${it.parentTitle}" }.orEmpty(),
                agentName = null,
                agentLogo = state?.agentLogo,
                status = if (state?.running == true) ChatHeaderStatus.Working else null,
                onBack = onBack,
            )
            val s = state ?: return@Column
            Box(Modifier.weight(1f).fillMaxWidth()) {
                ChatWorkScreen(
                    state = s.work,
                    onEvent = { event -> if (event == WorkEvent.OpenParent) onBack() else chat.onWork(event, route.toolCallId) },
                    subagentRow = SubagentChatRow,
                ) { strip ->
                    CompositionLocalProvider(LocalLinkPreviews provides chat.linkPreviews, LocalCardHooks provides subagentCards) {
                    ChatTranscriptScreen(
                        state = s.transcript,
                        onEvent = chat::onTranscript,
                        agentWork = { row -> TranscriptWorkRow(row, narration = MarkdownNarration) },
                        composer = {
                            Column(Modifier.fillMaxWidth().navigationBarsPadding()) {
                                Box(Modifier.padding(start = 12.dp, end = 12.dp, top = 8.dp)) { strip() }
                                if (s.running) {
                                    SubagentReadOnlyBar(s.agentName, canStop = s.canStop, stopping = s.stopping, onStop = { confirmStop = true })
                                }
                            }
                        },
                    )
                    }
                }
            }
        }
        TroupePhoneModal(
            visible = confirmStop,
            onDismissRequest = { confirmStop = false },
            title = "Stop agent?",
            message = "Its work so far is kept.",
            confirmLabel = "Stop",
            destructive = true,
            onConfirm = {
                confirmStop = false
                chat.onWork(WorkEvent.StopSubagent(route.toolCallId), route.toolCallId)
            },
        )
    }
}

@Composable
private fun DiffPane(chat: ChatViewModel, route: Route.Diff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { chat.diff(route.path, route.subagentId) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}

/** The GitHub tab root; the setup card checks the login again every 15 s while it shows. */
@Composable
private fun GithubTabPane(github: GithubViewModel, shell: ShellUiState, tabBar: @Composable () -> Unit) {
    LaunchedEffect(Unit) { github.open() }
    val state by github.state.collectAsStateWithLifecycle()
    val setup = state.body is GithubHomeBody.Setup
    LaunchedEffect(setup) {
        while (setup) {
            delay(GITHUB_SETUP_POLL_MS)
            github.poll()
        }
    }
    GithubHomeScreen(state = state, project = shell.project, onEvent = github::onEvent, tabBar = tabBar)
}

private const val GITHUB_SETUP_POLL_MS = 15_000L

@Composable
private fun GithubItemPane(github: GithubViewModel, route: Route.GithubItem) {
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

/** A file of the Files tab in the viewer and editor; back while editing asks the editor first. */
@Composable
private fun FileViewPane(files: FilesViewModel, route: Route.FileView) {
    val flow = remember(route) { files.file(route.path, route.line) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val s = state
    if (s == null) {
        Blank()
        return
    }
    FileViewScreen(s, { files.onFile(route.path, it) })
}

@Composable
private fun CommitPane(files: FilesViewModel, hash: String) {
    val flow = remember(hash) { files.commit(hash) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val s = state
    if (s == null) {
        Blank()
        return
    }
    CommitScreen(s, { files.onCommit(hash, it) })
}

@Composable
private fun GitDiffPane(files: FilesViewModel, route: Route.GitDiff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { files.gitDiff(route.path, route.staged) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}

@Composable
private fun CommitDiffPane(files: FilesViewModel, route: Route.CommitDiff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { files.commitDiff(route.hash, route.path) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}

@Composable
private fun LauncherPane(launcher: LauncherViewModel, projectId: String?) {
    LaunchedEffect(projectId) { launcher.open(projectId) }
    val state by launcher.state.collectAsStateWithLifecycle()
    NewChatLauncherScreen(state, launcher::onEvent)
}

@Composable
private fun ScanRoute(hosts: HostsViewModel, preview: (@Composable (Modifier, Boolean, (String) -> Unit) -> Unit)?) {
    val context = LocalContext.current
    val state by hosts.scan.collectAsStateWithLifecycle()
    val prompt = rememberCameraPermissionPrompt { granted ->
        hosts.onScan(if (granted) ScanQrEvent.PermissionGranted else ScanQrEvent.PermissionDenied)
    }
    LaunchedEffect(Unit) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            hosts.onScan(ScanQrEvent.PermissionGranted)
        }
    }
    val onEvent: (ScanQrEvent) -> Unit = { event ->
        hosts.onScan(event)
        when (event) {
            ScanQrEvent.RequestPermission -> prompt()
            ScanQrEvent.OpenSettings -> openAppSettings(context)
            else -> Unit
        }
    }
    if (preview != null) ScanQrScreen(state, onEvent, preview = preview) else ScanQrScreen(state, onEvent)
}

@Composable
private fun Blank() {
    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background))
}

private fun share(context: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

private fun copy(context: Context, text: String) {
    val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return
    clipboard.setPrimaryClip(ClipData.newPlainText("Troupe", text))
}

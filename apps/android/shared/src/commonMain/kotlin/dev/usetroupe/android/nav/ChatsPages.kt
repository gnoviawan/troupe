package dev.usetroupe.android.nav

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import dev.usetroupe.android.feature.chat.composer.HomeComposer
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherOverlays
import dev.usetroupe.android.feature.chat.composer.closesComposer
import dev.usetroupe.android.feature.chat.composer.rememberComposerOpening
import dev.usetroupe.android.feature.chat.work.FileDiffEvent
import dev.usetroupe.android.feature.projects.files.FilesSegment
import dev.usetroupe.android.feature.projects.shell.HomeScreen
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.SearchScreen
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.scope
import dev.usetroupe.android.platform.SaveResult
import dev.usetroupe.android.ui.ChatNav
import dev.usetroupe.android.ui.LauncherNav
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.ShellNav
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The Chats tab's pages over Home: a chat and what sits on it, and search. */
sealed interface ChatsRoute : Route {
    /**
     * One chat. [screen] is the [screenKey] of the screen this chat took over (a new chat that got
     * its id, a chat that switched agents): it stays the same screen, so nothing on it starts again.
     */
    data class Chat(val chatId: String, val screen: String? = null) : ChatsRoute {
        override val inWorkspace: Boolean get() = true
        override val chatOnScreen: String get() = chatId
        override val screenKey: String get() = screen ?: toString()
    }

    /** A new chat from Send until the host has created it, under its `ChatStart` id. */
    data class Starting(val startId: String) : ChatsRoute {
        override val inWorkspace: Boolean get() = true
        override val chatOnScreen: String get() = startId
        override val screenKey: String get() = startId
    }

    /** Search every chat on the computer. */
    data object Search : ChatsRoute {
        override val inWorkspace: Boolean get() = true
    }

    /** A subagent of [chatId], drawn as a chat of its own; [toolCallId] is its dispatch card. */
    data class Subagent(val chatId: String, val toolCallId: String) : ChatsRoute {
        override val chatOnScreen: String get() = chatId
    }

    /** One changed file of [chatId] full screen; [subagentId] scopes the file list to a subagent's. */
    data class Diff(val chatId: String, val path: String, val subagentId: String? = null) : ChatsRoute {
        override val chatOnScreen: String get() = chatId
    }
}

internal val chatsScreens = listOf(
    screen<ChatsRoute.Chat>("chat", { chat -> chat.chatId.takeIf { chat.screen == null } }) { id -> id.ifEmpty { null }?.let { ChatsRoute.Chat(it) } },
    screen<ChatsRoute.Chat>("chat-on", { chat -> chat.screen?.let { parts(chat.chatId, it) } }) { saved ->
        split(saved, 2)?.let { (chat, screen) -> ChatsRoute.Chat(chat, screen) }
    },
    screen<ChatsRoute.Starting>("starting", { it.startId }) { id -> id.ifEmpty { null }?.let { ChatsRoute.Starting(it) } },
    screen("search", ChatsRoute.Search),
    screen<ChatsRoute.Subagent>("subagent", { parts(it.chatId, it.toolCallId) }) { saved ->
        split(saved, 2)?.let { (chat, call) -> ChatsRoute.Subagent(chat, call) }
    },
    screen<ChatsRoute.Diff>("diff", { parts(it.chatId, it.path, it.subagentId.orEmpty()) }) { saved ->
        split(saved, 3)?.let { (chat, path, sub) -> ChatsRoute.Diff(chat, path, sub.ifEmpty { null }) }
    },
)

@Composable
internal fun ChatsPage(app: NavScope, route: ChatsRoute) {
    when (route) {
        is ChatsRoute.Chat, is ChatsRoute.Starting -> ChatScreenPane(app)
        ChatsRoute.Search -> {
            val search by app.vms.shell.search.collectAsStateWithLifecycle()
            SearchScreen(search, app.onShell, onBack = app.nav::pop)
        }
        is ChatsRoute.Subagent -> SubagentPane(app.vms.chat, route, onBack = app.nav::pop)
        is ChatsRoute.Diff -> DiffPane(app.vms.chat, route) { event ->
            when (event) {
                FileDiffEvent.Back -> app.nav.pop()
                is FileDiffEvent.Open -> {
                    app.vms.chat.markSeen(event.path)
                    app.nav.edit { BackStack.openDiff(it, route.copy(path = event.path)) }
                }
            }
        }
    }
}

internal fun CoroutineScope.collectChats(app: NavScope) {
    launch { app.vms.shell.place.collect(app.nav::startProject) }
    launch { app.vms.shell.nav.collect { onShellNav(app, it) } }
    launch { app.vms.chat.nav.collect { onChatNav(app, it) } }
    launch { app.vms.launcher.nav.collect { onLauncherNav(app, it) } }
    launch { app.vms.launcher.starts.collect { settleStarts(app) } }
}

private suspend fun onShellNav(app: NavScope, nav: ShellNav) {
    // Before the page it opens, or the project it came with would close that page again.
    app.nav.startProject(app.vms.shell.place.value)
    when (nav) {
        is ShellNav.OpenChat -> {
            val tappedFrom = app.nav.tabs.current
            app.vms.chat.showBeforePage(nav.chatId)
            // A reader who picked another tab in between stays there.
            if (app.nav.tabs.current == tappedFrom) app.nav.openChat(nav.chatId)
        }
        is ShellNav.NewChat -> app.startChat(nav.projectId) { open(it, nav.draft) }
        ShellNav.CloseChat -> app.nav.editTab(Tab.Chats, BackStack::toRoot)
        ShellNav.ReloadChat -> app.vms.chat.reload()
        ShellNav.AddHost -> app.nav.push(HostsRoute.AddHost)
        ShellNav.OpenSettings -> app.nav.push(SettingsRoute.Settings)
        ShellNav.OpenComputers -> app.nav.push(HostsRoute.Computers)
        ShellNav.OpenSearch -> app.nav.openOn(Tab.Chats, ChatsRoute.Search)
        is ShellNav.Copy -> app.copy(nav.text)
        is ShellNav.OpenTerminal -> {
            app.nav.selectTab(Tab.Terminal)
            app.vms.terminal.openHere(nav.cwd)
        }
        ShellNav.OpenFiles -> openFiles(app, FilesSegment.Files)
        ShellNav.OpenChanges -> openFiles(app, FilesSegment.Changes)
    }
}

private fun openFiles(app: NavScope, segment: FilesSegment) {
    app.vms.files.show(segment)
    app.nav.showRoot(Tab.Files)
}

private suspend fun CoroutineScope.onChatNav(app: NavScope, nav: ChatNav) {
    when (nav) {
        is ChatNav.Copy -> app.copy(nav.text)
        is ChatNav.OpenUrl -> app.openUrl(nav.url)
        is ChatNav.Say -> app.phone.say(nav.line)
        is ChatNav.NewChat -> {
            // Where this chat runs, which is not always the project the rest of the app is in.
            val shell = app.vms.shell.state.value
            val chat = shell.chatOnScreen?.let(shell::chat)
            app.startChat(if (chat == null) shell.composerTarget.projectId else chat.projectId) { handOff(it, nav.draft) }
        }
        is ChatNav.Share -> app.share(nav.text)
        ChatNav.CloseChat -> app.nav.editTab(Tab.Chats, BackStack::toRoot)
        is ChatNav.OpenSubagent -> app.nav.pushOn(Tab.Chats, ChatsRoute.Subagent(nav.chatId, nav.toolCallId))
        is ChatNav.OpenDiff -> app.nav.editTab(Tab.Chats) { BackStack.openDiff(it, ChatsRoute.Diff(nav.chatId, nav.path, nav.subagentId)) }
        is ChatNav.OpenFile -> app.nav.pushOn(Tab.Chats, FilesRoute.FileView(nav.path, nav.line))
        is ChatNav.SaveMedia -> launch {
            app.phone.say(
                when (app.phone.save(nav.item, app.vms.chat.mediaLoader)) {
                    SaveResult.Saved -> "Saved to your device"
                    SaveResult.Failed -> "Couldn't save this file"
                    SaveResult.NotAllowed -> "Troupe may not add to your photos. Turn it on in the settings of this phone."
                },
            )
        }
        is ChatNav.ShareMedia -> launch {
            if (!app.phone.share(nav.item, app.vms.chat.mediaLoader)) app.phone.say("Couldn't share this file")
        }
        ChatNav.OpenGit -> app.vms.shell.openGit()
        ChatNav.Agents -> app.nav.push(SettingsRoute.Agents)
        ChatNav.Accounts -> app.nav.push(SettingsRoute.Accounts)
        // The switched chat's new session replaces it on screen, so Back skips the old one.
        is ChatNav.Continue -> app.nav.editTab(Tab.Chats) { BackStack.continueChat(it, nav.chatId) }
    }
}

private suspend fun onLauncherNav(app: NavScope, nav: LauncherNav) {
    when (nav) {
        is LauncherNav.Starting -> {
            // The chat's state is ready before its page is, so the page's first frame has the message.
            val sentFrom = app.nav.tabs
            app.vms.shell.setChatOnScreen(nav.startId)
            app.vms.chat.showStart(nav.startId)
            // A reader who went elsewhere in between stays there; the start goes on.
            if (app.nav.tabs == sentFrom) app.nav.editTab(Tab.Chats) { BackStack.openStart(it, nav.startId) }
            settleStarts(app)
        }
        LauncherNav.Agents -> app.nav.push(SettingsRoute.Agents)
        LauncherNav.Accounts -> app.nav.push(SettingsRoute.Accounts)
        is LauncherNav.Say -> app.phone.say(nav.line)
    }
}

/** A new chat that got its id goes on as that chat; one that did not start gives way to Home. */
private fun settleStarts(app: NavScope) = app.nav.settleStarts(app.vms.launcher.starts.value.mapValues { it.value.startedAs?.value })

/**
 * Home, with the shared composer on the new-chat launcher's state: the draft, agent and project are
 * the launcher's, and Send starts the chat (never an empty chat first). Everything that starts a
 * chat elsewhere in the app comes here with the composer open ([NavScope.startChat]).
 * The composer collects that state in its own slot, so typing does not recompose the chat list. The
 * list is collected here and nowhere else: the computer says what each chat does only meanwhile.
 */
@Composable
internal fun HomeTab(app: NavScope, shell: ShellUiState, tabBar: @Composable () -> Unit) {
    val target = shell.composerTarget
    val project by rememberUpdatedState(target.projectId)
    LaunchedEffect(app) {
        app.vms.launcher.open(project)
        snapshotFlow { project }.collect(app.vms.launcher::turnHome)
    }
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                app.vms.home.tick()
                delay(MINUTE_MS)
            }
        }
    }
    val home by app.vms.home.state.collectAsStateWithLifecycle()
    val settings by app.vms.settings.state.collectAsStateWithLifecycle()
    val onLauncher: (LauncherEvent) -> Unit = { event ->
        app.vms.launcher.onEvent(event)
        // Home's header and its composer name the same project, unless it shows all chats.
        if (event is LauncherEvent.PickProject) app.onShell(ShellEvent.composeIn(event.projectId))
    }
    val awayComputer = shell.host?.name?.takeIf { shell.link.state == ScopeLink.Offline }
    val opening = rememberComposerOpening()
    val field = remember { FocusRequester() }
    Box(Modifier.fillMaxSize()) {
        HomeScreen(
            modifier = Modifier.closesComposer(opening, take = true),
            scope = shell.scope(Tab.Chats),
            home = home,
            onEvent = app.onShell,
            onAnswer = app.vms.home::answer,
            composer = { modifier ->
                val launcher by app.vms.launcher.state.collectAsStateWithLifecycle()
                val placeholder = when {
                    awayComputer == null -> launcher.placeholder
                    launcher.agentReady -> "Sends when $awayComputer is back"
                    else -> "$awayComputer is offline"
                }
                HomeComposer(launcher, onLauncher, modifier, placeholder = placeholder, opening = opening, focusRequester = field)
                LaunchedEffect(app.nav.composerAsked) {
                    if (!app.nav.composerAsked) return@LaunchedEffect
                    opening.open()
                    runCatching { field.requestFocus() }
                    app.nav.composerOpened()
                }
            },
            accountInitials = initials(settings.connectLogin),
            tabBar = tabBar,
            canArchive = shell.canPlace,
            computerId = shell.host?.id,
        )
        HomeSheets(app.vms.launcher, onLauncher)
    }
}

private const val MINUTE_MS = 60_000L

/** The composer's sheets, over the whole of Home and its tab bar. */
@Composable
private fun HomeSheets(launcher: LauncherViewModel, onEvent: (LauncherEvent) -> Unit) {
    val state by launcher.state.collectAsStateWithLifecycle()
    LauncherOverlays(state, onEvent)
}

/** The signed-in login's first two letters for the avatar; none when this phone only pairs. */
private fun initials(login: String?): String? =
    login?.filter { it.isLetterOrDigit() }?.take(2)?.uppercase()?.ifEmpty { null }

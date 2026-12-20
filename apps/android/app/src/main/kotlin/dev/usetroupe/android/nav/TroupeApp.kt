package dev.usetroupe.android.nav

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.ui.NavDisplay
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.composer.ComposerOverlays
import dev.usetroupe.android.feature.chat.composer.NewChatLauncherScreen
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.work.BackTopBar
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.FileDiffEvent
import dev.usetroupe.android.feature.chat.work.FileDiffScreen
import dev.usetroupe.android.feature.chat.work.NarrationContent
import dev.usetroupe.android.feature.chat.work.TranscriptWorkRow
import dev.usetroupe.android.feature.chat.work.agentText
import dev.usetroupe.android.feature.hosts.AddHostScreen
import dev.usetroupe.android.feature.hosts.BootLoadingScreen
import dev.usetroupe.android.feature.hosts.DevicePendingScreen
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.HostPickerPopover
import dev.usetroupe.android.feature.hosts.HostPickerScreen
import dev.usetroupe.android.feature.hosts.NoComputersScreen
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
import dev.usetroupe.android.feature.projects.shell.MobileShellScreen
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellSheet
import dev.usetroupe.android.feature.settings.SettingsScreen
import dev.usetroupe.android.ui.ChatNav
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.Gate
import dev.usetroupe.android.ui.HostCover
import dev.usetroupe.android.ui.HostsNav
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherNav
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.ShellNav
import dev.usetroupe.android.ui.SettingsNav
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellViewModel
import kotlinx.coroutines.launch

/** The screen models the app shows; one of each per activity. */
class AppViewModels(
    val hosts: HostsViewModel,
    val shell: ShellViewModel,
    val chat: ChatViewModel,
    val launcher: LauncherViewModel,
    val settings: SettingsViewModel,
)

/**
 * The single-activity navigation: the gate picks the root (sign in, no hosts, or the workspace),
 * the workspace shows the launcher or one chat inside the shell, and the add-host flow pushes on
 * top. System and predictive back pop the stack; overlays (drawer, sheets, picker) take back first
 * because they register their handlers later in composition. One overlay is open at a time: the
 * shell's reducer keeps a single sheet, and the host picker is that sheet.
 *
 * [lastChat] restores the chat that was on screen after process death, when the saved stack is gone.
 */
@Composable
fun TroupeApp(
    vms: AppViewModels,
    lastChat: suspend () -> String?,
    onOpenUrl: (String) -> Unit,
    onExit: () -> Unit,
    scanPreview: (@Composable (Modifier, Boolean, (String) -> Unit) -> Unit)? = null,
) {
    val context = LocalContext.current
    val stack: SnapshotStateList<Route> = rememberSaveable(saver = Route.StackSaver) { mutableStateListOf<Route>() }
    var restored by rememberSaveable { mutableStateOf(false) }
    val gate by vms.hosts.gate.collectAsStateWithLifecycle()
    val shellState by vms.shell.state.collectAsStateWithLifecycle()

    fun set(next: List<Route>) = BackStack.replace(stack, next)

    LaunchedEffect(gate) {
        set(BackStack.forGate(stack, gate))
        // Cold start only: a saved stack (rotation, process death) already holds the chat.
        if (!restored && gate == Gate.Shell) {
            restored = true
            if (stack.lastOrNull() == Route.Shell) lastChat()?.let { set(BackStack.openChat(stack, it)) }
        }
    }

    LaunchedEffect(Unit) {
        launch {
            vms.hosts.nav.collect { nav ->
                when (nav) {
                    HostsNav.AddHost -> set(BackStack.push(stack, Route.AddHost))
                    HostsNav.ScanQr -> set(BackStack.push(stack, Route.ScanQr))
                    HostsNav.PairingCode -> set(BackStack.push(stack, Route.PairingCode))
                    HostsNav.Settings -> set(BackStack.push(stack, Route.Settings))
                    HostsNav.Back -> set(BackStack.pop(stack))
                    HostsNav.BackToShell -> set(BackStack.toRoot(stack))
                    HostsNav.Paired -> set(BackStack.paired(stack))
                    HostsNav.AddAnother -> set(BackStack.addAnother(stack))
                    HostsNav.SwitchComputer -> vms.shell.onEvent(ShellEvent.OpenHostSwitcher)
                }
            }
        }
        launch { vms.hosts.clipboard.collect { copy(context, it) } }
        launch { vms.hosts.share.collect { share(context, it) } }
        launch {
            vms.shell.nav.collect { nav ->
                when (nav) {
                    is ShellNav.OpenChat -> set(BackStack.openChat(stack, nav.chatId))
                    is ShellNav.NewChat -> set(BackStack.push(stack, Route.Launcher(nav.projectId)))
                    ShellNav.CloseChat -> set(BackStack.toRoot(stack))
                    ShellNav.ReloadChat -> vms.chat.reload()
                    ShellNav.AddHost -> set(BackStack.push(stack, Route.AddHost))
                    ShellNav.OpenSettings -> set(BackStack.push(stack, Route.Settings))
                    is ShellNav.Copy -> copy(context, nav.text)
                }
            }
        }
        launch {
            vms.chat.nav.collect { nav ->
                when (nav) {
                    is ChatNav.Copy -> copy(context, nav.text)
                    is ChatNav.OpenUrl -> onOpenUrl(nav.url)
                    ChatNav.NewChat -> set(BackStack.push(stack, Route.Launcher(vms.shell.state.value.project?.id)))
                    ChatNav.CloseChat -> set(BackStack.toRoot(stack))
                    is ChatNav.OpenSubagent -> set(BackStack.push(stack, Route.Subagent(nav.chatId, nav.toolCallId)))
                    is ChatNav.OpenDiff -> set(BackStack.openDiff(stack, Route.Diff(nav.chatId, nav.path, nav.subagentId)))
                }
            }
        }
        launch {
            vms.settings.nav.collect { nav ->
                when (nav) {
                    SettingsNav.Back -> set(BackStack.pop(stack))
                    // The gate moves to sign in; from the sign-in screen it already is there.
                    SettingsNav.SignedOut -> set(BackStack.toRoot(stack))
                }
            }
        }
        launch { vms.settings.clipboard.collect { copy(context, it) } }
        launch {
            vms.launcher.nav.collect { nav ->
                when (nav) {
                    LauncherNav.Close -> if (stack.lastOrNull() is Route.Launcher) set(BackStack.pop(stack)) else onExit()
                    is LauncherNav.Started -> set(BackStack.openChat(stack, nav.chatId))
                }
            }
        }
    }

    // The chat on screen follows the top of the stack; a subagent or diff keeps its chat open.
    val top = stack.lastOrNull()
    LaunchedEffect(top) {
        val chatId = top?.chatOnScreen
        if (top?.inWorkspace == true || chatId != null) {
            vms.chat.show(chatId)
            vms.shell.setChatOnScreen(chatId)
        }
    }
    val pop = { set(BackStack.pop(stack)) }

    if (stack.isEmpty()) {
        Blank()
        return
    }
    NavDisplay(
        backStack = stack,
        onBack = { if (stack.size > 1) stack.removeAt(stack.lastIndex) else onExit() },
        entryProvider = { route ->
            NavEntry(route) {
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
                    Route.Shell, is Route.Chat, is Route.Launcher -> Workspace(vms, route, shellState.project?.id)
                    Route.AddHost -> {
                        val state by vms.hosts.addHost.collectAsStateWithLifecycle()
                        val entry by vms.hosts.code.collectAsStateWithLifecycle()
                        AddHostScreen(state, entry, vms.hosts::onAddHost, vms.hosts::onPairingCode)
                    }
                    Route.Paired -> {
                        val state by vms.hosts.paired.collectAsStateWithLifecycle()
                        // The link needs the user (pairing, policy, refusal): the shell's cover says what to do.
                        when (val s = state) {
                            null -> LaunchedEffect(Unit) { set(BackStack.toRoot(stack)) }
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
                    }
                    is Route.Subagent -> SubagentPane(vms.chat, route, onBack = pop)
                    is Route.Diff -> DiffPane(vms.chat, route) { event ->
                        when (event) {
                            FileDiffEvent.Back -> pop()
                            is FileDiffEvent.Open -> set(BackStack.openDiff(stack, route.copy(path = event.path)))
                        }
                    }
                }
            }
        },
    )
}

@Composable
private fun Workspace(vms: AppViewModels, route: Route, activeProjectId: String?) {
    val shell by vms.shell.state.collectAsStateWithLifecycle()
    val cover by vms.hosts.cover.collectAsStateWithLifecycle()
    val picker by vms.hosts.picker.collectAsStateWithLifecycle()
    MobileShellScreen(
        shell,
        vms.shell::onEvent,
        hostPicker = { anchor ->
            HostPickerPopover(visible = shell.sheet == ShellSheet.Hosts, anchor = anchor, state = picker) { event ->
                if (vms.hosts.onPicker(event)) vms.shell.closeHostPicker(keepDrawer = event == HostPickerEvent.Close)
            }
        },
        cover = {
            when (val c = cover) {
                HostCover.None -> Unit
                is HostCover.Pending -> DevicePendingScreen(c.state, vms.hosts::onPending)
                is HostCover.PolicyOff -> RemotePolicyOffScreen(c.state, vms.hosts::onPolicyOff)
                is HostCover.Offline -> OfflineHostScreen(c.state, vms.hosts::onOffline)
            }
            val coverPicker by vms.hosts.coverPicker.collectAsStateWithLifecycle()
            if (cover != HostCover.None && coverPicker) HostPickerScreen(picker, overlay = true) { vms.hosts.onPicker(it) }
        },
    ) {
        val strip by vms.hosts.strip.collectAsStateWithLifecycle()
        Column(Modifier.fillMaxSize()) {
            ReconnectStrip(strip, vms.hosts::onStrip, Modifier.padding(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 8.dp))
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (route) {
                    is Route.Chat -> ChatPane(vms.chat)
                    is Route.Launcher -> LauncherPane(vms.launcher, route.projectId)
                    else -> LauncherPane(vms.launcher, activeProjectId)
                }
            }
        }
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
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ChatPane(chat: ChatViewModel) {
    val banner by chat.banner.collectAsStateWithLifecycle()
    val transcript by chat.transcript.collectAsStateWithLifecycle()
    val composer by chat.composer.collectAsStateWithLifecycle()
    val work by chat.work.collectAsStateWithLifecycle()
    // The rail fades out while the keyboard is up or the link is reconnecting (`ChatStatusChips.tsx`).
    // The reconnect strip above the pane says why; nothing is drawn over the transcript.
    val railHidden = WindowInsets.isImeVisible || banner.transport != null
    Column(Modifier.fillMaxSize()) {
        if (banner.resuming) ResumingChatRow()
        Box(Modifier.fillMaxWidth().weight(1f)) {
            ChatWorkScreen(
                state = if (railHidden) work.copy(rail = work.rail.copy(hidden = true)) else work,
                onEvent = chat::onWork,
            ) {
                // The composer lifts itself over the keyboard (it reads the raw IME inset), so the
                // transcript must not pad for it again.
                ChatTranscriptScreen(
                    state = transcript,
                    onEvent = chat::onTranscript,
                    modifier = Modifier.consumeWindowInsets(WindowInsets.ime),
                    agentWork = { row -> TranscriptWorkRow(row, narration = MarkdownNarration) },
                    composer = { ChatComposer(composer, chat::onComposer) },
                )
            }
        }
    }
    ComposerOverlays(composer, chat::onComposer)
}

/**
 * A subagent as a chat of its own: the main chat's work chrome and transcript composables over the
 * subagent's part of the chat, under a top bar that reads "Subagent of <parent>" and goes back to
 * the parent. No composer: only the parent agent sends to a subagent.
 */
@Composable
private fun SubagentPane(chat: ChatViewModel, route: Route.Subagent, onBack: () -> Unit) {
    val flow = remember(route.toolCallId) { chat.subagent(route.toolCallId) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background).statusBarsPadding()) {
        BackTopBar(
            title = state?.title ?: "Subagent",
            subtitle = state?.let { "Subagent of ${it.parentTitle}" },
            onBack = onBack,
        )
        val s = state ?: return@Column
        Box(Modifier.weight(1f).fillMaxWidth()) {
            ChatWorkScreen(state = s.work, onEvent = { chat.onWork(it, route.toolCallId) }) {
                ChatTranscriptScreen(
                    state = s.transcript,
                    onEvent = chat::onTranscript,
                    agentWork = { row -> TranscriptWorkRow(row, narration = MarkdownNarration) },
                    composer = { Spacer(Modifier.navigationBarsPadding()) },
                )
            }
        }
    }
}

@Composable
private fun DiffPane(chat: ChatViewModel, route: Route.Diff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { chat.diff(route.path, route.subagentId) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}

@Composable
private fun LauncherPane(launcher: LauncherViewModel, projectId: String?) {
    LaunchedEffect(projectId) { launcher.open(projectId) }
    val state by launcher.state.collectAsStateWithLifecycle()
    NewChatLauncherScreen(state, launcher::onEvent, autoFocus = false)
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

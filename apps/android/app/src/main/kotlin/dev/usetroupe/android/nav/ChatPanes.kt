package dev.usetroupe.android.nav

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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.composer.ComposerOverlays
import dev.usetroupe.android.feature.chat.composer.closesComposer
import dev.usetroupe.android.feature.chat.composer.rememberComposerOpening
import dev.usetroupe.android.feature.chat.transcript.ChatOfflineState
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.OFFLINE_PLACEHOLDER
import dev.usetroupe.android.feature.chat.transcript.TranscriptOverlayBox
import dev.usetroupe.android.feature.chat.transcript.cards.CardHooks
import dev.usetroupe.android.feature.chat.transcript.cards.LocalCardHooks
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalLinkPreviews
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.FileDiffEvent
import dev.usetroupe.android.feature.chat.work.FileDiffScreen
import dev.usetroupe.android.feature.chat.work.NarrationContent
import dev.usetroupe.android.feature.chat.work.SubagentReadOnlyBar
import dev.usetroupe.android.feature.chat.work.SubagentRowContent
import dev.usetroupe.android.feature.chat.work.TranscriptWorkRow
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.feature.chat.work.agentText
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.hosts.OfflineHostUiState
import dev.usetroupe.android.feature.hosts.OfflineWhy
import dev.usetroupe.android.feature.projects.shell.ChatHeaderBar
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.feature.projects.shell.ChatRow
import dev.usetroupe.android.feature.projects.shell.ChatTopBar
import dev.usetroupe.android.feature.projects.shell.toastFloor
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.HostCover
import dev.usetroupe.android.ui.SubagentRows
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** A chat full screen: its top bar (back, who else waits, title, `logo · project · branch · status`, the menu) over the chat. */
@Composable
internal fun ChatScreenPane(app: NavScope) {
    val shell by app.vms.shell.state.collectAsStateWithLifecycle()
    val status by app.vms.chat.status.collectAsStateWithLifecycle()
    val branch by app.vms.chat.branch.collectAsStateWithLifecycle()
    val cover by app.vms.hosts.cover.collectAsStateWithLifecycle()
    // The transcript's actions sheet draws over the top bar too.
    TranscriptOverlayBox {
        Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background).statusBarsPadding()) {
            ChatTopBar(state = shell, onBack = app.nav::pop, onEvent = app.onShell, status = status, branch = branch)
            Box(Modifier.weight(1f).fillMaxWidth()) {
                val chat = app.vms.chat
                val atFirst = remember(chat) { chat.transcript.value.rows.isNotEmpty() }
                val hasMessages by remember(chat) { chat.transcript.map { it.rows.isNotEmpty() }.distinctUntilChanged() }
                    .collectAsStateWithLifecycle(atFirst)
                val offline = cover.unreachable()
                if (offline != null && !hasMessages) {
                    OfflineChatPane(chat, offline.hostName) { app.vms.hosts.onOffline(OfflineHostEvent.Retry) }
                } else {
                    ChatPane(chat, offline = offline != null)
                }
            }
        }
    }
}

/** A computer that is only offline: the pages stay, with what this phone kept. Pairing and refusals keep the cover. */
internal fun HostCover.unreachable(): OfflineHostUiState? =
    (this as? HostCover.Offline)?.state?.takeIf { it.why is OfflineWhy.Offline || it.why is OfflineWhy.CantReach }

/** A chat this phone kept nothing of, while its computer is offline (v2 `I6`): the empty state with Try again over a composer that cannot send. */
@Composable
private fun OfflineChatPane(chat: ChatViewModel, hostName: String, onRetry: () -> Unit) {
    val composer by chat.composer.collectAsStateWithLifecycle()
    Column(Modifier.fillMaxSize()) {
        ChatOfflineState(hostName, onRetry, Modifier.weight(1f))
        ChatComposer(composer.copy(enabled = false, disabledPlaceholder = OFFLINE_PLACEHOLDER), onEvent = {}, modifier = Modifier.toastFloor())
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
    ChatRow(SubagentRows.row(row), onClick = onOpen, onLongClick = onLongPress, showAgent = true)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ChatPane(chat: ChatViewModel, offline: Boolean) {
    val drop by chat.drop.collectAsStateWithLifecycle()
    val transcript by chat.transcript.collectAsStateWithLifecycle()
    val composer by chat.composer.collectAsStateWithLifecycle()
    val work by chat.work.collectAsStateWithLifecycle()
    val cards by chat.cards.collectAsStateWithLifecycle()
    val opening = rememberComposerOpening()
    // The strip steps aside while the keyboard is up or the link is reconnecting (`ChatStatusChips.tsx`).
    // The header says why.
    val stripHidden = WindowInsets.isImeVisible || drop != null
    Column(Modifier.fillMaxSize()) {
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
                    modifier = Modifier.consumeWindowInsets(WindowInsets.ime).closesComposer(opening, take = false),
                    agentWork = { row -> TranscriptWorkRow(row, narration = MarkdownNarration) },
                    composer = {
                        val field = if (offline) composer.copy(enabled = false, disabledPlaceholder = OFFLINE_PLACEHOLDER) else composer
                        ChatComposer(field, chat::onComposer, modifier = Modifier.toastFloor(), opening = opening, dock = strip)
                    },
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
internal fun SubagentPane(chat: ChatViewModel, route: ChatsRoute.Subagent, onBack: () -> Unit) {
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
internal fun DiffPane(chat: ChatViewModel, route: ChatsRoute.Diff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { chat.diff(route.path, route.subagentId) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}

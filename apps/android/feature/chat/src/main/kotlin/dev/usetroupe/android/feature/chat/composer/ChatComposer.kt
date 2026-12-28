package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.feature.chat.transcript.EditMessageLabel

/**
 * A chat screen with the composer docked at the bottom: [transcript] fills the space above, the
 * composer's sheets cover the whole screen. Use [ChatComposer] plus [ComposerOverlays] directly
 * when another container owns the layout.
 */
@Composable
fun ComposerScreen(
    state: ComposerUiState,
    onEvent: (ComposerEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    voice: VoiceInput = rememberVoiceInput(state::dictationVocabulary),
    opening: ComposerOpening = rememberComposerOpening(),
    transcript: @Composable ColumnScope.() -> Unit = { Spacer(Modifier.weight(1f)) },
    dock: @Composable () -> Unit = {},
) {
    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            transcript()
            ChatComposer(state, onEvent, editor = editor, voice = voice, opening = opening, dock = dock)
        }
        ComposerOverlays(state, onEvent)
    }
}

/**
 * The composer of a chat, 8dp from the sides and from the keyboard or navigation bar. Top to bottom:
 * notices, the labelled queue, what the agent waits on, then the shared [Composer]
 * (mockups `approval`, `c-question`, `c-queue`). The composer stays usable under every card: on a
 * short screen the queue leaves before the decision does, and a decision keeps its buttons. On a
 * view-only link one card replaces all of it (`c-view-only`).
 */
@Composable
fun ChatComposer(
    state: ComposerUiState,
    onEvent: (ComposerEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    voice: VoiceInput = rememberVoiceInput(state::dictationVocabulary),
    opening: ComposerOpening = rememberComposerOpening(),
    dock: @Composable () -> Unit = {},
) {
    Box(modifier.fillMaxWidth().composerRoot(top = 6.dp)) {
        val viewOnly = state.viewOnly
        if (viewOnly != null) {
            ViewOnlyComposer(viewOnly, onEvent)
            return@Box
        }
        val inputFocus = remember { FocusRequester() }
        val asking = state.asking
        // Send answers what waits, so it is no quicker with a new request than the buttons of that are.
        val clock = remember(asking?.requestId) { ButtonsClock() }
        val gate = asking?.let { rememberAnswerGate(it.requestId, it.guardMs, clock) }
        Composer(
            state = state.card(),
            onEvent = { event ->
                val out = event.toChat()
                if (gate != null && out.sendsDraft) gate.open { onEvent(out) } else onEvent(out)
            },
            editor = editor,
            voice = voice,
            focusRequester = inputFocus,
            opening = opening,
            above = {
                state.notice?.let { NoticeCard(it, onEvent) }
                if (state.queue.isNotEmpty()) PromptQueuePanel(state.queue, onEvent)
            },
            tray = waiting(state, clock, onEvent, onOwnWords = { inputFocus.requestFocus() }),
            dock = dock,
            band = {
                // What an agent asks comes before the limit it stands at.
                state.notice?.takeIf { it !is ComposerNotice.Limit || !state.asks }?.let { NoticeDock(it, onEvent) }
                if (state.editing) EditMessageLabel(onCancel = { onEvent(ComposerEvent.CancelEdit) }, modifier = Modifier.padding(start = 20.dp, end = 8.dp, top = 8.dp))
            },
        )
    }
}

/**
 * What the agent waits on, one at a time: the next one shows once this one is answered. Each is keyed by its
 * request, so nothing of it (how far it was scrolled, when it came) goes over to the next.
 */
private fun waiting(state: ComposerUiState, clock: ButtonsClock, onEvent: (ComposerEvent) -> Unit, onOwnWords: () -> Unit): (@Composable () -> Unit)? {
    val typing = !state.draft.isBlank
    val permission = state.permission
    val question = state.question
    val form = state.elicitation
    val install = state.install
    val outcome = state.installOutcome
    return when {
        permission != null -> tray(permission.requestId, clock) { PermissionPrompt(permission, onEvent, state.project, typing) }
        question != null -> tray(question.requestId, clock) {
            QuestionPanel(question, onEvent = { onEvent(ComposerEvent.Question(it)) }, onOwnWords = onOwnWords, typing = typing)
        }
        form != null -> tray(form.requestId, clock) { ElicitationPrompt(form, onEvent = { onEvent(ComposerEvent.Elicitation(it)) }, typing = typing) }
        install != null -> tray(install.requestId, clock) { InstallPrompt(install, onEvent, typing) }
        outcome != null -> tray(outcome.requestId, clock) { InstallOutcomeCard(outcome) { onEvent(ComposerEvent.CloseOutcome(outcome.requestId)) } }
        else -> null
    }
}

private fun tray(request: String, clock: ButtonsClock, content: @Composable () -> Unit): @Composable () -> Unit = {
    key(request) { CompositionLocalProvider(LocalButtonsClock provides clock, content = content) }
}

private class Asking(val requestId: String, val guardMs: Long)

/** The request that shows, in the order of [waiting], and how long its answers are held back. */
private val ComposerUiState.asking: Asking? get() {
    val permission = permission
    val requestId = permission?.requestId ?: question?.requestId ?: elicitation?.requestId ?: install?.requestId ?: return null
    val computerWaits = permission?.tool == DecisionTool.Browser || requestId == install?.requestId
    return Asking(requestId, if (computerWaits) BROWSER_TICKET_GUARD_MS else PERMISSION_ACTIVATION_GUARD_MS)
}

private fun ComposerUiState.card() = ComposerCardState(
    draft = draft,
    picker = picker,
    assist = assist,
    menu = menu,
    placeholder = placeholder,
    inputLabel = "Message",
    sendMode = sendMode,
    enabled = enabled,
    canSteer = offersSteer,
    context = context,
)

private fun ComposerCardEvent.toChat(): ComposerEvent = when (this) {
    is ComposerCardEvent.DraftChanged -> ComposerEvent.DraftChanged(draft)
    ComposerCardEvent.Submit -> ComposerEvent.Send
    ComposerCardEvent.Steer -> ComposerEvent.Steer
    ComposerCardEvent.Stop -> ComposerEvent.Stop
    ComposerCardEvent.OpenAdd -> ComposerEvent.OpenAddSheet
    is ComposerCardEvent.Assist -> ComposerEvent.Assist(event)
    is ComposerCardEvent.Picker -> ComposerEvent.Picker(event)
}

/** The composer's sheets and dialogs. Place last in a full-screen Box so they cover the screen. */
@Composable
fun ComposerOverlays(state: ComposerUiState, onEvent: (ComposerEvent) -> Unit) {
    ComposerSheets(
        addOpen = state.sheet == ComposerSheet.Add,
        enabled = state.enabled,
        draft = state.draft,
        assist = state.assist,
        picker = state.picker,
        onClose = { onEvent(ComposerEvent.CloseSheet) },
        onAssist = { onEvent(ComposerEvent.Assist(it)) },
        onPicker = { onEvent(ComposerEvent.Picker(it)) },
        context = state.context,
        onCompact = { onEvent(ComposerEvent.Compact) },
    )
    // A sheet about a request leaves with it, also when another device answered.
    SheetHost(state.permission?.takeIf { state.sheet == ComposerSheet.Command(it.requestId) }) { key(it.requestId) { CommandSheet(it, onEvent, state.folder) } }
    SheetHost((state.sheet as? ComposerSheet.ConfirmAlways)?.takeIf { it.requestId == state.permission?.requestId }) { AlwaysAllowSheet(it, state.agentName, onEvent) }
    SheetHost(state.install?.takeIf { state.sheet == ComposerSheet.Install(it.requestId) }) { key(it.requestId) { InstallSheet(it, onEvent) } }
}

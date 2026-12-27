package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupePhoneModal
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
 * the decision cards (approval, question), the labelled queue, then the shared [Composer]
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
        Composer(
            state = state.card(),
            onEvent = { onEvent(it.toChat()) },
            editor = editor,
            voice = voice,
            focusRequester = inputFocus,
            opening = opening,
            above = {
                // What one request leaves behind (how far it was scrolled) never shows in the next one.
                state.permission?.let { key(it.requestId) { PermissionPrompt(it, onEvent) } }
                state.question?.let { question ->
                    key(question.requestId) {
                        QuestionPanel(question, onEvent = { onEvent(ComposerEvent.Question(it)) }, onOwnWords = { inputFocus.requestFocus() })
                    }
                }
                state.elicitation?.let { form ->
                    key(form.requestId) { ElicitationPrompt(form, onEvent = { onEvent(ComposerEvent.Elicitation(it)) }) }
                }
                state.notice?.let { NoticeCard(it, onEvent) }
                if (state.reconnecting) ReconnectingBanner()
                if (state.queue.isNotEmpty()) PromptQueuePanel(state.queue, onEvent)
            },
            dock = dock,
            band = {
                // What an agent asks comes before the limit it stands at.
                state.notice?.takeIf { it !is ComposerNotice.Limit || !state.asks }?.let { NoticeDock(it, onEvent) }
                if (state.editing) EditMessageLabel(onCancel = { onEvent(ComposerEvent.CancelEdit) }, modifier = Modifier.padding(start = 20.dp, end = 8.dp, top = 8.dp))
            },
        )
    }
}

private val ComposerUiState.asks: Boolean get() = permission != null || question != null || elicitation != null

private fun ComposerUiState.card() = ComposerCardState(
    draft = draft,
    picker = picker,
    assist = assist,
    menu = menu,
    placeholder = placeholder,
    inputLabel = "Message",
    sendMode = sendMode,
    enabled = enabled,
    canSteer = canSteer,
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
    SheetHost(state.permission?.takeIf { state.sheet == ComposerSheet.Command(it.requestId) }) { key(it.requestId) { CommandSheet(it, onEvent) } }
    SheetHost(state.sheet as? ComposerSheet.ConfirmAlways) { confirm ->
        TroupePhoneModal(
            visible = true,
            onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
            title = confirm.label,
            message = alwaysAllowMessage(state.agentName, confirm.scope),
            confirmLabel = confirm.label,
            onConfirm = { onEvent(ComposerEvent.RespondPermission(confirm.requestId, confirm.optionId)) },
        )
    }
}

/** The confirm's sentence: what the agent stops asking about. */
fun alwaysAllowMessage(agentName: String, scope: String): String =
    "$agentName will remember this and stop asking before it does this again: $scope"

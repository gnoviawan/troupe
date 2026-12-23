package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.feature.chat.transcript.EditMessageLabel
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.pressScale
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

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
    voice: VoiceInput = rememberVoiceInput(),
    transcript: @Composable ColumnScope.() -> Unit = { Spacer(Modifier.weight(1f)) },
    dock: @Composable () -> Unit = {},
) {
    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            transcript()
            ChatComposer(state, onEvent, editor = editor, voice = voice, dock = dock)
        }
        ComposerOverlays(state, onEvent)
    }
}

/**
 * The phone composer dock: 12dp gutter, 16dp above the keyboard or navigation bar. Top to bottom:
 * the decision cards (approval, question), the labelled queue, then the composer card (mockups
 * `approval`, `c-question`, `c-queue`). The composer stays usable under every card. On a
 * view-only link one card replaces all of it (`c-view-only`). While dictating, the card is the
 * waveform and its toolbar (chat spec v2 H1); a refused microphone puts a banner above it (H3).
 */
@Composable
fun ChatComposer(
    state: ComposerUiState,
    onEvent: (ComposerEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    voice: VoiceInput = rememberVoiceInput(),
    dock: @Composable () -> Unit = {},
) {
    Column(
        modifier.fillMaxWidth().padding(composerRootPadding(ChatGutter, top = 6.dp)),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val viewOnly = state.viewOnly
        if (viewOnly != null) {
            ViewOnlyComposer(viewOnly, onEvent)
            return@Column
        }
        val inputFocus = remember { FocusRequester() }
        state.permission?.let { PermissionPrompt(it, onEvent) }
        state.question?.let { question ->
            QuestionPanel(question, onEvent = { onEvent(ComposerEvent.Question(it)) }, onOwnWords = { inputFocus.requestFocus() })
        }
        state.elicitation?.let { form -> ElicitationPrompt(form, onEvent = { onEvent(ComposerEvent.Elicitation(it)) }) }
        state.notice?.let { NoticeCard(it, state.agentName, onEvent) }
        if (state.reconnecting) ReconnectingBanner()
        if (state.queue.isNotEmpty()) PromptQueuePanel(state.queue, onEvent)
        state.menu?.let { menu ->
            InlineMenuPanel(menu, state.assist, onAssist = { onEvent(ComposerEvent.Assist(it)) }, onPicker = { onEvent(ComposerEvent.Picker(it)) })
        }
        if (voice.phase == VoicePhase.Blocked) MicBlockedBanner(onAllow = voice::allow)
        val listening = voice.phase as? VoicePhase.Listening
        if (listening != null) {
            DockedComposerCard(dock) {
                VoiceWaveRow(listening)
                VoiceToolbar(listening, onCancel = voice::cancel, onUse = {
                    val words = voice.use()
                    if (words.isNotBlank()) onEvent(ComposerEvent.DraftChanged(state.draft.insertDictation(words)))
                })
            }
            return@Column
        }
        DockedComposerCard(dock) {
            state.notice?.let { NoticeDock(it, onEvent) }
            if (state.editing) EditMessageLabel(onCancel = { onEvent(ComposerEvent.CancelEdit) }, modifier = Modifier.padding(start = 16.dp, end = 8.dp, top = 8.dp))
            AttachmentStrip(state.draft.attachments, state.assist.local.notice, enabled = state.enabled) { onEvent(ComposerEvent.Assist(it)) }
            ComposerInput(
                draft = state.draft,
                placeholder = state.placeholder,
                enabled = state.enabled,
                sending = state.sending,
                contentDescription = "Message",
                editor = editor,
                onDraftChange = { onEvent(ComposerEvent.DraftChanged(it)) },
                onSubmitShortcut = { if (state.sendMode == SendMode.Send || state.sendMode == SendMode.Queue) onEvent(ComposerEvent.Send) },
                focusRequester = inputFocus,
            )
            ComposerToolbar(
                onAdd = { onEvent(ComposerEvent.OpenAddSheet) },
                picker = state.picker,
                onPicker = { onEvent(ComposerEvent.Picker(it)) },
            ) {
                if (voice.phase != VoicePhase.Unavailable) MicButton(enabled = state.enabled, onClick = voice::start)
                when (state.sendMode) {
                    SendMode.Queue -> {
                        StopButton(prominent = false, onClick = { onEvent(ComposerEvent.Stop) })
                        QueueButton(onClick = { onEvent(ComposerEvent.Send) })
                    }
                    SendMode.Stop -> StopButton(prominent = true, onClick = { onEvent(ComposerEvent.Stop) })
                    SendMode.Send, SendMode.SendDisabled -> SendButton(mode = state.sendMode, onClick = { onEvent(ComposerEvent.Send) })
                }
            }
        }
    }
}

/** The composer's sheets and dialogs. Place last in a full-screen Box so they cover the screen. */
@Composable
fun ComposerOverlays(state: ComposerUiState, onEvent: (ComposerEvent) -> Unit) {
    val onAssist: (AssistEvent) -> Unit = { onEvent(ComposerEvent.Assist(it)) }
    val pick = rememberAttachmentPickers(onAssist)
    AddToChatSheet(
        visible = state.sheet == ComposerSheet.Add,
        enabled = state.enabled,
        assist = state.assist,
        attached = state.draft.attachments.mapTo(HashSet()) { it.id },
        onDismiss = { onEvent(ComposerEvent.CloseSheet) },
        onPick = { source ->
            onEvent(ComposerEvent.CloseSheet)
            pick(source)
        },
        onAssist = onAssist,
    )
    ModelSheet(state.picker, onEvent = { onEvent(ComposerEvent.Picker(it)) })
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

/** The composer card (mockup `.cmp`): `card`, radius 22, the large shadow. */
@Composable
internal fun ComposerCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.lg, ComposerCardShape, fill = TroupeTheme.colors.card)
            .clip(ComposerCardShape),
        content = content,
    )
}

/** The card with the work dock (plan panel, live strip) right on top; the dock pads itself below. */
@Composable
private fun DockedComposerCard(dock: @Composable () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        dock()
        ComposerCard(content = content)
    }
}

/**
 * The input row: padding 11 / 14 / 2 / 16, gap 4 (`chat-layout.ts:178`). A tap anywhere in the
 * row's padding focuses the field (`ChatInputBar.tsx:806`).
 */
@Composable
internal fun ComposerInput(
    draft: ComposerDraft,
    placeholder: String,
    enabled: Boolean,
    sending: Boolean,
    contentDescription: String,
    editor: ComposerEditor,
    onDraftChange: (ComposerDraft) -> Unit,
    onSubmitShortcut: () -> Unit,
    focusRequester: FocusRequester = remember { FocusRequester() },
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(interactionSource = null, indication = null, enabled = enabled) { focusRequester.requestFocus() }
            .padding(start = 16.dp, end = 14.dp, top = 13.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        editor.Content(
            ComposerEditorParams(
                draft = draft,
                onDraftChange = onDraftChange,
                placeholder = placeholder,
                enabled = enabled,
                dimmed = sending,
                focusRequester = focusRequester,
                contentDescription = contentDescription,
                onSubmitShortcut = onSubmitShortcut,
            ),
            Modifier.weight(1f).testTag("composer-input"),
        )
    }
}

/**
 * The phone toolbar: `+` (36), the model pill (shrinks and truncates), a spacer, then [trailing]
 * (`ChatInputBar.tsx:872-905`): padding bottom 6, start 4, end 6, gap 4.
 */
@Composable
internal fun ComposerToolbar(
    onAdd: () -> Unit,
    picker: ModelPickerState,
    onPicker: (ModelPickerEvent) -> Unit,
    addEnabled: Boolean = true,
    trailing: @Composable () -> Unit,
) {
    val focus = LocalFocusManager.current
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 6.dp, top = 4.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ToolbarIconButton(
            icon = TroupeIcons.Plus,
            contentDescription = "Add to chat",
            modifier = Modifier.testTag("composer-add"),
            enabled = addEnabled,
            onClick = {
                // A tap first closes the keyboard (`ComposerAddSheet.tsx:166`).
                focus.clearFocus()
                onAdd()
            },
        )
        // The pill takes what it needs and truncates only when the row runs out; the space after
        // it is the toolbar's spacer, so the trailing button stays pinned to the end.
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            ModelPill(picker, onClick = {
                focus.clearFocus()
                onPicker(ModelPickerEvent.Open)
            }, modifier = Modifier.testTag("agent-picker"))
        }
        trailing()
    }
}

/**
 * Send (mockup `.sendb`): a 36dp circle, blue with the emboss once there is something to send,
 * muted until then. The glyph fades in with a 0.96 scale.
 */
@Composable
internal fun SendButton(mode: SendMode, onClick: () -> Unit, label: String = mode.label) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Primary,
        height = 36.dp,
        horizontalPadding = 0.dp,
        shape = CircleShape,
        enabled = mode.enabled,
        contentDescription = label,
        modifier = Modifier.size(36.dp).testTag("composer-send"),
    ) {
        Icon(TroupeIcons.ArrowUp, contentDescription = null, modifier = Modifier.size(18.dp))
    }
}

/**
 * Stop, always reachable while a turn runs. [prominent] (no draft, chat spec v2 `.sendb.stop`) is
 * Send's blue circle with the emboss and a white 12dp square; beside Queue (`.c-stopn`) it is the
 * raised neutral control.
 */
@Composable
internal fun StopButton(prominent: Boolean, onClick: () -> Unit) {
    if (prominent) {
        ComposerButton(
            onClick = onClick,
            style = ComposerButtonStyle.Primary,
            height = 36.dp,
            horizontalPadding = 0.dp,
            shape = CircleShape,
            contentDescription = SendMode.Stop.label,
            modifier = Modifier.size(36.dp).testTag("composer-stop"),
        ) {
            Box(Modifier.size(12.dp).background(Color.White, RoundedCornerShape(3.dp)))
        }
        return
    }
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Box(
        Modifier
            .size(36.dp)
            .pressScale(interaction, true)
            .troupeShadow(TroupeTheme.shadows.control, CircleShape, fill = colors.controlFill)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = SendMode.Stop.label }
            .testTag("composer-stop"),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(12.dp).background(colors.foreground, RoundedCornerShape(2.dp)))
    }
}

/** The toolbar's mic (chat spec v2 `.tl` mic): starts dictation, asking for the microphone first. */
@Composable
internal fun MicButton(enabled: Boolean, onClick: () -> Unit) {
    val focus = LocalFocusManager.current
    ToolbarIconButton(
        icon = ComposerGlyphs.Mic,
        contentDescription = "Dictate",
        // The waveform replaces the field, so the keyboard has nothing left to type into.
        onClick = {
            focus.clearFocus()
            onClick()
        },
        enabled = enabled,
        modifier = Modifier.testTag("composer-mic"),
    )
}

/** Queue (`.c-qbtn`): the one blue action while a turn runs, labelled, with the list-plus glyph. */
@Composable
internal fun QueueButton(onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Primary,
        height = 36.dp,
        horizontalPadding = 13.dp,
        shape = CircleShape,
        contentDescription = SendMode.Queue.label,
        modifier = Modifier.testTag("composer-queue"),
    ) {
        Icon(TroupeIcons.ListPlus, contentDescription = null, modifier = Modifier.size(17.dp))
        Text("Queue", style = TroupeTheme.typography.row, fontWeight = FontWeight.Medium, maxLines = 1)
    }
}

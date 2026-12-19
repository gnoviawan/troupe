package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.clickable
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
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
    transcript: @Composable ColumnScope.() -> Unit = { Spacer(Modifier.weight(1f)) },
) {
    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            transcript()
            ChatComposer(state, onEvent, editor = editor)
        }
        ComposerOverlays(state, onEvent)
    }
}

/**
 * The phone composer dock (`ChatInputBar.tsx:681-905`): 12dp gutter, 12dp top, 16dp above the
 * keyboard or navigation bar. Inside the radius-20 popover card, top to bottom: the notice band,
 * queued prompts, the approval prompt, the input row and the toolbar. A pending agent question
 * replaces the card (`AgentChatPanel.tsx:1091-1130`).
 */
@Composable
fun ChatComposer(
    state: ComposerUiState,
    onEvent: (ComposerEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
) {
    val question = state.question
    Column(
        modifier.fillMaxWidth().padding(composerRootPadding(ChatGutter)),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (question != null) {
            // Path B: the error gets its own card, the approval stands alone, the question last.
            state.notice?.let { notice ->
                Box(Modifier.fillMaxWidth().troupeShadow(TroupeTheme.shadows.composer, TroupeTheme.radii.XxlShape, fill = TroupeTheme.colors.card).clip(TroupeTheme.radii.XxlShape)) {
                    NoticeDock(notice, onEvent)
                }
            }
            state.permission?.let { PermissionPrompt(it, onEvent, embedded = false) }
            QuestionPanel(question, onEvent = { onEvent(ComposerEvent.Question(it)) })
        } else {
            ComposerCard(busy = state.busy) {
                state.notice?.let { NoticeDock(it, onEvent) }
                if (state.queue.isNotEmpty()) {
                    PromptQueuePanel(state.queue, expanded = state.queueExpanded, onEvent = onEvent)
                }
                state.permission?.let { PermissionPrompt(it, onEvent, embedded = true) }
                ComposerInput(
                    draft = state.draft,
                    placeholder = state.placeholder,
                    enabled = state.enabled,
                    sending = state.sending,
                    contentDescription = "Message",
                    editor = editor,
                    onDraftChange = { onEvent(ComposerEvent.DraftChanged(it)) },
                    onSubmitShortcut = { if (state.sendMode == SendMode.Send || state.sendMode == SendMode.Queue) onEvent(ComposerEvent.Send) },
                )
                ComposerToolbar(
                    onAdd = { onEvent(ComposerEvent.OpenAddSheet) },
                    picker = state.picker,
                    onPicker = { onEvent(ComposerEvent.Picker(it)) },
                ) {
                    SendButton(
                        mode = state.sendMode,
                        onClick = {
                            when (state.sendMode) {
                                SendMode.Stop -> onEvent(ComposerEvent.Stop)
                                SendMode.Send, SendMode.Queue -> onEvent(ComposerEvent.Send)
                                SendMode.SendDisabled -> Unit
                            }
                        },
                    )
                }
            }
        }
    }
}

/** The composer's sheets. Place last in a full-screen Box so they cover the screen. */
@Composable
fun ComposerOverlays(state: ComposerUiState, onEvent: (ComposerEvent) -> Unit) {
    ComposerAddSheet(
        visible = state.sheet == ComposerSheet.Add,
        enabled = state.enabled,
        onEvent = onEvent,
    )
    ModelSheet(state.picker, onEvent = { onEvent(ComposerEvent.Picker(it)) })
}

/** The radius-20 card: `bg-popover`, `shadow-control`, and the beam while a turn runs. */
@Composable
internal fun ComposerCard(busy: Boolean, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = TroupeTheme.colors
    val beam = rememberBeamAngle(busy)
    Column(
        modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, ComposerCardShape, fill = colors.popover)
            .clip(ComposerCardShape)
            .borderBeam(beam, colors.foreground),
        content = content,
    )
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
            .padding(start = 16.dp, end = 14.dp, top = 11.dp, bottom = 2.dp),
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
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 6.dp, bottom = 6.dp),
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
 * Send / Queue / Stop (`ComposerSendButton.tsx`): 36dp, radius 10, the composer fill with the
 * emboss, muted when disabled. The glyph swaps with a fade and a 0.96 scale over 250ms in, 150ms out.
 */
@Composable
internal fun SendButton(mode: SendMode, onClick: () -> Unit, label: String = mode.label) {
    val reduced = TroupeTheme.reducedMotion
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Primary,
        height = 36.dp,
        horizontalPadding = 0.dp,
        shape = ControlShape,
        enabled = mode.enabled,
        contentDescription = label,
        modifier = Modifier.size(36.dp).testTag("composer-send"),
    ) {
        AnimatedContent(
            targetState = mode == SendMode.Stop,
            transitionSpec = {
                val inMs = if (reduced) 0 else TroupeDurations.FAST
                val outMs = if (reduced) 0 else TroupeDurations.QUICK
                (fadeIn(tween(inMs, easing = TroupeEasing.InOut)) + scaleIn(tween(inMs, easing = TroupeEasing.InOut), initialScale = 0.96f)) togetherWith
                    fadeOut(tween(outMs, easing = TroupeEasing.InOut))
            },
            contentAlignment = Alignment.Center,
            label = "send-glyph",
        ) { stop ->
            if (stop) {
                Icon(TroupeIcons.Stop, contentDescription = null, modifier = Modifier.size(14.dp))
            } else {
                Icon(TroupeIcons.ArrowUp, contentDescription = null, modifier = Modifier.size(18.dp))
            }
        }
    }
}

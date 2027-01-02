package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.LocalScreenSliding
import dev.usetroupe.android.core.design.StreamingCaret
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.tokenGlyphs
import dev.usetroupe.android.feature.chat.composer.tokenText
import dev.usetroupe.android.feature.chat.transcript.markdown.AgentProse
import dev.usetroupe.android.feature.chat.transcript.markdown.CopyAction
import dev.usetroupe.android.feature.chat.transcript.markdown.IconAction
import dev.usetroupe.android.feature.chat.transcript.media.AttachmentPreview
import dev.usetroupe.android.feature.chat.transcript.media.ReplyAttachments
import dev.usetroupe.android.feature.chat.transcript.media.SentAttachments
import dev.usetroupe.android.feature.chat.work.WorkMessage
import dev.usetroupe.android.feature.chat.work.agentText

/** v3 `.ma`: 18dp glyphs, 40dp from one to the next, the first 2dp in from the text edge. */
private val ActionGlyph = 18.dp
private val ActionWidth = 40.dp
private val ActionHeight = 48.dp
private val ActionPull = (ActionWidth - ActionGlyph) / 2 - 2.dp

/** What a message row needs from the screen beyond its own data. */
internal class MessageCallbacks(
    val onEvent: (TranscriptEvent) -> Unit,
    val openSheet: (TranscriptRow) -> Unit,
    val openAttachment: (AttachmentPreview) -> Unit,
    val exitSelect: () -> Unit,
    /** Where each message last laid out, so the long-press menu can open beside it. */
    val positions: MessagePositions = MessagePositions(),
)

/** Message bounds in window coordinates by row key. Plain memory: only the menu reads it, on open. */
internal class MessagePositions {
    private val bounds = HashMap<String, Rect>()

    operator fun get(key: String): Rect? = bounds[key]

    operator fun set(key: String, rect: Rect) {
        bounds[key] = rect
    }
}

/**
 * The user bubble (`ChatMessage.tsx:450-547`): right-aligned, at most 85% of the column, `secondary`
 * fill, 16dp radius, 16x10 padding, 15/24.4 text with the user's newlines kept. What was sent with it
 * sits above, and a message that is only that has no bubble. Its action row shows only while keyboard
 * focus is on it; long-press opens the sheet.
 */
@Composable
internal fun UserMessage(
    row: TranscriptRow.User,
    selecting: Boolean,
    notesEnabled: Boolean,
    editEnabled: Boolean,
    callbacks: MessageCallbacks,
) {
    val colors = TroupeTheme.colors
    val hasText = row.text.isNotBlank()
    val canEdit = editEnabled && (hasText || row.attachments.isNotEmpty())
    val hasActions = !selecting && sheetActions(row, notesEnabled, editEnabled).isNotEmpty()
    MessageFrame(
        row = row,
        selecting = selecting,
        longPressEnabled = hasActions,
        actionsLabel = "Message",
        callbacks = callbacks,
        accessibilityActions = buildList {
            if (hasText) add("Copy" to { callbacks.onEvent(TranscriptEvent.Copy(row.copyText)) })
            if (canEdit) add("Edit" to { callbacks.onEvent(TranscriptEvent.Edit(row.messageId, row.editText)) })
        },
    ) { revealed ->
        Column(Modifier.fillMaxWidth().sendEntrance(row.pending).padding(vertical = 8.dp), horizontalAlignment = Alignment.End) {
            Column(Modifier.fillMaxWidth(0.84f), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                row.from?.let { author ->
                    Text("From $author", style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1)
                }
                if (row.attachments.isNotEmpty()) {
                    SentAttachments(
                        row.attachments,
                        onOpen = callbacks.openAttachment,
                        onLongPress = if (hasActions) ({ callbacks.openSheet(row) }) else null,
                        modifier = if (hasText) Modifier.padding(bottom = 4.dp) else Modifier,
                    )
                }
                if (hasText) {
                    SelectableText(selecting) {
                        PromptText(
                            row.text,
                            Modifier
                                .bubbleSurface()
                                .padding(horizontal = 14.dp, vertical = 10.dp),
                        )
                    }
                }
                if (hasActions) {
                    ActionRow(alignEnd = true, visible = revealed) {
                        if (hasText) CopyAction(onCopy = { callbacks.onEvent(TranscriptEvent.Copy(row.copyText)) }, size = ActionWidth, height = ActionHeight, glyph = ActionGlyph)
                        if (canEdit) {
                            IconAction(TroupeIcons.Edit, "Edit", onClick = { callbacks.onEvent(TranscriptEvent.Edit(row.messageId, row.editText)) }, size = ActionWidth, height = ActionHeight, glyph = ActionGlyph)
                        }
                        IconAction(TroupeIcons.MoreHorizontal, "More actions", onClick = { callbacks.openSheet(row) }, size = ActionWidth, height = ActionHeight, glyph = ActionGlyph)
                    }
                }
            }
            if (selecting) SelectHint(notesEnabled, onSave = { callbacks.onEvent(TranscriptEvent.SaveToNotes(row.messageId, row.copyText)); callbacks.exitSelect() }, onDone = callbacks.exitSelect)
        }
    }
}

private val EntranceRise = 8.dp

/** A message is legible from its first frame, however long a slow phone holds that one. */
private const val ENTRANCE_ALPHA = 0.5f

/**
 * A message just sent comes up into its place: [TroupeDurations.QUICK], once. Its echo is the same
 * row, so it goes on or stays put. Still under reduced motion, and on a page that is itself sliding in.
 */
@Composable
private fun Modifier.sendEntrance(pending: Boolean): Modifier {
    var entered by rememberSaveable { mutableStateOf(!pending) }
    val still = TroupeTheme.reducedMotion || LocalScreenSliding.current.value
    val progress = remember { Animatable(if (entered || still) 1f else 0f) }
    LaunchedEffect(Unit) {
        entered = true
        progress.animateTo(1f, tween(TroupeDurations.QUICK, easing = TroupeEasing.Out))
    }
    return graphicsLayer {
        alpha = ENTRANCE_ALPHA + (1f - ENTRANCE_ALPHA) * progress.value
        translationY = (1f - progress.value) * EntranceRise.toPx()
    }
}

/** A sent prompt with its pills drawn as the composer drew them ([tokenText]), from either client's tokens. */
@Composable
private fun PromptText(display: String, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val styled = remember(display, colors) { ComposerDraft.fromDisplay(display).let { tokenText(it.text, it.tokens, colors) } }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        styled.text,
        style = TroupeTheme.typography.body.copy(lineHeight = 22.sp),
        color = colors.foreground,
        onTextLayout = { layout = it },
        modifier = modifier.tokenGlyphs(styled) { layout },
    )
}

/** v2 `.ub`: 18dp corners with the tail corner (bottom end) at 6dp. */
private val BubbleShape = androidx.compose.foundation.shape.RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp, bottomEnd = 6.dp, bottomStart = 18.dp)

/** The bubble's `secondary` fill with v2's card ring (`--s-card`). */
@Composable
private fun Modifier.bubbleSurface(): Modifier {
    val colors = TroupeTheme.colors
    return if (colors.isDark) {
        background(colors.secondary, BubbleShape).border(dev.usetroupe.android.core.design.TroupeHairline.Thin, colors.border, BubbleShape)
    } else {
        troupeShadow(TroupeTheme.shadows.composer, BubbleShape, colors.secondary)
    }
}

/**
 * The assistant reply (`ChatMessage.tsx:550-658`): full width, no bubble, the markdown body, the
 * blinking caret before the first token. The action row stays under the last reply only (mockup
 * `c-message-actions`); an earlier turn tail shows it while keyboard focus is on it. Every settled
 * reply opens the sheet on long-press. Copy copies the plain text.
 */
@Composable
internal fun AssistantMessage(
    row: TranscriptRow.Assistant,
    selecting: Boolean,
    notesEnabled: Boolean,
    filePathLinks: Boolean,
    callbacks: MessageCallbacks,
) {
    val hasActions = !row.streaming && row.turnTail
    val copy = { callbacks.onEvent(TranscriptEvent.Copy(plainTextOf(row))) }
    MessageFrame(
        row = row,
        selecting = selecting,
        longPressEnabled = !row.streaming && !selecting,
        actionsLabel = "Reply",
        callbacks = callbacks,
        pinnedActions = row.lastReply,
        accessibilityActions = if (row.streaming) {
            emptyList()
        } else {
            buildList {
                add("Copy" to copy)
                if (row.retryOffered) add("Try again" to { callbacks.onEvent(TranscriptEvent.Retry(row.messageId)) })
            }
        },
    ) { revealed ->
        Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (row.markdown.isEmpty() && row.streaming && row.attachments.isEmpty()) {
                // `ml-0.5 h-[1.1em] w-[2px] translate-y-0.5`: the bar before the first token.
                Box(Modifier.height(22.5.dp).padding(start = 2.dp), contentAlignment = Alignment.CenterStart) {
                    StreamingCaret(Modifier.offset(y = 2.dp))
                }
            } else {
                SelectableText(selecting) {
                    AgentProse(row.markdown, streaming = row.streaming, filePathLinks = filePathLinks, cardId = row.cardId, modifier = Modifier.fillMaxWidth())
                }
            }
            if (row.attachments.isNotEmpty()) ReplyAttachments(row.attachments, onText = { callbacks.openAttachment(AttachmentPreview.Text(it)) })
            if (hasActions && !selecting) {
                ReplyActions(row, callbacks, visible = revealed)
            }
            if (selecting) SelectHint(notesEnabled, onSave = { callbacks.onEvent(TranscriptEvent.SaveToNotes(row.messageId, row.turnText)); callbacks.exitSelect() }, onDone = callbacks.exitSelect)
        }
    }
}

@Composable
private fun ReplyActions(row: TranscriptRow.Assistant, callbacks: MessageCallbacks, visible: Boolean) {
    ActionRow(alignEnd = false, visible = visible) {
        CopyAction(onCopy = { callbacks.onEvent(TranscriptEvent.Copy(plainTextOf(row))) }, size = ActionWidth, height = ActionHeight, glyph = ActionGlyph)
        if (row.retryOffered) {
            IconAction(TroupeIcons.RotateCcw, "Try again", onClick = { callbacks.onEvent(TranscriptEvent.Retry(row.messageId)) }, size = ActionWidth, height = ActionHeight, glyph = ActionGlyph)
        }
        IconAction(TroupeIcons.MoreHorizontal, "More actions", onClick = { callbacks.openSheet(row) }, size = ActionWidth, height = ActionHeight, glyph = ActionGlyph)
    }
}

/** What [AgentWords] needs of the row that it stands in; null where a turn draws outside the transcript. */
@Immutable
private data class WordsMenu(val callbacks: MessageCallbacks, val retryOffered: Boolean)

private val LocalWordsMenu = compositionLocalOf<WordsMenu?> { null }

/** A turn's work, and under its last line the icons of an answer when it ended without one ([TranscriptRow.AgentWork.reply]). */
@Composable
internal fun TurnWork(row: TranscriptRow.AgentWork, callbacks: MessageCallbacks, agentWork: @Composable (TranscriptRow.AgentWork) -> Unit) {
    val reply = row.reply
    val place = if (reply == null) Modifier else Modifier.onGloballyPositioned { callbacks.positions[reply.key] = it.boundsInWindow() }
    Column(Modifier.fillMaxWidth().then(place)) {
        CompositionLocalProvider(LocalWordsMenu provides WordsMenu(callbacks, retryOffered = reply?.retryOffered == true)) { agentWork(row) }
        if (reply?.lastReply == true) {
            Box(Modifier.padding(bottom = 8.dp)) { ReplyActions(reply, callbacks, visible = true) }
        }
    }
}

/**
 * What the agent said among a turn's steps. Once the turn is [finished] a long press opens an answer's
 * menu for these words. The frame is there before, so the end of the turn lays nothing out again.
 */
@Composable
internal fun AgentWords(message: WorkMessage, finished: Boolean, content: @Composable () -> Unit) {
    val menu = LocalWordsMenu.current
    if (menu == null) {
        content()
        return
    }
    val row = remember(message, finished, menu.retryOffered) {
        TranscriptRow.Assistant(
            key = message.id,
            messageId = message.id,
            markdown = if (finished) agentText(message) else "",
            retryOffered = menu.retryOffered,
            amongSteps = true,
        )
    }
    val spoken = finished && row.markdown.isNotBlank()
    MessageFrame(
        row = row,
        selecting = false,
        longPressEnabled = spoken,
        actionsLabel = "Reply",
        callbacks = menu.callbacks,
        accessibilityActions = if (spoken) listOf("Copy" to { menu.callbacks.onEvent(TranscriptEvent.Copy(plainTextOf(row))) }) else emptyList(),
    ) { content() }
}

/**
 * The shared message wrapper: long-press (and TalkBack's long-click) opens the actions sheet with
 * a haptic tick; keyboard focus reveals a resting action row; select mode draws the
 * `bg-primary/10 ring-primary/55` frame 10dp past each side so the text does not move.
 */
@Composable
private fun MessageFrame(
    row: TranscriptRow,
    selecting: Boolean,
    longPressEnabled: Boolean,
    actionsLabel: String,
    callbacks: MessageCallbacks,
    accessibilityActions: List<Pair<String, () -> Unit>>,
    pinnedActions: Boolean = false,
    content: @Composable (revealed: Boolean) -> Unit,
) {
    val colors = TroupeTheme.colors
    val haptics = LocalHapticFeedback.current
    var focused by remember { mutableStateOf(false) }
    // The gesture outlives a recomposition under the same key; it must open the sheet on the row as it is now.
    val current by rememberUpdatedState(row)
    val fill = colors.primary.copy(alpha = 0.10f)
    val ring = colors.primary.copy(alpha = 0.55f)
    Box(
        Modifier
            .fillMaxWidth()
            .then(
                if (selecting) {
                    Modifier.drawBehind {
                        val bleed = 10.dp.toPx()
                        val radius = CornerRadius(10.dp.toPx())
                        val topLeft = Offset(-bleed, 0f)
                        val box = Size(size.width + bleed * 2f, size.height)
                        drawRoundRect(fill, topLeft, box, radius)
                        val stroke = 1.dp.toPx()
                        drawRoundRect(
                            ring,
                            Offset(-bleed + stroke / 2f, stroke / 2f),
                            Size(box.width - stroke, box.height - stroke),
                            radius,
                            style = Stroke(stroke),
                        )
                    }
                } else {
                    Modifier
                },
            )
            .then(
                if (longPressEnabled) {
                    Modifier.pointerInput(row.key) {
                        detectTapGestures(onLongPress = {
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            callbacks.openSheet(current)
                        })
                    }
                } else {
                    Modifier
                },
            )
            .onGloballyPositioned { callbacks.positions[row.key] = it.boundsInWindow() }
            .onFocusChanged { focused = it.hasFocus }
            .focusable()
            .semantics {
                if (longPressEnabled) {
                    onLongClick(label = "Open $actionsLabel actions") {
                        callbacks.openSheet(row)
                        true
                    }
                }
                if (accessibilityActions.isNotEmpty() && !selecting) {
                    customActions = accessibilityActions.map { (label, action) ->
                        CustomAccessibilityAction(label) {
                            action()
                            true
                        }
                    }
                }
            },
    ) {
        content(pinnedActions || focused)
    }
}

/**
 * `MessageActions`: slots with no gap, pulled past the text edge so the glyph lines up with it. A
 * hidden row takes no space (the audit's gaps under every message); the message carries the same
 * actions for TalkBack. An end row reverses order.
 */
@Composable
private fun ActionRow(alignEnd: Boolean, visible: Boolean, content: @Composable () -> Unit) {
    if (!visible) return
    Row(
        Modifier
            .height(ActionHeight)
            .offset(x = if (alignEnd) ActionPull else -ActionPull),
        horizontalArrangement = if (alignEnd) Arrangement.End else Arrangement.Start,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (alignEnd) ReversedRow(content) else content()
    }
}

/** Lays [content] out right to left, the way `flex-row-reverse` orders the user row. */
@Composable
private fun ReversedRow(content: @Composable () -> Unit) {
    androidx.compose.runtime.CompositionLocalProvider(
        androidx.compose.ui.platform.LocalLayoutDirection provides androidx.compose.ui.unit.LayoutDirection.Rtl,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.ui.platform.LocalLayoutDirection provides androidx.compose.ui.unit.LayoutDirection.Ltr,
            ) { content() }
        }
    }
}

/** Select-text mode wraps the message body in a selection container. */
@Composable
private fun SelectableText(selecting: Boolean, content: @Composable () -> Unit) {
    if (selecting) SelectionContainer { content() } else content()
}

/**
 * `MessageSelectHint` (`MessageSelectHint.tsx:72-94`): the hint text, then "Save to Notes" (with
 * notes) and "Done" as 44dp primary text buttons pulled 12dp to the edge.
 */
@Composable
private fun SelectHint(notesEnabled: Boolean, onSave: () -> Unit, onDone: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().padding(top = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "Press and drag to select. Tap Done to go back.",
            style = TroupeTheme.typography.row,
            color = colors.mutedForeground,
            modifier = Modifier.weight(1f),
        )
        Row(Modifier.offset(x = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            if (notesEnabled) HintButton("Save to Notes", onSave)
            HintButton("Done", onDone)
        }
    }
}

@Composable
private fun HintButton(label: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        Modifier
            .height(44.dp)
            .clip(dev.usetroupe.android.core.design.TroupeRadii.LgShape)
            .background(if (pressed) colors.primary.copy(alpha = 0.10f) else androidx.compose.ui.graphics.Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = TroupeTheme.typography.button.copy(fontWeight = FontWeight.Medium), color = colors.primary)
    }
}

package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.work.WorkDock
import dev.usetroupe.android.feature.chat.work.WorkLineRow
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

/** What a queued row reads; a message without words names what it carries. */
fun queuedSummary(prompt: QueuedPrompt): String = prompt.summary.ifBlank { "Message with attachments" }

private const val READING = "Reading the chats you named…"

/** Why the first messages of the queue are not on their way, or null when all of them are. */
internal fun heldNote(queue: List<QueuedPrompt>, linked: Boolean): String? {
    val held = queue.filter { it.held }
    val one = held.size == 1
    return when {
        held.isEmpty() -> null
        held.none { it.asking } && held.any { it.doubt } ->
            if (one) "The computer cannot say whether it has this message." else "The computer cannot say whether it has these messages."
        held.none { it.asking } -> if (one) "The app was closed before this was sent." else "The app was closed before these were sent."
        linked -> if (one) "Checking whether it was sent…" else "Checking whether they were sent…"
        else -> if (one) "This waits until your computer is back." else "These wait until your computer is back."
    }
}

private const val REORDER = "Change the order"

/** More rows than this are one tap away, so the queue never fills the screen. */
private const val ROWS = 3

/** The word on the button that sends a waiting message at once: into the running turn, or in place of it. */
internal fun sendAtOnce(steer: Boolean): String = if (steer) "Steer" else "Send now"

/**
 * The messages that go out when the turn ends (mockup `c-queue`), under the line that says what runs: three of them,
 * then how many more. A tap on one takes it back into the input, a long press opens the sheet that orders them. When
 * there is little room the rows scroll and the line stays.
 */
@Composable
internal fun QueueTray(queue: List<QueuedPrompt>, steer: Boolean, enabled: Boolean, work: WorkDock?, onEvent: (ComposerEvent) -> Unit) {
    val all = { onEvent(ComposerEvent.ShowQueue) }
    Column(Modifier.fillMaxWidth().hairlineBottom(TroupeTheme.colors.border).testTag("queue-card")) {
        if (work != null) WorkLineRow(work.line, work.onOpen) else RowOver("${queue.size} queued", onClick = all)
        Column(Modifier.weight(1f, fill = false).leastHeight().cardScroll()) {
            HeldRow(queue, enabled, onEvent, Modifier.padding(start = TroupeLayout.RaisedInset, end = 6.dp))
            queue.take(ROWS).forEachIndexed { i, prompt ->
                key(prompt.id) {
                    QueueRow(
                        prompt = prompt,
                        index = i,
                        places = queue.places(),
                        send = sendAtOnce(steer).takeIf { i == 0 },
                        onEvent = onEvent,
                        onHold = all.takeIf { queue.size > 1 },
                        lead = {
                            Text("${i + 1}", style = TroupeTheme.typography.meta, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.padding(end = 6.dp).width(14.dp))
                        },
                        modifier = Modifier.heightIn(min = 44.dp).padding(start = TroupeLayout.RaisedInset, end = 6.dp),
                    )
                }
            }
            if (queue.size > ROWS) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 44.dp)
                        .clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Show all of them", onClick = all)
                        .pressFill()
                        .testTag("queue-more")
                        .padding(start = 40.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Text("${queue.size - ROWS} more", style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground)
                }
            }
        }
    }
}

/** The rows that can change places. */
private fun List<QueuedPrompt>.places(): IntRange = indexOfFirst { it.waits }.let { first -> if (first < 0) IntRange.EMPTY else first..indexOfLast { it.waits } }

/** One sentence and one button for what waits for the person. */
@Composable
private fun HeldRow(queue: List<QueuedPrompt>, enabled: Boolean, onEvent: (ComposerEvent) -> Unit, modifier: Modifier = Modifier) {
    val note = heldNote(queue, linked = enabled) ?: return
    val gate = rememberAnswerGate(note)
    Row(modifier.fillMaxWidth().heightIn(min = 44.dp).testTag("queue-held"), verticalAlignment = Alignment.CenterVertically) {
        Text(note, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.weight(1f).padding(vertical = 8.dp))
        if (enabled && queue.none { it.asking }) {
            Box(
                Modifier
                    .heightIn(min = 44.dp)
                    .clickable(interactionSource = null, indication = null, role = Role.Button) { gate.open { onEvent(ComposerEvent.SendHeld) } }
                    .semantics { contentDescription = "Send what waits" }
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(if (queue.any { it.doubt }) "Send again" else "Send", style = TroupeTheme.typography.control, color = TroupeTheme.colors.foreground, maxLines = 1)
            }
        }
    }
}

/**
 * One message: [lead], its words, which are the button that edits it, then what sends it at once and what removes it.
 * When the row takes the place of one that left, a tap meant for that one does nothing.
 */
@Composable
private fun QueueRow(
    prompt: QueuedPrompt,
    index: Int,
    places: IntRange,
    send: String?,
    onEvent: (ComposerEvent) -> Unit,
    lead: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    grip: Modifier = Modifier,
    onHold: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val gate = rememberAnswerGate(index)
    val summary = queuedSummary(prompt)
    val moves = buildList {
        val place = index - places.first
        if (index in places && index > places.first) add(CustomAccessibilityAction("Move up") { onEvent(ComposerEvent.MoveQueued(prompt.id, place - 1)); true })
        if (index in places && index < places.last) add(CustomAccessibilityAction("Move down") { onEvent(ComposerEvent.MoveQueued(prompt.id, place + 1)); true })
    }
    val hold by rememberUpdatedState(onHold)
    val edit = when {
        prompt.textOnly -> Modifier.combinedClickable(
            interactionSource = null,
            indication = null,
            role = Role.Button,
            onLongClickLabel = onHold?.let { REORDER },
            onLongClick = onHold,
        ) { gate.open { onEvent(ComposerEvent.EditQueued(prompt.id)) } }
        onHold != null ->
            Modifier
                .pointerInput(Unit) { detectTapGestures(onLongPress = { hold?.invoke() }) }
                .semantics { onLongClick(REORDER) { hold?.invoke(); true } }
        else -> Modifier
    }
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .weight(1f)
                .then(edit)
                .then(grip)
                .semantics(mergeDescendants = true) {
                    contentDescription = (if (prompt.textOnly) "Edit: " else "Queued: ") + summary + if (prompt.reading) ", $READING" else ""
                    customActions = moves
                }
                .heightIn(min = 44.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            lead()
            Column(Modifier.weight(1f)) {
                Text(
                    summary,
                    style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal),
                    color = colors.foreground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Clip,
                    modifier = Modifier.fillMaxWidth().fadeEnd(),
                )
                if (prompt.reading) Text(READING, style = TroupeTheme.typography.listSecond, color = colors.mutedForeground, modifier = Modifier.padding(bottom = 4.dp))
            }
        }
        if (send != null && prompt.waits) {
            Box(
                Modifier
                    .heightIn(min = 44.dp)
                    .clickable(interactionSource = null, indication = null, role = Role.Button) { gate.open { onEvent(ComposerEvent.SendQueuedNow(prompt.id)) } }
                    .semantics { contentDescription = "$send: $summary" }
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(send, style = TroupeTheme.typography.control, color = colors.secondaryForeground, maxLines = 1)
            }
        }
        // While nobody knows whether it was sent, taking it away would say it was not.
        if (!prompt.asking) {
            SmallIconAction(
                TroupeIcons.X,
                "Remove from queue: $summary",
                onClick = { gate.open { onEvent(ComposerEvent.RemoveQueued(prompt.id)) } },
                box = 44.dp,
                iconSize = 18.dp,
                tint = colors.secondaryForeground,
            )
        }
    }
}

/** Where a row that was picked up is on its way to. */
private class QueueDrag {
    var id by mutableStateOf<String?>(null)
    var offset by mutableFloatStateOf(0f)
    var rowPx by mutableIntStateOf(0)

    /** The order that was let go of, until the queue has it. */
    var dropped by mutableStateOf<List<String>?>(null)

    fun target(from: Int, places: IntRange): Int =
        if (rowPx == 0 || from !in places) from else (from + (offset / rowPx).roundToInt()).coerceIn(places)

    /** How far row [index] makes way for the one that is dragged. */
    fun shift(index: Int, from: Int, places: IntRange): Int {
        val to = target(from, places)
        return when {
            from < 0 || index == from -> 0
            index in (from + 1)..to -> -rowPx
            index in to until from -> rowPx
            else -> 0
        }
    }
}

/** All the messages that wait. Hold and drag one to change the order; a screen reader has Move up and Move down. */
@Composable
internal fun QueueSheet(queue: List<QueuedPrompt>, steer: Boolean, enabled: Boolean, onEvent: (ComposerEvent) -> Unit) {
    val drag = remember { QueueDrag() }
    LaunchedEffect(queue, drag.dropped) {
        if (drag.dropped != null && queue.map { it.id } != drag.dropped) delay(DROP_WAITS_MS)
        drag.dropped = null
    }
    val order = drag.dropped?.takeIf { it.toSet() == queue.mapTo(HashSet()) { row -> row.id } }
    val rows = if (order == null) queue else queue.sortedBy { order.indexOf(it.id) }
    val places = rows.places()
    val haptics = LocalHapticFeedback.current
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = "${queue.size} queued",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        Column(Modifier.testTag("queue-sheet")) {
            HeldRow(queue, enabled, onEvent, Modifier.padding(start = TroupeLayout.SheetInset, end = 8.dp))
            val from = rows.indexOfFirst { it.id == drag.id }
            rows.forEachIndexed { i, prompt ->
                key(prompt.id) {
                    val ids by rememberUpdatedState(rows.map { it.id })
                    val now by rememberUpdatedState(places)
                    val held = drag.id == prompt.id
                    val makesWay = animateFloatAsState(
                        if (drag.id == null) 0f else drag.shift(i, from, places).toFloat(),
                        if (drag.id == null || TroupeTheme.reducedMotion) snap() else tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
                        label = "queue-row",
                    )
                    val grip = if (!prompt.waits) Modifier else {
                        Modifier.pointerInput(prompt.id) {
                            detectDragGesturesAfterLongPress(
                                onDragStart = {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    drag.offset = 0f
                                    drag.id = prompt.id
                                },
                                onDragCancel = { drag.id = null },
                                onDragEnd = {
                                    val start = ids.indexOf(prompt.id)
                                    val to = drag.target(start, now)
                                    drag.id = null
                                    if (start >= 0 && to != start) {
                                        drag.dropped = ids.toMutableList().apply { add(to, removeAt(start)) }
                                        onEvent(ComposerEvent.MoveQueued(prompt.id, to - now.first))
                                    }
                                },
                            ) { change, amount ->
                                change.consume()
                                drag.offset += amount.y
                            }
                        }
                    }
                    QueueRow(
                        prompt = prompt,
                        index = i,
                        places = places,
                        send = sendAtOnce(steer).takeIf { i == 0 },
                        onEvent = onEvent,
                        lead = {
                            Icon(
                                TroupeIcons.GripVertical,
                                contentDescription = null,
                                tint = TroupeTheme.colors.mutedForeground,
                                modifier = Modifier.padding(end = 14.dp).size(18.dp).alpha(if (prompt.waits) 1f else 0f),
                            )
                        },
                        modifier = Modifier
                            .zIndex(if (held) 1f else 0f)
                            .onSizeChanged { if (prompt.waits) drag.rowPx = it.height }
                            .graphicsLayer {
                                translationY = when {
                                    drag.id == null -> 0f
                                    held -> drag.offset
                                    else -> makesWay.value
                                }
                            }
                            .background(if (held) TroupeTheme.colors.muted else Color.Transparent)
                            .heightIn(min = 56.dp)
                            .padding(start = TroupeLayout.SheetInset, end = 8.dp),
                        grip = grip,
                    )
                }
            }
        }
        RowNote(if (queue.any { it.held }) "Tap a message to edit it." else "They go out one by one when the turn ends. Tap to edit, hold and drag to reorder.", Modifier.padding(top = 4.dp))
    }
}

/** How long the sheet shows an order that the computer has not confirmed. */
private const val DROP_WAITS_MS = 1_000L

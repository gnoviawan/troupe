package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.troupeShadow

/** The summary a queued row shows (`PromptQueuePanel.tsx:107`). */
fun queuedSummary(prompt: QueuedPrompt): String = prompt.summary.ifBlank { "(queued message)" }

/**
 * Where a dragged row lands: it takes a row's slot once it passes that row's midline
 * (`PromptQueuePanel.tsx:216-259`). [heights] are the rows' heights, [dy] the drag distance.
 */
fun queueDropIndex(from: Int, dy: Float, heights: List<Float>): Int {
    if (from !in heights.indices) return from
    var to = from
    if (dy > 0f) {
        var passed = 0f
        for (i in from + 1..heights.lastIndex) {
            if (dy > passed + heights[i] / 2f) to = i else break
            passed += heights[i]
        }
    } else if (dy < 0f) {
        var passed = 0f
        for (i in from - 1 downTo 0) {
            if (-dy > passed + heights[i] / 2f) to = i else break
            passed += heights[i]
        }
    }
    return to
}

/**
 * Queued prompts, the first block in the card (`PromptQueuePanel.tsx`): padding 6, gap 2, a 0.5dp
 * hairline under it. It starts collapsed on a phone. The header reads `{n} queued` with a chevron
 * that turns -90 degrees when collapsed, and `Clear queue`. Rows keep Steer, Edit and Remove
 * visible; with two or more rows the grip reorders them.
 */
@Composable
internal fun PromptQueuePanel(queue: List<QueuedPrompt>, expanded: Boolean, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    Column(
        Modifier
            .fillMaxWidth()
            .hairlineBottom(colors.border)
            .semantics { contentDescription = "Queued messages" }
            .padding(6.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        QueueHeader(count = queue.size, expanded = expanded, onToggle = { onEvent(ComposerEvent.ToggleQueue) }, onClear = { onEvent(ComposerEvent.ClearQueue) })
        val ms = if (reduced) 0 else TroupeDurations.FAST
        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically(tween(ms, easing = TroupeEasing.SmoothOut)) + fadeIn(tween(ms)),
            exit = shrinkVertically(tween(ms, easing = TroupeEasing.SmoothOut)) + fadeOut(tween(ms)),
        ) {
            QueueRows(queue, onEvent)
        }
    }
}

@Composable
private fun QueueHeader(count: Int, expanded: Boolean, onToggle: () -> Unit, onClear: () -> Unit) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val turn by animateFloatAsState(
        if (expanded) 0f else -90f,
        tween(if (reduced) 0 else TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "queue-chevron",
    )
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 44.dp)
                .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onToggle)
                .semantics {
                    heading()
                    stateDescription = if (expanded) "Expanded" else "Collapsed"
                }
                .padding(start = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("$count queued", style = TroupeTheme.typography.numeric, fontWeight = FontWeight.Medium, color = colors.mutedForeground)
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp).rotate(turn))
        }
        SmallIconAction(TroupeIcons.X, "Clear queue", onClick = onClear, box = 22.dp, iconSize = 14.dp)
        Spacer(Modifier.size(3.dp))
    }
}

@Composable
private fun QueueRows(queue: List<QueuedPrompt>, onEvent: (ComposerEvent) -> Unit) {
    val heights = remember { mutableStateMapOf<Int, Float>() }
    var dragging by remember { mutableIntStateOf(-1) }
    var dragDy by remember { mutableFloatStateOf(0f) }
    val currentQueue by rememberUpdatedState(queue)
    val event by rememberUpdatedState(onEvent)
    val reorderable = queue.size >= 2
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        queue.forEachIndexed { index, prompt ->
            val isDragged = dragging == index
            val handle = if (!reorderable) {
                Modifier
            } else {
                Modifier.pointerInput(index, queue.size) {
                    detectVerticalDragGestures(
                        onDragStart = {
                            dragging = index
                            dragDy = 0f
                        },
                        onDragEnd = {
                            val list = List(currentQueue.size) { heights[it] ?: 0f }
                            val to = queueDropIndex(index, dragDy, list)
                            dragging = -1
                            dragDy = 0f
                            if (to != index) event(ComposerEvent.MoveQueued(index, to))
                        },
                        onDragCancel = {
                            dragging = -1
                            dragDy = 0f
                        },
                        onVerticalDrag = { change, amount ->
                            change.consume()
                            dragDy += amount
                        },
                    )
                }
            }
            QueueRow(
                prompt = prompt,
                index = index,
                count = queue.size,
                showGrip = reorderable,
                gripModifier = handle,
                onEvent = onEvent,
                modifier = Modifier
                    .onSizeChanged { heights[index] = it.height.toFloat() }
                    .zIndex(if (isDragged) 1f else 0f)
                    .graphicsLayer { translationY = if (isDragged) dragDy else 0f },
            )
        }
    }
}

@Composable
private fun QueueRow(
    prompt: QueuedPrompt,
    index: Int,
    count: Int,
    showGrip: Boolean,
    gripModifier: Modifier,
    onEvent: (ComposerEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val summary = queuedSummary(prompt)
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .padding(start = 8.dp, end = 3.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (showGrip) {
            val actions = buildList {
                if (index > 0) add(CustomAccessibilityAction("Move up") { onEvent(ComposerEvent.MoveQueued(index, index - 1)); true })
                if (index < count - 1) add(CustomAccessibilityAction("Move down") { onEvent(ComposerEvent.MoveQueued(index, index + 1)); true })
            }
            Box(
                gripModifier
                    .size(16.dp, 44.dp)
                    .semantics {
                        contentDescription = "Reorder: $summary"
                        customActions = actions
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.GripVertical, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
            }
        }
        Text(
            summary,
            style = TroupeTheme.typography.row.copy(lineHeight = 20.sp),
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        SteerChip(summary) { onEvent(ComposerEvent.SendQueuedNow(prompt.id)) }
        if (prompt.textOnly) {
            SmallIconAction(TroupeIcons.Edit, "Edit: $summary", onClick = { onEvent(ComposerEvent.EditQueued(prompt.id)) })
        }
        SmallIconAction(TroupeIcons.Trash2, "Remove from queue: $summary", onClick = { onEvent(ComposerEvent.RemoveQueued(prompt.id)) })
    }
}

/** `Steer`: 22dp, radius 6, a 0.5dp `field-border`/40 edge on `muted`, 15 medium, `shadow-xs`. */
@Composable
private fun SteerChip(summary: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .height(22.dp)
            .troupeShadow(TroupeTheme.shadows.xs, TroupeRadii.MdShape, fill = colors.muted)
            .border(TroupeHairline.Thin, colors.fieldBorder.copy(alpha = 0.4f), TroupeRadii.MdShape)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = "Steer: $summary"
                role = Role.Button
            }
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text("Steer", style = TroupeTheme.typography.button.copy(lineHeight = 20.sp), color = colors.foreground, maxLines = 1)
    }
}

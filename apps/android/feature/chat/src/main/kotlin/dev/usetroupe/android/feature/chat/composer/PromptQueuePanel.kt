package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/** The summary a queued row shows; an empty one names what it carries. */
fun queuedSummary(prompt: QueuedPrompt): String = prompt.summary.ifBlank { "Message with attachments" }

private const val READING = "Reading the chats you named…"

private val QueueShape = RoundedCornerShape(14.dp)

/** The queue card's heading (v2 `C4`): "Queued · sends when this turn ends", or the count when several wait. */
fun queueHeading(count: Int): String = if (count <= 1) "Queued" else "$count queued"

/**
 * The queue card above the live strip (v2 `C4`): "Queued · sends when this turn ends" with
 * "Send now", then one row per message with Edit and Remove at 40dp, numbered when several wait.
 * "Send now" stops the turn and sends the first prompt (`onSendNow`, `PromptQueuePanel.tsx`).
 * TalkBack can reorder rows.
 */
@Composable
internal fun PromptQueuePanel(queue: List<QueuedPrompt>, onEvent: (ComposerEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        modifier
            .fillMaxWidth()
            .testTag("queue-card")
            .troupeShadow(TroupeTheme.shadows.control, QueueShape, fill = colors.card)
            .semantics { contentDescription = "Queued messages" }
            .padding(vertical = 4.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 40.dp).padding(start = 14.dp, end = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "${queueHeading(queue.size)} · sends when this turn ends",
                style = type.caption,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            queue.firstOrNull { !it.reading }?.let { first ->
                ComposerButton(
                    onClick = { onEvent(ComposerEvent.SendQueuedNow(first.id)) },
                    style = ComposerButtonStyle.Ghost,
                    height = 36.dp,
                    horizontalPadding = 10.dp,
                    shape = RoundedCornerShape(8.dp),
                    contentColor = colors.foreground,
                    contentDescription = "Send next now: ${queuedSummary(first)}",
                ) { ButtonLabel("Send now") }
            }
        }
        Column(Modifier.weight(1f, fill = false).leastHeight(44.dp).heightIn(max = CardBodyMax).cardScroll()) {
            queue.forEachIndexed { index, prompt -> QueueRow(prompt, index, queue.size, waiting = queue.count { !it.reading }, onEvent) }
        }
    }
}

@Composable
private fun QueueRow(prompt: QueuedPrompt, index: Int, count: Int, waiting: Int, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val summary = queuedSummary(prompt)
    val moves = buildList {
        if (index in 1 until waiting) add(CustomAccessibilityAction("Move up") { onEvent(ComposerEvent.MoveQueued(index, index - 1)); true })
        if (index < waiting - 1) add(CustomAccessibilityAction("Move down") { onEvent(ComposerEvent.MoveQueued(index, index + 1)); true })
    }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .padding(start = 14.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (count > 1) {
            Text(
                "${index + 1}",
                style = TroupeTheme.typography.caption.copy(fontSize = 12.sp),
                color = colors.mutedForeground,
                modifier = Modifier.width(20.dp),
            )
        }
        Column(
            Modifier
                .weight(1f)
                .semantics(mergeDescendants = true) {
                    contentDescription = "Queued ${index + 1}: $summary" + if (prompt.reading) ", $READING" else ""
                    customActions = moves
                },
        ) {
            Text(
                summary,
                style = TroupeTheme.typography.row.copy(lineHeight = 20.sp),
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (prompt.reading) Text(READING, style = TroupeTheme.typography.caption, color = colors.mutedForeground, modifier = Modifier.padding(bottom = 4.dp))
        }
        if (prompt.textOnly) {
            SmallIconAction(TroupeIcons.Edit, "Edit: $summary", onClick = { onEvent(ComposerEvent.EditQueued(prompt.id)) }, box = 40.dp, iconSize = 17.dp)
        }
        SmallIconAction(TroupeIcons.X, "Remove from queue: $summary", onClick = { onEvent(ComposerEvent.RemoveQueued(prompt.id)) }, box = 40.dp, iconSize = 17.dp)
    }
}

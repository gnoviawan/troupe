package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/**
 * What stands in for the composer on a subagent that has no chat of its own (mockup
 * `d-subagent-detail`): "Part of Claude Code's turn · read only", and Stop while it runs. The
 * screen asks "Stop agent?" before [onStop] acts: a modal here would only cover the bar.
 */
@Composable
fun SubagentReadOnlyBar(
    agentName: String?,
    canStop: Boolean,
    stopping: Boolean,
    onStop: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(20.dp)
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 16.dp)
            .heightIn(min = 56.dp)
            .troupeShadow(TroupeTheme.shadows.control, shape, fill = colors.card)
            .padding(start = 16.dp, end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "Part of ${possessive(agentName ?: "the agent")} turn · read only",
            style = TroupeTheme.typography.row,
            color = colors.mutedForeground,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (canStop) {
            TroupeButton(
                text = if (stopping) "Stopping…" else "Stop",
                onClick = onStop,
                variant = TroupeButtonVariant.Secondary,
                enabled = !stopping,
            )
        }
    }
}

/** "Claude Code's", "the agent's". */
internal fun possessive(name: String): String = if (name.endsWith("s")) "$name'" else "$name's"

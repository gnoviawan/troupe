package dev.usetroupe.android.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.AgentWorkItem
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow

/**
 * A plain one-line summary of a tool call, thought, plan or agent error, used until the agent
 * work unit's rows are wired. It shows that the agent is doing something; it is not the PWA's
 * work row design.
 */
@Immutable
data class BasicWork(val label: String, val detail: String?, val error: Boolean = false) : AgentWorkItem

object WorkItems {
    fun of(item: TranscriptItem): AgentWorkItem = when (item) {
        is TranscriptItem.ToolCall -> BasicWork(
            label = item.title.ifBlank { item.kind.value.replaceFirstChar { it.uppercase() } },
            detail = buildString {
                append(item.status.value.replace('_', ' '))
                if (item.added > 0 || item.removed > 0) append(" · +${item.added} −${item.removed}")
            },
        )
        is TranscriptItem.Thought -> BasicWork(
            label = if (item.streaming) "Thinking" else "Thought",
            detail = item.text.lineSequence().firstOrNull { it.isNotBlank() }?.trim(),
        )
        is TranscriptItem.Plan -> BasicWork(
            label = "Plan",
            detail = "${item.entries.count { it.status.value == "completed" }} of ${item.entries.size} done",
        )
        is TranscriptItem.Error -> BasicWork(label = item.message, detail = item.providerCode, error = true)
        else -> BasicWork(label = item.key, detail = null)
    }
}

@Composable
fun BasicWorkRow(row: TranscriptRow.AgentWork) {
    val work = row.work as? BasicWork ?: return
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .padding(vertical = 6.dp)
            .semantics { contentDescription = listOfNotNull(work.label, work.detail).joinToString(", ") },
    ) {
        Text(
            text = work.label,
            style = type.caption.copy(fontWeight = FontWeight.Medium),
            color = if (work.error) colors.destructive else colors.foreground,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        work.detail?.takeIf { it.isNotBlank() }?.let {
            Text(text = it, style = type.caption, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.describeToolCall
import dev.usetroupe.android.feature.chat.work.formatTurnDuration
import dev.usetroupe.android.feature.chat.work.toolCallChangedPaths

/** What a finished turn folds to (v2 `.worked`): its time, the files it changed and their lines. */
data class WorkedSummary(val duration: String?, val files: Int, val added: Int, val removed: Int)

private val FILE_CHANGING_KINDS = setOf("edit", "delete", "move")

/** Sums a turn's calls: distinct paths of the calls that changed files, and their diff counts. */
fun workedSummary(durationMs: Long?, calls: List<WorkToolCall>): WorkedSummary {
    val paths = LinkedHashSet<String>()
    var added = 0
    var removed = 0
    for (call in calls) {
        if (call.status == ToolCallStatus.Failed) continue
        val changes = call.kind?.value in FILE_CHANGING_KINDS || call.diffStat != null || call.content.any { it is ToolCallContent.Diff }
        if (!changes) continue
        paths += toolCallChangedPaths(call)
        describeToolCall(call).diffStat?.let {
            added += it.added
            removed += it.removed
        }
    }
    return WorkedSummary(formatTurnDuration(durationMs), paths.size, added, removed)
}

/** The plain words of the line, as a screen reader and a test read them: "Worked 1m 12s · 2 files +13 −1". */
fun workedWords(summary: WorkedSummary): String = buildString {
    append("Worked")
    summary.duration?.let { append(' ').append(it) }
    if (summary.files > 0) append(" · ").append(summary.files).append(if (summary.files == 1) " file" else " files")
    if (summary.added > 0 || summary.removed > 0) append(" +").append(summary.added).append(" −").append(summary.removed)
}

@Composable
private fun workedText(summary: WorkedSummary): AnnotatedString {
    val colors = TroupeTheme.colors
    return buildAnnotatedString {
        append("Worked")
        summary.duration?.let { append(' ').append(it) }
        if (summary.files > 0) {
            append(' ')
            withStyle(SpanStyle(color = colors.mutedForeground.copy(alpha = colors.mutedForeground.alpha * 0.5f))) { append('·') }
            append(' ').append("${summary.files} ${if (summary.files == 1) "file" else "files"}")
        }
        if (summary.added > 0 || summary.removed > 0) {
            append(' ')
            withStyle(SpanStyle(color = colors.success)) { append("+${summary.added}") }
            append(' ')
            withStyle(SpanStyle(color = colors.destructive)) { append("−${summary.removed}") }
        }
    }
}

/**
 * A finished turn folded to one muted row (v2 `E1`, `.worked`): a chevron, then
 * "Worked 1m 12s · 2 files +13 −1" in tabular figures. A tap opens the turn's steps in place.
 */
@Composable
fun WorkedLine(summary: WorkedSummary, onToggle: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val text = workedText(summary)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = WorkedTapHeight)
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, role = Role.Button, onClick = onToggle)
            .semantics(mergeDescendants = true) { stateDescription = "Collapsed" },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        Text(
            text = text,
            style = TroupeTheme.typography.row.copy(fontFeatureSettings = "tnum"),
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** The row draws 32dp tall like v2's `.worked`; the tap target keeps the turn header's 48dp. */
private val WorkedTapHeight = 48.dp

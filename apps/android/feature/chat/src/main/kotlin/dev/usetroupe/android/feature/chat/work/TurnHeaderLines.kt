package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/** What a turn's header has room for beside its time. */
internal data class HeaderFit(val shortFailure: Boolean, val trailing: Boolean)

/**
 * What gives way in a header [width] wide so that its [time] never does: first a trailing text that
 * is [trailingOptional] ("no changes"), then the word "steps" in [failure]. Widths are in px and
 * include the gap before each part.
 */
internal fun headerFit(width: Int, time: Int, failure: Int, trailing: Int, trailingOptional: Boolean): HeaderFit = when {
    time + failure + trailing <= width -> HeaderFit(shortFailure = false, trailing = true)
    trailingOptional && time + failure <= width -> HeaderFit(shortFailure = false, trailing = false)
    else -> HeaderFit(shortFailure = true, trailing = !trailingOptional)
}

/**
 * The words of a turn's header: [time] and the failed steps on one line, [summary] under it, and
 * [trailing] on the right. [headerFit] decides what shows; a screen reader hears all of it.
 */
@Composable
internal fun TurnHeaderLines(
    failures: Int,
    trailingOptional: Boolean,
    time: @Composable () -> Unit,
    summary: @Composable () -> Unit,
    trailing: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val full = @Composable { if (failures > 0) FailureWords(failedStepsLabel(failures)) }
    val short = @Composable { if (failures > 0) FailureWords(failedShortLabel(failures), Modifier.clearAndSetSemantics {}) }
    Layout(contents = listOf(time, full, short, summary, trailing), modifier = modifier) { (times, fulls, shorts, summaries, trailings), constraints ->
        val gap = 6.dp.roundToPx()
        val width = constraints.maxWidth
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        fun upTo(room: Int) = loose.copy(maxWidth = room.coerceAtLeast(0))

        val end = trailings.firstOrNull()?.measure(loose)
        val endRoom = end?.let { it.width + 8.dp.roundToPx() } ?: 0
        val timeText = times.first().measure(upTo(width - if (trailingOptional) 0 else endRoom))
        // Measured also where the short words take its place: one that is only asked for its width can lay out again without end.
        val fullText = fulls.firstOrNull()?.measure(loose)
        val fit = headerFit(width, timeText.width, fullText?.let { it.width + gap } ?: 0, endRoom, trailingOptional)
        val room = width - if (fit.trailing) endRoom else 0
        val failure = if (fit.shortFailure) shorts.firstOrNull()?.measure(upTo(room - timeText.width - gap)) else fullText
        val under = summaries.firstOrNull()?.measure(upTo(room))

        val line = maxOf(timeText.height, failure?.height ?: 0)
        val lines = line + (under?.height ?: 0)
        val height = maxOf(lines, end?.takeIf { fit.trailing }?.height ?: 0, constraints.minHeight)
        layout(width, height) {
            val top = (height - lines) / 2
            timeText.placeRelative(0, top + (line - timeText.height) / 2)
            failure?.placeRelative(timeText.width + gap, top + (line - failure.height) / 2)
            under?.placeRelative(0, top + line)
            if (fit.trailing) end?.placeRelative(width - end.width, (height - end.height) / 2)
        }
    }
}

/** "· 20 steps failed" with its red dot. */
@Composable
private fun FailureWords(text: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("·", style = TroupeTheme.typography.row, color = colors.mutedForeground)
        Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
        Text(
            text,
            style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
            color = colors.destructive,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

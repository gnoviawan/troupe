package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.feature.chat.work.WorkDock
import dev.usetroupe.android.feature.chat.work.WorkLineRow

/**
 * The one thing on top of the input, the first of these: what the agent waits on ([asks]), a turn that failed or a
 * usage limit, the messages that wait, the line that says what runs. What stands behind a request, a failure or a
 * limit is a row over it, one tap away.
 */
internal fun composerTray(
    state: ComposerUiState,
    asks: (@Composable () -> Unit)?,
    work: WorkDock?,
    onEvent: (ComposerEvent) -> Unit,
): (@Composable () -> Unit)? {
    val failure = state.notice as? ComposerNotice.TurnError
    val limit = state.notice as? ComposerNotice.Limit
    val waits = state.queue.size
    val typing = !state.draft.isBlank
    return when {
        asks != null -> ({
            InFront(
                behind = {
                    failure?.let { FailureRow(it) { onEvent(ComposerEvent.ToggleErrorDetails) } }
                    BehindRow(waits, work, onEvent)
                },
                keepsFirst = failure != null,
                front = asks,
            )
        })
        failure != null -> ({ InFront(behind = { BehindRow(waits, work, onEvent) }) { FailureTray(failure, onEvent, typing) } })
        limit != null -> ({ InFront(behind = { BehindRow(waits, work, onEvent) }) { LimitTray(limit, onEvent) } })
        waits > 0 -> ({ QueueTray(state.queue, steer = state.canSteer, enabled = state.enabled, work, onEvent) })
        work != null -> ({ WorkLineRow(work.line, work.onOpen, Modifier.hairlineBottom(TroupeTheme.colors.border)) })
        else -> null
    }
}

/** The messages that wait at the start, what the turn changed so far at the end. Nothing when there is neither. */
@Composable
private fun BehindRow(waits: Int, work: WorkDock?, onEvent: (ComposerEvent) -> Unit) {
    val rest = work?.rest
    if (waits == 0 && rest == null) return
    Row(Modifier.fillMaxWidth().hairlineBottom(TroupeTheme.colors.border).testTag("tray-behind"), verticalAlignment = Alignment.CenterVertically) {
        if (waits > 0) RowOver("$waits queued", Modifier.weight(1f)) { onEvent(ComposerEvent.ShowQueue) }
        if (work != null && rest != null) WorkLineRow(rest, work.onOpen, Modifier.weight(if (waits > 0) 1.15f else 1f))
    }
}

/** Why the last thing did not work, while a request stands in front of it. */
@Composable
private fun FailureRow(failure: ComposerNotice.TurnError, onOpen: () -> Unit) =
    RowOver(failure.title, Modifier.fillMaxWidth().hairlineBottom(TroupeTheme.colors.border).testTag("tray-failure"), dot = TroupeTheme.colors.destructive, onClick = onOpen)

/** A row of the tray that opens what it names. Its words fade only when they do not fit. */
@Composable
internal fun RowOver(text: String, modifier: Modifier = Modifier, dot: Color? = null, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .heightIn(min = TroupeLayout.RowOneLine)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .pressFill()
            .padding(start = TroupeLayout.RaisedInset, end = TroupeLayout.RaisedEnd, top = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (dot != null) Box(Modifier.size(7.dp).background(dot, TroupeRadii.Full))
        var cut by remember(text) { mutableStateOf(false) }
        Text(
            text,
            style = TroupeTheme.typography.control,
            color = colors.foreground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Clip,
            onTextLayout = { cut = it.hasVisualOverflow },
            modifier = Modifier.weight(1f).then(if (cut) Modifier.fadeEnd() else Modifier),
        )
        Icon(TroupeIcons.ChevronUp, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
    }
}

/**
 * [front] takes the room it needs, and the rows of [behind] stand over it, the first one last to leave. With
 * [keepsFirst] that one leaves only when [front] could not show the least of itself beside it.
 */
@Composable
private fun InFront(behind: @Composable () -> Unit, keepsFirst: Boolean = false, front: @Composable () -> Unit) =
    Layout(contents = listOf(behind, { Box(propagateMinConstraints = true) { front() } }), measurePolicy = InFrontPolicy(keepsFirst))

private data class InFrontPolicy(val keepsFirst: Boolean) : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (behind, fronts) = measurables
        val width = constraints.maxWidth
        // Measured also without the room: a part that is asked for its height and left alone keeps the layout from settling.
        val over = behind.map { it.measure(Constraints(width, width, 0, MAX_ROOM)) }
        val room = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        val beside = room - if (keepsFirst) over.first().height else 0
        val front = fronts.single().measure(Constraints(width, width, 0, if (fronts.single().minIntrinsicHeight(width) <= beside) beside else room))
        var left = room - front.height
        val rows = over.takeWhile { row -> (row.height <= left).also { if (it) left -= row.height } }
        return layout(width, rows.sumOf { it.height } + front.height) {
            var y = 0
            (rows + front).forEach {
                it.placeRelative(0, y)
                y += it.height
            }
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int =
        measurables[1].single().minIntrinsicHeight(width)
}

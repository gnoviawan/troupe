package dev.usetroupe.android.feature.chat.work

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.core.model.BackgroundCommandState
import androidx.compose.foundation.shape.RoundedCornerShape

/** A segment's corner mark (`StatusMarkKind`, `StatusChip.tsx:135-171`). */
enum class StatusMark { Spinner, Failed, New }

/** What one rail segment shows (`SegmentView`, `ChatStatusChips.tsx:78-85`). */
data class RailSegment(val kind: StatusKind, val label: String, val count: Int, val mark: StatusMark?)

/**
 * The segments present, top to bottom, with their accessible labels and marks
 * (`ChatStatusChips.tsx:440-487`). Changes also stays while its sheet is open, even at 0 rows.
 */
fun railSegments(rail: StatusRailUiState, openSheet: StatusKind?): List<RailSegment> {
    val counts = countSubagents(rail.subagents.map { it.status })
    val waitingLabel = subagentWaitingLabel(rail.waitingBackground)
    val running = rail.backgroundCommands.count { it.state == BackgroundCommandState.Running }
    val ended = rail.backgroundCommands.size - running
    val changes = rail.changes
    val changeCount = if (changes.hidden) 0 else changes.files.size
    val changesWords = plural(changeCount, "changed file")
    val segments = ArrayList<RailSegment>()
    if (rail.subagents.isNotEmpty()) {
        segments += RailSegment(
            kind = StatusKind.Subagents,
            label = "Subagents: " + listOfNotNull(subagentCountSummary(counts), waitingLabel?.lowercase())
                .filter { it.isNotEmpty() }
                .joinToString("; "),
            count = rail.subagents.size,
            mark = when {
                counts.running > 0 -> StatusMark.Spinner
                counts.failed > 0 -> StatusMark.Failed
                else -> null
            },
        )
    }
    if (rail.backgroundCommands.isNotEmpty()) {
        segments += RailSegment(
            kind = StatusKind.Background,
            label = "Background commands: ${backgroundSummary(running, ended)}",
            count = rail.backgroundCommands.size,
            mark = if (running > 0) StatusMark.Spinner else null,
        )
    }
    if (!changes.hidden && (changeCount > 0 || openSheet == StatusKind.Changes)) {
        segments += RailSegment(
            kind = StatusKind.Changes,
            label = "Changes: $changesWords" + when {
                changes.gitFailed -> ", Git status failed"
                changes.hasNew -> ", new changes"
                else -> ""
            },
            count = changeCount,
            mark = when {
                changes.gitFailed -> StatusMark.Failed
                changes.hasNew -> StatusMark.New
                else -> null
            },
        )
    }
    return segments
}

/** What the live region says while the rail shows (`liveStatus`, `ChatStatusChips.tsx:378-388`). */
fun railLiveStatus(rail: StatusRailUiState): String {
    val counts = countSubagents(rail.subagents.map { it.status })
    val running = rail.backgroundCommands.count { it.state == BackgroundCommandState.Running }
    return listOfNotNull(
        if (rail.subagents.isNotEmpty()) subagentWaitingLabel(rail.waitingBackground) ?: "Subagents: ${subagentCountSummary(counts)}" else null,
        backgroundHint(running),
    ).joinToString(". ")
}

private fun StatusKind.icon(): ImageVector = when (this) {
    StatusKind.Subagents -> TroupeIcons.Bot
    StatusKind.Background -> TroupeIcons.TerminalSquare
    StatusKind.Changes -> TroupeIcons.FileDiff
}

private val RailShape = RoundedCornerShape(16.dp)
private val SegmentShape = RoundedCornerShape(14.dp)

/**
 * The status rail: a 60dp column, radius 16, `rail-fill` with the rail shadow, floating 12dp from
 * the right under the plan bar. Each segment owns a 44dp slot around its 28dp pill; a 40dp hairline
 * separates them. Fades and scales from 0.97 in 150ms, out in 120ms (`StatusChip.tsx:32-240`).
 */
@Composable
fun StatusRail(
    segments: List<RailSegment>,
    openSheet: StatusKind?,
    onOpen: (StatusKind) -> Unit,
    modifier: Modifier = Modifier,
    hidden: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val inMs = if (reduced) 0 else TroupeDurations.QUICK
    val outMs = if (reduced) 0 else 120
    AnimatedVisibility(
        visible = !hidden && segments.isNotEmpty(),
        modifier = modifier,
        enter = fadeIn(tween(inMs, easing = TroupeEasing.SmoothOut)) +
            (if (reduced) fadeIn(tween(0)) else scaleIn(tween(inMs, easing = TroupeEasing.SmoothOut), initialScale = 0.97f)),
        exit = fadeOut(tween(outMs, easing = TroupeEasing.SmoothOut)) +
            (if (reduced) fadeOut(tween(0)) else scaleOut(tween(outMs, easing = TroupeEasing.SmoothOut), targetScale = 0.97f)),
    ) {
        Column(
            Modifier
                .testTag("rail")
                .width(60.dp)
                .troupeShadow(TroupeTheme.shadows.rail, RailShape, fill = colors.railFill)
                .padding(2.dp)
                .semantics { contentDescription = "Session status" },
        ) {
            segments.forEachIndexed { index, segment ->
                if (index > 0) {
                    Box(
                        Modifier
                            .align(Alignment.CenterHorizontally)
                            .padding(vertical = 1.dp)
                            .width(40.dp)
                            .height(0.5.dp)
                            .background(colors.railEdge),
                    )
                }
                RailSegmentButton(segment, open = openSheet == segment.kind, onClick = { onOpen(segment.kind) })
            }
        }
    }
}

/** The parity harness tag of a rail segment (`tools/parity-android/screens.ts`). */
private val StatusKind.parityTag: String
    get() = when (this) {
        StatusKind.Subagents -> "rail-subagents"
        StatusKind.Background -> "rail-background"
        StatusKind.Changes -> "rail-changes"
    }

@Composable
private fun RailSegmentButton(segment: RailSegment, open: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        when {
            open || pressed -> colors.railSegmentActive
            else -> colors.railSegmentActive.copy(alpha = 0f)
        },
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "rail-segment",
    )
    // The 44dp slot is the hit area; the 28dp pill sits in its middle.
    Box(
        Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = segment.label
                stateDescription = if (open) "Open" else "Closed"
            },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .testTag(segment.kind.parityTag)
                .fillMaxWidth()
                .height(28.dp)
                .background(fill, SegmentShape)
                .then(if (open) Modifier.border(0.5.dp, colors.railEdge, SegmentShape) else Modifier)
                .padding(horizontal = if (segment.count > 99) 2.dp else 4.dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                segment.kind.icon(),
                contentDescription = null,
                tint = if (open) colors.foreground else colors.mutedForeground,
                modifier = Modifier.size(14.dp),
            )
            Text(
                text = if (segment.count > 99) "99+" else segment.count.toString(),
                style = TroupeTheme.typography.numeric.copy(letterSpacing = if (segment.count > 99) (-0.03).sp * 15 else 0.sp),
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Clip,
                modifier = Modifier.padding(start = 3.dp),
            )
            val mark = segment.mark
            if (mark != null) {
                Box(Modifier.padding(start = 3.dp).size(10.dp), contentAlignment = Alignment.Center) {
                    when (mark) {
                        StatusMark.Spinner -> CometSpinner(size = 10.dp)
                        StatusMark.Failed -> Box(Modifier.size(6.dp).background(colors.destructive, RoundedCornerShape(50)))
                        StatusMark.New -> Box(Modifier.size(6.dp).background(colors.primaryFill, RoundedCornerShape(50)))
                    }
                }
            }
        }
    }
}

/** A sheet's header line: min 32dp, 10dp sides, 4dp below, 15 muted (`StatusChipPanelHeader`). */
@Composable
internal fun StatusPanelHeader(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.row,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 10.dp)
            .padding(top = 4.dp, bottom = 4.dp),
    )
}

/** A sheet's note: 10dp sides, 4dp above and below (`StatusChipPanelNote`). */
@Composable
internal fun StatusPanelNote(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.row,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 4.dp),
    )
}

/** Transparent until pressed, then `foreground` at [alpha] (rows on the popover). */
@Composable
internal fun pressFill(interaction: MutableInteractionSource, alpha: Float = 0.06f): Color {
    val pressed by interaction.collectIsPressedAsState()
    return if (pressed) TroupeTheme.colors.foreground.copy(alpha = alpha) else Color.Transparent
}

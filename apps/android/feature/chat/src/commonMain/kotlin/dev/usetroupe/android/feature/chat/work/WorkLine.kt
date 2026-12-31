package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.pressFill

/** How the [WorkLine] stands: something runs, a step failed, or nothing runs and it says what there is to look at. */
enum class WorkTone { Running, Failed, Quiet }

/**
 * The one line on top of the input (mockup `c-work`): what runs, since when, and how much it changed. It has no
 * clock in it, so it is equal to itself from one second to the next.
 */
@Immutable
data class WorkLine(
    /** "Step 3 of 6", "Running tests", "bun run lint failed", "3 files changed". */
    val text: String,
    val tone: WorkTone = WorkTone.Running,
    val sinceMs: Long? = null,
    val files: Int = 0,
    val added: Int = 0,
    val removed: Int = 0,
    /** Subagents at work now. */
    val subagents: Int = 0,
    /** The tab of the Work sheet that explains it. */
    val tab: WorkTab = WorkTab.Changes,
) {
    /** One sentence for a screen reader. */
    val label: String
        get() = listOfNotNull(
            text,
            plural(subagents, "subagent").takeIf { subagents > 0 && tone != WorkTone.Quiet },
            changedFiles(files).takeIf { files > 0 && tone != WorkTone.Quiet },
        ).joinToString(", ")
}

private fun changedFiles(count: Int) = "${plural(count, "file")} changed"

/**
 * The line for this chat. After the turn it stays as long as the Work sheet has something to show, because it is the
 * way into that sheet. It counts the files of the chat, as that sheet does, also while a turn runs. Null when there is
 * nothing to say.
 */
fun ChatWorkUiState.workLine(): WorkLine? {
    val turn = working.takeIf { status is StripStatus.Working }
    val listed = listed()
    val agents = runningSubagents()
    val commands = runningCommands()
    val tab = when {
        agents > 0 -> WorkTab.Subagents
        commands > 0 -> WorkTab.Background
        listed.isNotEmpty() -> WorkTab.Changes
        subagents.isNotEmpty() -> WorkTab.Subagents
        background.isNotEmpty() -> WorkTab.Background
        else -> WorkTab.Changes
    }
    val line = WorkLine("", files = listed.size, added = listed.sumOf { it.added }, removed = listed.sumOf { it.removed }, subagents = agents, tab = tab)
    return when (val now = status) {
        is StripStatus.Working -> line.copy(text = turn?.text ?: now.text, sinceMs = turn?.sinceMs ?: now.sinceMs)
        is StripStatus.Failed -> line.copy(text = now.text, tone = WorkTone.Failed)
        StripStatus.Idle -> when {
            agents > 0 -> line.copy(text = "Subagents working")
            commands > 0 -> line.copy(text = "${plural(commands, "command")} running")
            else -> restLine()
        }
    }
}

/** What there is to look at in the Work sheet, whatever runs: the way in while something else stands over the input. */
fun ChatWorkUiState.restLine(): WorkLine? {
    val listed = listed()
    val agents = runningSubagents()
    val commands = runningCommands()
    val steps = planProgress(plan)
    return when {
        listed.isNotEmpty() -> WorkLine(changedFiles(listed.size), WorkTone.Quiet, files = listed.size, added = listed.sumOf { it.added }, removed = listed.sumOf { it.removed })
        agents > 0 -> WorkLine(plural(agents, "subagent"), WorkTone.Quiet, tab = WorkTab.Subagents)
        commands > 0 -> WorkLine("${plural(commands, "command")} running", WorkTone.Quiet, tab = WorkTab.Background)
        steps != null -> WorkLine("Plan: ${planWords(steps).lowercase()}", WorkTone.Quiet)
        subagents.isNotEmpty() -> WorkLine(plural(subagents.size, "subagent"), WorkTone.Quiet, tab = WorkTab.Subagents)
        background.isNotEmpty() -> WorkLine(plural(background.size, "command"), WorkTone.Quiet, tab = WorkTab.Background)
        else -> null
    }
}

private fun ChatWorkUiState.listed(): List<ChangedFile> = if (changes.hidden) emptyList() else changes.files

private fun ChatWorkUiState.runningSubagents(): Int = subagents.count { it.status == SubagentStatus.Running }

private fun ChatWorkUiState.runningCommands(): Int = background.count { it.outcome() == CommandOutcome.Running }

/** What [ChatWorkScreen] hands to the input under it: the [line] it draws, the [rest] behind a request or a failure, and the tab a tap opens. */
@Immutable
data class WorkDock(val line: WorkLine, val rest: WorkLine?, val onOpen: (WorkTab) -> Unit)

/**
 * The [WorkLine] as one button that opens Work. The words fade at their end and never push the rest away. When they get
 * less than 120dp, the others leave: first the word "files", then the time, the subagents and the counts.
 */
@Composable
internal fun WorkLineRow(line: WorkLine, onOpen: (WorkTab) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val quiet = TroupeTheme.typography.control.copy(fontWeight = FontWeight.Normal, fontFeatureSettings = INTER_NUMERIC_FEATURES)
    Layout(
        contents = listOf(
            {
                when (line.tone) {
                    WorkTone.Running -> TroupeSpinner(size = 12.dp)
                    WorkTone.Failed -> Box(Modifier.size(7.dp).background(colors.destructive, TroupeRadii.Full))
                    WorkTone.Quiet -> Unit
                }
            },
            {
                Text(
                    line.text,
                    style = if (line.tone == WorkTone.Quiet) quiet else TroupeTheme.typography.control,
                    color = if (line.tone == WorkTone.Quiet) colors.secondaryForeground else colors.foreground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Clip,
                    modifier = Modifier.fadeEnd(FADE),
                )
            },
            { line.sinceMs?.let { WorkTime(it, quiet) } },
            {
                if (line.subagents > 0 && line.tone != WorkTone.Quiet) {
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(TroupeIcons.Bot, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(15.dp))
                        Text("${line.subagents}", style = quiet, color = colors.secondaryForeground, maxLines = 1)
                    }
                }
            },
            {
                // Beside the subagents the counts are enough.
                if (line.files > 0 && line.tone != WorkTone.Quiet && line.subagents == 0) {
                    Text(plural(line.files, "file"), style = quiet, color = colors.secondaryForeground, maxLines = 1, softWrap = false)
                }
            },
            { diffStatText(line.added, line.removed)?.let { Text(it, style = quiet, maxLines = 1, softWrap = false) } },
            { Icon(TroupeIcons.ChevronUp, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp)) },
        ),
        modifier = modifier
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Open work") { onOpen(line.tab) }
            .pressFill()
            .testTag("work-line")
            .semantics(mergeDescendants = true) {
                contentDescription = line.label
                liveRegion = LiveRegionMode.Polite
            },
        measurePolicy = WorkLinePolicy,
    )
}

/** The only part of the line that reads the clock. */
@Composable
private fun WorkTime(sinceMs: Long, style: TextStyle) {
    val now = LocalWorkEnvironment.current.nowMs
    if (now >= sinceMs) Text(formatStepDuration(now - sinceMs), style = style, color = TroupeTheme.colors.mutedForeground, maxLines = 1, softWrap = false)
}

private val FADE = 24.dp

private object WorkLinePolicy : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val width = constraints.maxWidth
        val loose = Constraints()
        val (marks, words, times, agents, files) = measurables
        val counts = measurables[5].firstOrNull()?.measure(loose)
        val mark = marks.firstOrNull()?.measure(loose)
        val time = times.firstOrNull()?.measure(loose)
        val agent = agents.firstOrNull()?.measure(loose)
        val file = files.firstOrNull()?.measure(loose)
        val chevron = measurables[6].single().measure(loose)
        val gap = 8.dp.roundToPx()
        val near = 4.dp.roundToPx()
        val wide = 16.dp.roundToPx()
        val start = TroupeLayout.RaisedInset.roundToPx()
        val chevronEnd = 14.dp.roundToPx()
        val textStart = if (mark == null) start else start + 12.dp.roundToPx() + gap
        val free = width - textStart - chevronEnd - chevron.width - wide
        val text = words.single()
        val natural = text.maxIntrinsicWidth(Constraints.Infinity)
        val least = natural.coerceAtMost(120.dp.roundToPx())

        val shown = mutableListOf<Placeable?>(time, agent, file, counts)
        fun taken() = shown.sumOf { if (it == null) 0 else it.width + if (it === file && counts != null) near else if (it === agent) wide else gap }
        // The word goes first and the counts last.
        for (i in listOf(2, 0, 1, 3)) if (free - taken() < least) shown[i] = null
        val room = (free - taken()).coerceAtLeast(0)
        // With room for all of it, the part that fades is past its last letter.
        val line = text.measure(Constraints.fixedWidth(if (natural <= room) natural + FADE.roundToPx() else room))
        val said = minOf(natural, room)
        val tallest = maxOf(line.height, chevron.height, listOfNotNull(time, agent, file, counts).maxOfOrNull { it.height } ?: 0)
        val height = maxOf(TroupeLayout.RowOneLine.roundToPx(), tallest + 2 * near)
        return layout(width, height) {
            fun middle(of: Int) = (height - of) / 2
            mark?.placeRelative(start + (12.dp.roundToPx() - mark.width) / 2, middle(mark.height))
            line.placeRelative(textStart, middle(line.height))
            shown[0]?.let { it.placeRelative(textStart + said + gap, middle(it.height)) }
            var end = width - chevronEnd
            chevron.placeRelative(end - chevron.width, middle(chevron.height))
            end -= chevron.width + wide
            shown[3]?.let {
                it.placeRelative(end - it.width, middle(it.height))
                end -= it.width + if (shown[2] != null) near else wide
            }
            shown[2]?.let {
                it.placeRelative(end - it.width, middle(it.height))
                end -= it.width + wide
            }
            shown[1]?.let { it.placeRelative(end - it.width, middle(it.height)) }
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int =
        maxOf(TroupeLayout.RowOneLine.roundToPx(), (measurables.flatten().maxOfOrNull { it.minIntrinsicHeight(Constraints.Infinity) } ?: 0) + 8.dp.roundToPx())
}

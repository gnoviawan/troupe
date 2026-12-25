package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.feature.chat.transcript.ChatGutter
import dev.usetroupe.android.feature.chat.transcript.ListTop
import dev.usetroupe.android.feature.chat.transcript.LocalTranscriptPlace
import dev.usetroupe.android.feature.chat.transcript.StickyHeader
import dev.usetroupe.android.feature.chat.transcript.WorkedLine
import dev.usetroupe.android.feature.chat.transcript.skipTop
import dev.usetroupe.android.feature.chat.transcript.stickToListTop
import dev.usetroupe.android.feature.chat.transcript.workedSummary

/** How a narration message between steps draws (`ChatMessage showHeader={false}`). */
typealias NarrationContent = @Composable (message: WorkMessage, isLast: Boolean) -> Unit

/**
 * Plain narration: the message's text at the reply size. The transcript unit passes its own
 * markdown renderer instead.
 */
val PlainNarration: NarrationContent = { message, _ ->
    Text(
        text = agentText(message),
        style = TroupeTheme.typography.body,
        color = TroupeTheme.colors.foreground,
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
    )
}

/** A step row's height: 36dp when it only reads, 48dp when it is a tap target. */
private val StepRowHeight = 36.dp
private val StepTapHeight = 48.dp

/**
 * One row of the work the transcript draws: a turn's activity, a top-level tool card, or a
 * top-level thought group (`ChatMessageList.tsx:340-375`). Messages and dividers belong to the
 * transcript unit and draw nothing here.
 */
@Composable
fun WorkRow(
    item: TurnTimelineItem,
    parentTurn: ParentTurn,
    modifier: Modifier = Modifier,
    statusLine: String? = null,
    narration: NarrationContent = PlainNarration,
    stopped: Boolean = false,
) {
    when (item) {
        is TurnActivityItem -> TurnActivity(item, parentTurn, modifier, statusLine, narration, stopped)
        is TimelineItem.Tool -> ToolCallCard(item.tool, modifier)
        is TimelineItem.ThoughtGroup -> ThoughtGroup(item.messages, isLiveTail = false, modifier = modifier)
        else -> Unit
    }
}

/**
 * A turn's work (mockup `chat-working`, `d-long-turn`). Live, it reads "Working for 1m 12s" over one
 * sentence per step, the running one with a spinner and a live timer. Once the reply is there it
 * folds to "Worked for 4m 10s" over the turn's summary, also when a step failed ([TurnFold]); opened,
 * runs of one kind fold into one row, and a failed step is a card that says what failed and offers
 * Retry and "Ask <agent> to fix". While its steps scroll by, its header stays at the list's top.
 */
@Composable
fun TurnActivity(
    item: TurnActivityItem,
    parentTurn: ParentTurn,
    modifier: Modifier = Modifier,
    statusLine: String? = null,
    narration: NarrationContent = PlainNarration,
    stopped: Boolean = false,
) {
    val place = LocalTranscriptPlace.current
    val fold = rememberSaveable(item.key, saver = TurnFold.Saver) { TurnFold() }
    fold.update(item.active, turnOpensItself(item, parentTurn)) { place?.atLiveEdge ?: true }
    val open = fold.open
    val asLive = fold.asLive
    val lines = remember(item.items, item.active, stopped, asLive) { stepLines(item.items, item.active, stopped, asLive) }
    val failures = remember(item.items, item.active) { if (item.active) 0 else failedSteps(item.items) }
    var stepLimit by rememberSaveable(item.items.firstOrNull()?.key ?: "") { mutableIntStateOf(TURN_STEP_WINDOW) }
    val calls = remember(item.items) { item.items.mapNotNull { (it as? TimelineItem.Tool)?.tool?.takeUnless { tool -> tool.planTool } } }
    val summary = remember(calls) { summarizeToolActivity(calls) }
    val worked = remember(calls, item.durationMs) { workedSummary(item.durationMs, calls) }
    val collapse = rememberCollapseState(open)
    val header = remember(item.key) { StickyHeader() }
    header.onFold(open, headTop = with(LocalDensity.current) { (ListTop + TurnPadding).roundToPx() })
    if (open && place != null) DisposableEffect(place, item.key) { onDispose { place.headerGone(item.key) } }

    Column(modifier.fillMaxWidth().padding(vertical = TurnPadding)) {
        if (!open && !item.active && failures == 0) {
            WorkedLine(worked, onToggle = fold::toggle)
        } else {
            TurnHeader(
                item = item,
                open = open,
                failures = failures,
                summary = summary,
                statusLine = statusLine,
                onToggle = {
                    if (header.shift > 0) place?.bringToTop(item.key, live = item.active)
                    fold.toggle()
                },
                modifier = if (open && place != null) {
                    Modifier.stickToListTop(item.key, header, place, TroupeTheme.colors.terminalBg, ChatGutter)
                } else {
                    Modifier
                },
            )
        }
        val pinned = lines.filterIsInstance<SubagentLine>()
        if (!open && collapse.isFolded && pinned.isNotEmpty()) {
            Column(Modifier.fillMaxWidth().padding(start = 2.dp)) {
                for (group in pinned) key(group.key) { SubagentGroup(group.calls, parentTurn) }
            }
        }
        ChatCollapse(collapse) {
            Column(Modifier.skipTop { header.skipped }.fillMaxWidth().padding(start = 2.dp, bottom = 4.dp)) {
                val following = Snapshot.withoutReadObservation { place?.atLiveEdge ?: true }
                val hidden = fold.hiddenSteps(lines.size, stepLimit, following)
                if (hidden > 0) {
                    Text(
                        text = showEarlierLabel(hidden),
                        style = TroupeTheme.typography.row,
                        color = TroupeTheme.colors.mutedForeground,
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = StepTapHeight)
                            .clickable(role = Role.Button) { stepLimit += TURN_STEP_PAGE }
                            .padding(vertical = 12.dp),
                    )
                }
                lines.drop(hidden).forEachIndexed { index, line ->
                    val last = item.active && index == lines.size - hidden - 1
                    key(line.key) { StepRow(line, last, parentTurn, narration) }
                }
            }
        }
        if (stopped && !item.active) StoppedNotice()
    }
}

/** The space above and below a turn. */
private val TurnPadding = 2.dp

/** v2 `C6`: the muted line under a turn the user stopped. */
const val STOPPED_NOTICE = "You stopped this turn. Changes so far are kept."

@Composable
private fun StoppedNotice() {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().padding(top = 4.dp, bottom = 4.dp).semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Icon(TroupeIcons.Stop, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.padding(top = 4.dp).size(16.dp))
        Text(STOPPED_NOTICE, style = TroupeTheme.typography.row, color = colors.mutedForeground)
    }
}

/**
 * "Working for 1m 12s", "Worked for 1m 40s · 1 step failed", or folded "Worked for 4m 10s" over the
 * turn's summary, with the turn's `+a −b` (or "no changes") in a lane on the right.
 */
@Composable
private fun TurnHeader(
    item: TurnActivityItem,
    open: Boolean,
    failures: Int,
    summary: ToolActivitySummary?,
    statusLine: String?,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val env = LocalWorkEnvironment.current
    val label = turnHeaderLabel(item.active, item.startedAt, item.durationMs, env.nowMs, statusLine)
    val folded = !open && !item.active
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = StepTapHeight)
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, role = Role.Button, onClick = onToggle)
            .semantics(mergeDescendants = true) { stateDescription = if (open) "Expanded" else "Collapsed" },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        DisclosureChevron(open, size = 16.dp, tint = colors.mutedForeground, icon = TroupeIcons.ChevronRight)
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                ThinkingLabel(
                    text = label,
                    shimmer = item.active,
                    style = TroupeTheme.typography.row.copy(fontWeight = if (folded) FontWeight.Medium else FontWeight.Normal),
                    settledColor = if (folded) colors.foreground else colors.mutedForeground,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (failures > 0 && !item.active) {
                    Text("·", style = TroupeTheme.typography.row, color = colors.mutedForeground)
                    Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
                    Text(failedStepsLabel(failures), style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium), color = colors.destructive, maxLines = 1)
                }
            }
            if (folded && summary != null) {
                Text(summary.label, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (summary != null && (summary.added > 0 || summary.removed > 0)) {
            DiffStat(summary.added, summary.removed)
        } else if (!item.active) {
            Text("no changes", style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1)
        }
    }
}

@Composable
private fun StepRow(line: StepLine, isLiveTail: Boolean, parentTurn: ParentTurn, narration: NarrationContent) {
    when (line) {
        is CallLine -> CallStepRow(line)
        is FoldLine -> FoldStepRow(line)
        is ThoughtLine -> ThoughtStepRow(line, isLiveTail)
        is NarrationLine -> narration(line.message, isLiveTail)
        is SubagentLine -> SubagentGroup(line.calls, parentTurn)
        is FailedLine -> FailedStepCard(line, parentTurn)
    }
}

/** The sentence: the verb, then the object in medium weight or mono, then an edit's `+a −b`. */
@Composable
private fun sentenceText(sentence: StepSentence, diff: LineStat?): AnnotatedString {
    val colors = TroupeTheme.colors
    val code = TroupeTheme.typography.code
    return buildAnnotatedString {
        if (sentence.verb.isNotEmpty()) append(sentence.verb)
        if (sentence.target.isNotEmpty()) {
            if (sentence.verb.isNotEmpty()) append(' ')
            val style = if (sentence.code) {
                SpanStyle(fontFamily = code.fontFamily, color = colors.foreground)
            } else {
                SpanStyle(fontWeight = FontWeight.Medium, color = colors.foreground)
            }
            withStyle(style) { append(sentence.target) }
        }
        if (diff != null && (diff.added > 0 || diff.removed > 0)) {
            append(' ')
            withStyle(SpanStyle(color = colors.success)) { append("+${diff.added}") }
            if (diff.removed > 0) withStyle(SpanStyle(color = colors.destructive)) { append(" −${diff.removed}") }
        }
    }
}

/**
 * One step (v2 `C1`-`C3`): its icon (a spinner while it runs), its sentence, then its time. A
 * command with output opens to it in Paper Mono, an edit with its diff opens to the diff in place
 * with "View full diff"; a restored edit without diff text opens the full-screen diff. A failed step
 * in a live turn reads destructive.
 */
@Composable
private fun CallStepRow(line: CallLine, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val env = LocalWorkEnvironment.current
    val path = line.diffPath
    val output = remember(line.call) { if (line.call.kind?.value == "execute") commandOutput(line.call).trimEnd() else "" }
    val diff = remember(line.call) { line.call.content.firstOrNull { it is ToolCallContent.Diff } as? ToolCallContent.Diff }?.takeIf { path != null }
    val expands = diff != null || output.isNotBlank()
    val opensScreen = !expands && path != null
    var open by rememberSaveable(line.key) { mutableStateOf(false) }
    val text = sentenceText(line.sentence, line.diff)
    val time = when {
        line.running -> line.call.timestamp?.let { formatStepDuration(env.nowMs - it) }
        else -> line.durationMs?.let(::formatStepDuration)
    }
    Column(modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = if (expands || opensScreen) StepTapHeight else StepRowHeight)
                .then(
                    when {
                        expands -> Modifier.clickable(role = Role.Button, onClickLabel = if (open) "Hide details" else "Show details") { open = !open }
                        path != null -> Modifier.clickable(role = Role.Button, onClickLabel = "Open diff") { env.onEvent(WorkEvent.OpenChangedFile(path)) }
                        else -> Modifier
                    },
                )
                .semantics(mergeDescendants = true) {
                    contentDescription = listOfNotNull(
                        line.sentence.text,
                        line.diff?.let { "${it.added} added, ${it.removed} removed" },
                        "failed".takeIf { line.failed },
                        time,
                    ).joinToString(", ")
                    if (expands) stateDescription = if (open) "Expanded" else "Collapsed"
                },
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) {
                if (line.running) {
                    CometSpinner(size = 13.dp)
                } else {
                    Icon(
                        line.icon.vector(),
                        contentDescription = null,
                        tint = if (line.failed) colors.destructive else colors.mutedForeground,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
            Text(
                text = text,
                style = TroupeTheme.typography.row,
                color = if (line.failed) colors.destructive else if (line.running) colors.foreground else colors.secondaryForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (time != null) Text(time, style = TroupeTheme.typography.numeric, color = colors.mutedForeground, maxLines = 1)
            when {
                expands -> DisclosureChevron(open, size = 14.dp, tint = colors.mutedForeground)
                opensScreen -> Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
            }
        }
        if (expands) {
            ChatCollapse(open) {
                Column(Modifier.fillMaxWidth().padding(start = 28.dp, top = 2.dp, bottom = 6.dp)) {
                    if (diff != null && path != null) {
                        EditDiffBlock(diff, running = line.running, failed = line.failed, initiallyExpanded = true)
                        Text(
                            "View full diff",
                            style = TroupeTheme.typography.code,
                            color = colors.foreground,
                            textAlign = TextAlign.Center,
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = StepTapHeight)
                                .clip(TroupeRadii.LgShape)
                                .clickable(role = Role.Button) { env.onEvent(WorkEvent.OpenChangedFile(path)) }
                                .wrapContentHeight(),
                        )
                    } else {
                        StepOutput(output)
                    }
                }
            }
        }
    }
}

/** Lines of a command's output the step shows; older lines stay in the Background tab and the log. */
private const val STEP_OUTPUT_LINES = 200

/** A command's output under its step (v2 `.stepx .term`): Paper Mono on the page fill, scrolling both ways. */
@Composable
private fun StepOutput(output: String) {
    val colors = TroupeTheme.colors
    val shown = remember(output) { output.lines().takeLast(STEP_OUTPUT_LINES).joinToString("\n") }
    val shape = RoundedCornerShape(12.dp)
    Box(
        Modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, shape, fill = colors.card)
            .clip(shape)
            .padding(1.dp)
            .background(colors.background, RoundedCornerShape(11.dp))
            .heightIn(max = 240.dp)
            .verticalScroll(rememberScrollState())
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Text(shown, style = TroupeTheme.typography.code, color = colors.secondaryForeground, softWrap = false)
    }
}

/**
 * A fold of one kind: "Read 44 files" over its folders, the span it took and a chevron. Opened,
 * edits list one row per file (each opens the diff), other folds list their steps.
 */
@Composable
private fun FoldStepRow(line: FoldLine) {
    val colors = TroupeTheme.colors
    val env = LocalWorkEnvironment.current
    var open by rememberSaveable(line.key) { mutableStateOf(false) }
    val time = line.durationMs?.let(::formatStepDuration)
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = StepTapHeight)
                .clickable(role = Role.Button) { open = !open }
                .semantics(mergeDescendants = true) {
                    contentDescription = listOfNotNull(line.label, line.subtitle, time).joinToString(", ")
                    stateDescription = if (open) "Expanded" else "Collapsed"
                }
                .padding(vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) {
                Icon(line.icon.vector(), contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(
                    sentenceText(StepSentence(line.label, ""), line.diff),
                    style = TroupeTheme.typography.row,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                line.subtitle?.let {
                    Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (time != null) Text(time, style = TroupeTheme.typography.numeric, color = colors.mutedForeground, maxLines = 1)
            DisclosureChevron(open, size = 16.dp, tint = colors.mutedForeground)
        }
        ChatCollapse(open) {
            if (line.files) {
                val shape = RoundedCornerShape(14.dp)
                Column(
                    Modifier
                        .fillMaxWidth()
                        .padding(start = 28.dp, top = 4.dp, bottom = 8.dp)
                        .troupeShadow(TroupeTheme.shadows.control, shape, fill = colors.card)
                        .clip(shape),
                ) {
                    line.members.forEachIndexed { index, member ->
                        if (index > 0) Box(Modifier.fillMaxWidth().padding(start = 14.dp).height(TroupeHairline.Thin).background(colors.border))
                        val path = member.diffPath ?: return@forEachIndexed
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .heightIn(min = StepTapHeight)
                                .clickable(role = Role.Button, onClickLabel = "Open diff") { env.onEvent(WorkEvent.OpenChangedFile(path)) }
                                .semantics(mergeDescendants = true) {
                                    contentDescription = listOfNotNull(path, member.diff?.let { "${it.added} added, ${it.removed} removed" }).joinToString(", ")
                                }
                                .padding(horizontal = 14.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(member.sentence.target, style = TroupeTheme.typography.row, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                            member.diff?.let { DiffStat(it.added, it.removed, alwaysShowAdded = true) }
                            Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
                        }
                    }
                }
            } else {
                Column(Modifier.fillMaxWidth().padding(start = 28.dp)) {
                    line.members.forEach { member -> key(member.key) { CallStepRow(member) } }
                }
            }
        }
    }
}

/** "Thought for 8s ›" ("Thinking…" while it streams); opened, the thought's text. */
@Composable
private fun ThoughtStepRow(line: ThoughtLine, isLiveTail: Boolean) {
    val colors = TroupeTheme.colors
    var open by rememberSaveable(line.key) { mutableStateOf(false) }
    val streaming = isLiveTail && line.messages.any { it.streaming }
    val label = when {
        streaming -> "Thinking…"
        line.durationMs != null -> "Thought for ${formatStepDuration(line.durationMs)}"
        else -> "Thought"
    }
    val text = remember(line.messages) { thoughtText(line.messages) }
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = StepTapHeight)
                .clickable(role = Role.Button, enabled = text.isNotBlank()) { open = !open }
                .semantics(mergeDescendants = true) { stateDescription = if (open) "Expanded" else "Collapsed" },
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) {
                Icon(TroupeIcons.Brain, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            }
            ThinkingLabel(text = label, shimmer = streaming, settledColor = colors.secondaryForeground, modifier = Modifier.weight(1f))
            if (text.isNotBlank()) DisclosureChevron(open, size = 16.dp, tint = colors.mutedForeground)
        }
        ChatCollapse(open) {
            Text(
                thoughtAnnotated(text),
                style = TroupeTheme.typography.row,
                color = colors.mutedForeground,
                modifier = Modifier.fillMaxWidth().padding(start = 28.dp, bottom = 8.dp),
            )
        }
    }
}

/**
 * A failed step (mockup `d-failed-turn`): "Failed" and the step, the last lines of its output,
 * "Show full output", then Retry and the one primary button, "Ask <agent> to fix". Only the latest
 * turn offers the two actions: an earlier turn's prompt is not the one to retry.
 */
@Composable
private fun FailedStepCard(line: FailedLine, parentTurn: ParentTurn) {
    val colors = TroupeTheme.colors
    val env = LocalWorkEnvironment.current
    var full by rememberSaveable(line.key) { mutableStateOf(false) }
    val step = line.line
    val shape = RoundedCornerShape(18.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 8.dp)
            .troupeShadow(TroupeTheme.shadows.control, shape, fill = colors.card)
            .border(TroupeHairline.Thin, colors.destructive.copy(alpha = 0.35f), shape)
            .clip(shape)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().semantics(mergeDescendants = true) {
                contentDescription = listOfNotNull("Failed", step.sentence.text, step.durationMs?.let(::formatStepDuration)).joinToString(", ")
            },
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
            Text("Failed", style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium), color = colors.destructive, maxLines = 1)
            Text(sentenceText(step.sentence, null), style = TroupeTheme.typography.row, color = colors.secondaryForeground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            step.durationMs?.let { Text(formatStepDuration(it), style = TroupeTheme.typography.numeric, color = colors.mutedForeground, maxLines = 1) }
        }
        val shown = if (full) line.output.trimEnd() else line.tail.joinToString("\n")
        if (shown.isNotBlank()) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(max = if (full) 320.dp else 160.dp)
                    .background(colors.muted, RoundedCornerShape(12.dp))
                    .verticalScroll(rememberScrollState(), enabled = full)
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            ) {
                Text(shown, style = TroupeTheme.typography.code, color = colors.secondaryForeground, softWrap = false)
            }
        }
        if (line.output.lines().count { it.isNotBlank() } > line.tail.size) {
            Row(
                Modifier
                    .heightIn(min = StepTapHeight)
                    .clip(TroupeRadii.LgShape)
                    .clickable(role = Role.Button) { full = !full }
                    .padding(horizontal = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(TroupeIcons.AlignLeft, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
                Text(if (full) "Show less" else "Show full output", style = TroupeTheme.typography.row, color = colors.foreground)
            }
        }
        if (parentTurn != ParentTurn.Superseded && env.canReply) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TroupeButton(
                    text = "Retry",
                    onClick = { env.onEvent(WorkEvent.RetryTurn) },
                    variant = TroupeButtonVariant.Secondary,
                    leadingIcon = TroupeIcons.RotateCcw,
                )
                TroupeButton(
                    text = "Ask ${env.agentName ?: "the agent"} to fix",
                    onClick = { env.onEvent(WorkEvent.AskToFix(askToFixText(line))) },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

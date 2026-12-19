package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme

/** How a narration message between runs draws (`ChatMessage showHeader={false}`). */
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
) {
    when (item) {
        is TurnActivityItem -> TurnActivity(item, parentTurn, modifier, statusLine, narration)
        is TimelineItem.Tool -> ToolCallCard(item.tool, modifier)
        is TimelineItem.ThoughtGroup -> ThoughtGroup(item.messages, isLiveTail = false, modifier = modifier)
        else -> Unit
    }
}

/**
 * The borderless turn-level disclosure: "Working…" (shimmering, open) while the turn runs, then
 * "Worked for 1m 5s +12 −3", closed when the turn has a final reply or needs attention
 * (`TurnActivity.tsx`). A folded turn keeps its subagent groups pinned under the header.
 */
@Composable
fun TurnActivity(
    item: TurnActivityItem,
    parentTurn: ParentTurn,
    modifier: Modifier = Modifier,
    statusLine: String? = null,
    narration: NarrationContent = PlainNarration,
) {
    val colors = TroupeTheme.colors
    val env = LocalWorkEnvironment.current
    var open by rememberSaveable(item.key) {
        mutableStateOf(item.active || (!item.attentionRequired && !item.hasFinalResponse))
    }
    var wasActive by remember(item.key) { mutableStateOf(item.active) }
    LaunchedEffect(item.active, item.attentionRequired, item.hasFinalResponse) {
        if (item.active) {
            open = true
        } else if (wasActive && (item.hasFinalResponse || item.attentionRequired)) {
            open = false
        }
        wasActive = item.active
    }
    val layout = remember(item.items) { layoutTurnSteps(item.items) }
    var stepLimit by rememberSaveable(item.items.firstOrNull()?.key ?: "") { mutableIntStateOf(TURN_STEP_WINDOW) }

    // A Background row in the status sheet shows a card of this turn: open it and widen the window.
    val reveal = env.reveal
    LaunchedEffect(reveal?.nonce) {
        if (reveal != null && item.items.any { it is TimelineItem.Tool && it.tool.toolCallId == reveal.toolCallId }) {
            open = true
            stepLimit = maxOf(stepLimit, item.items.size)
        }
    }

    val collapse = rememberCollapseState(open)
    val attention = item.attentionRequired && !item.active
    val ink = if (attention) colors.destructive else colors.mutedForeground
    val label = turnActivityLabel(item.active, item.durationMs, statusLine)
    val summary = layout.summary

    Column(modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        CompositionLocalProvider(LocalContentColor provides ink) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = ChatRowMinHeight)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                    ) { open = !open }
                    .semantics { stateDescription = if (open) "Expanded" else "Collapsed" },
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DisclosureChevron(open)
                ThinkingLabel(
                    text = label,
                    shimmer = item.active,
                    style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                    settledColor = ink,
                )
                if (summary != null) DiffStat(summary.added, summary.removed)
                if (attention) {
                    Text("· needs attention", style = TroupeTheme.typography.row, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        val pinned = layout.pinnedGroups
        if (!open && collapse.isFolded && pinned.isNotEmpty()) {
            Column(Modifier.fillMaxWidth().padding(start = 16.dp)) {
                for (group in pinned) key(group.key) { SubagentGroup(group.calls, parentTurn) }
            }
        }
        ChatCollapse(collapse) {
            Column(Modifier.fillMaxWidth().padding(start = 16.dp, bottom = 4.dp)) {
                TurnSteps(
                    items = item.items,
                    layout = layout,
                    stepLimit = stepLimit,
                    onShowEarlier = { stepLimit += TURN_STEP_PAGE },
                    active = item.active,
                    parentTurn = parentTurn,
                    narration = narration,
                )
            }
        }
    }
}

/**
 * A turn's steps in order: work runs, subagent groups, bare thoughts and the narration between
 * them, behind a "Show N earlier steps" row past the window (`TurnSteps.tsx:152-268`).
 */
@Composable
fun TurnSteps(
    items: List<TimelineItem>,
    layout: TurnStepLayout,
    stepLimit: Int,
    onShowEarlier: () -> Unit,
    active: Boolean,
    parentTurn: ParentTurn,
    narration: NarrationContent = PlainNarration,
) {
    val hidden = remember(items, layout, stepLimit) { hiddenSteps(items, layout, stepLimit) }
    val lastKey = items.lastOrNull()?.key
    if (hidden.count > 0) {
        Text(
            text = showEarlierLabel(hidden.count),
            style = TroupeTheme.typography.row,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .clickable(role = Role.Button, onClick = onShowEarlier)
                .padding(vertical = 10.dp),
        )
    }
    items.forEachIndexed { index, item ->
        if (item.key in hidden.keys) return@forEachIndexed
        val group = layout.subagentGroups[item.key]
        if (group != null) {
            if (group.key == item.key) key(item.key) { SubagentGroup(group.calls, parentTurn) }
            return@forEachIndexed
        }
        val run = layout.workRuns[item.key]
        if (run != null) {
            if (run.firstKey == item.key) {
                key(item.key) { WorkRunGroup(run, isLiveTail = active && run.lastKey == lastKey) }
            }
            return@forEachIndexed
        }
        when (item) {
            is TimelineItem.ThoughtGroup -> key(item.key) {
                ThoughtGroup(item.messages, isLiveTail = active && index == items.size - 1)
            }
            is TimelineItem.Message -> key(item.key) { narration(item.message, active && index == items.size - 1) }
            else -> Unit
        }
    }
}

/**
 * One nested disclosure rolling up a run of thoughts and tool calls: "Thought 2 times, ran 3
 * commands +12 −3". Starts closed even live or failed; a failed run reads red; only a reveal opens
 * it (`WorkRunGroup.tsx`).
 */
@Composable
fun WorkRunGroup(run: WorkRun, isLiveTail: Boolean, modifier: Modifier = Modifier, initiallyOpen: Boolean = false) {
    val colors = TroupeTheme.colors
    val env = LocalWorkEnvironment.current
    var open by rememberSaveable(run.firstKey) { mutableStateOf(initiallyOpen) }
    val reveal = env.reveal
    LaunchedEffect(reveal?.nonce) {
        if (reveal != null && run.items.any { it is TimelineItem.Tool && it.tool.toolCallId == reveal.toolCallId }) open = true
    }
    val ink = if (run.failed) colors.destructive else colors.mutedForeground
    Column(modifier.fillMaxWidth()) {
        CompositionLocalProvider(LocalContentColor provides ink) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = ChatRowMinHeight)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                    ) { open = !open }
                    .semantics { stateDescription = if (open) "Expanded" else "Collapsed" },
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DisclosureChevron(open)
                ThinkingLabel(
                    text = run.summary.label,
                    shimmer = isLiveTail,
                    style = TroupeTheme.typography.numeric,
                    settledColor = ink,
                    modifier = Modifier.weight(1f, fill = false),
                )
                DiffStat(run.summary.added, run.summary.removed)
            }
        }
        ChatCollapse(open) {
            Column(Modifier.fillMaxWidth().padding(start = 16.dp)) {
                run.items.forEachIndexed { index, member ->
                    key(member.key) {
                        when (member) {
                            is TimelineItem.ThoughtGroup ->
                                ThoughtGroup(member.messages, isLiveTail = isLiveTail && index == run.items.size - 1)
                            is TimelineItem.Tool -> ToolCallCard(member.tool)
                            else -> Unit
                        }
                    }
                }
            }
        }
    }
}

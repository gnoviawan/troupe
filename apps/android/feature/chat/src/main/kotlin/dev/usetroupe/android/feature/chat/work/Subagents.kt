package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.pressFill

/** The status tone (`STATUS_TONE`, `SubagentRow.tsx:28-33`); waiting reads in the warning ink. */
@Composable
internal fun subagentTone(status: SubagentStatus, waiting: Boolean = false): Color {
    val colors = TroupeTheme.colors
    return when {
        waiting -> colors.warning
        status == SubagentStatus.Done -> colors.success
        status == SubagentStatus.Failed -> colors.destructive
        else -> colors.mutedForeground
    }
}

/** Running is a spinner, done a check, failed and stopped an X; 14dp (`SubagentStatusIcon`). */
@Composable
internal fun SubagentStatusIcon(status: SubagentStatus, waiting: Boolean = false, size: Dp = 14.dp) {
    val tone = subagentTone(status, waiting)
    when (status) {
        SubagentStatus.Running -> TroupeSpinner(size = size, tint = tone)
        SubagentStatus.Done -> Icon(TroupeIcons.Check, contentDescription = null, tint = tone, modifier = Modifier.size(size))
        else -> Icon(TroupeIcons.X, contentDescription = null, tint = tone, modifier = Modifier.size(size))
    }
}

/**
 * The 32dp avatar (28dp small) with its 10dp corner mark: a spinner while running, else a dot in
 * the status tone, ringed in [ring] (`SubagentAvatar`, `AvatarStatusMark`, `SubagentRow.tsx:71-171`).
 * It wears the [logo] of the agent that runs it (`SubagentGlyph`), else the generic Bot.
 */
@Composable
internal fun SubagentAvatar(
    status: SubagentStatus,
    waiting: Boolean,
    modifier: Modifier = Modifier,
    size: Dp = 32.dp,
    ring: Color = TroupeTheme.colors.card,
    logo: AgentLogoSpec? = null,
    mark: Boolean = true,
) {
    val colors = TroupeTheme.colors
    Box(modifier.size(size)) {
        Box(
            Modifier
                .size(size)
                .border(1.dp, colors.border, TroupeRadii.Full)
                .background(colors.muted, TroupeRadii.Full),
            contentAlignment = Alignment.Center,
        ) {
            val bot = @Composable { Icon(TroupeIcons.Bot, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(16.dp)) }
            if (logo == null) bot() else AgentLogo(spec = logo, size = 16.dp, placeholder = bot)
        }
        if (!mark) return@Box
        val dot = when {
            waiting -> colors.warning
            status == SubagentStatus.Running -> null
            status == SubagentStatus.Done -> colors.success
            status == SubagentStatus.Failed -> colors.destructive
            else -> colors.mutedForeground
        }
        Box(
            Modifier
                .align(Alignment.BottomEnd)
                .offset(x = 4.dp, y = 4.dp)
                .size(14.dp)
                .background(ring, TroupeRadii.Full)
                .padding(2.dp)
                .background(dot ?: colors.card, TroupeRadii.Full),
            contentAlignment = Alignment.Center,
        ) {
            if (dot == null) TroupeSpinner(size = 10.dp)
        }
    }
}

/**
 * A subagent row: avatar, title over its detail line, the status icon (the word is screen-reader
 * only on a phone), the elapsed time and a chevron. Min 44dp, radius 8, 10/8 padding
 * (`SubagentRow.tsx:244-328`).
 */
@Composable
fun SubagentRow(
    row: SubagentRowState,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
    popover: Boolean = false,
    ring: Color = if (popover) TroupeTheme.colors.popover else TroupeTheme.colors.card,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val pressFill = colors.foreground.copy(alpha = if (popover) 0.06f else 0.03f)
    val word = subagentStatusWord(row.status, row.waiting)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = ChatRowMinHeight)
            .background(if (pressed) pressFill else Color.Transparent, TroupeRadii.LgShape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) { contentDescription = "${row.title}, $word" }
            .padding(horizontal = 10.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SubagentAvatar(row.status, row.waiting, ring = ring, logo = row.agentLogo)
        Column(Modifier.weight(1f)) {
            Text(row.title, style = type.row.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val detail = row.detail
            if (detail != null) {
                Text(
                    detail,
                    style = type.row,
                    color = if (row.detailFailed) colors.destructive else colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        SubagentStatusIcon(row.status, row.waiting)
        val elapsed = row.elapsedMs
        Text(
            text = if (elapsed != null) formatStepDuration(elapsed) else "",
            style = type.numeric,
            color = colors.mutedForeground,
            textAlign = TextAlign.End,
            maxLines = 1,
            modifier = Modifier.widthIn(min = 40.dp),
        )
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
    }
}

private const val MAX_AVATARS = 3

/** A group of more than these opens only by a tap, and then on these many rows. */
private const val FEW_SUBAGENTS = 5

/** How many rows a tap on "Show 20 more" adds. */
internal const val SUBAGENTS_PER_PAGE = 20

/** The rows a list shows at [limit]: one row more instead of a button for a single one. */
internal fun <T> List<T>.firstRows(limit: Int): List<T> = if (size <= limit + 1) this else take(limit)

/** "Show 20 more", "Show 3 more": the button under a list that leaves [hidden] rows out. */
internal fun moreSubagents(hidden: Int): String = "Show ${minOf(hidden, SUBAGENTS_PER_PAGE)} more"

/**
 * Subagents launched together (`SubagentGroup.tsx`). One subagent is one card. Several get a
 * header with stacked avatars, "{n} subagents", the counts and the span they ran. The list of a few stays
 * open while any runs, then folds and dims to 60%; the header of many says enough until it is tapped.
 */
@Composable
fun SubagentGroup(calls: List<WorkToolCall>, parentTurn: ParentTurn, modifier: Modifier = Modifier) {
    val env = LocalWorkEnvironment.current
    val members = calls.map { it to subagentStatus(it, parentTurn, env.agentLive) }
    val rows = members.map { (call, status) -> subagentRowState(call, status, env.nowMs, env.subagentLogos[call.toolCallId]) }
    val siblings = calls.map { it.toolCallId }
    val open = { row: SubagentRowState -> env.onEvent(WorkEvent.OpenSubagent(row.toolCallId, siblings)) }
    if (rows.size == 1) {
        SubagentCard(modifier.padding(vertical = 6.dp)) { SubagentRow(rows[0], onOpen = { open(rows[0]) }) }
        return
    }
    val counts = countSubagents(members.map { it.second })
    val live = counts.running > 0
    val few = rows.size <= FEW_SUBAGENTS
    val key = calls.firstOrNull()?.toolCallId ?: ""
    var expanded by rememberSaveable(key) { mutableStateOf(live && few) }
    var openedByReader by rememberSaveable(key) { mutableStateOf(false) }
    var wasLive by remember { mutableStateOf(live) }
    LaunchedEffect(live) {
        if (live && few) expanded = true else if (!live && wasLive && !openedByReader) expanded = false
        wasLive = live
    }
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(modifier.fillMaxWidth().padding(vertical = 6.dp).alpha(if (!expanded && !live) 0.6f else 1f)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .clickable(role = Role.Button) {
                    expanded = !expanded
                    openedByReader = expanded
                }
                .semantics(mergeDescendants = true) {
                    stateDescription = if (expanded) "Expanded" else "Collapsed"
                    contentDescription = "${rows.size} subagents: ${subagentCountSummary(counts)}"
                }
                .padding(horizontal = 10.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Avatars overlap by 8dp, each ringed 2dp in the background (`ring-2 ring-background`). The next one would
            // cover a status mark, and the counts say it for all of them.
            Box(Modifier.offset(x = (-2).dp)) {
                rows.take(MAX_AVATARS).forEachIndexed { index, row ->
                    Box(
                        Modifier
                            .padding(start = (20 * index).dp)
                            .size(32.dp)
                            .background(colors.background, TroupeRadii.Full),
                        contentAlignment = Alignment.Center,
                    ) {
                        SubagentAvatar(row.status, row.waiting, size = 28.dp, logo = row.agentLogo, mark = false)
                    }
                }
                val extra = rows.size - MAX_AVATARS
                if (extra > 0) {
                    Box(
                        Modifier
                            .padding(start = (20 * MAX_AVATARS).dp)
                            .size(32.dp)
                            .background(colors.background, TroupeRadii.Full)
                            .padding(2.dp)
                            .border(1.dp, colors.border, TroupeRadii.Full)
                            .background(colors.muted, TroupeRadii.Full),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text("+$extra", style = type.numeric, color = colors.mutedForeground)
                    }
                }
            }
            Column(Modifier.weight(1f)) {
                // Large letters put the time under the name.
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(
                        "${rows.size} subagents",
                        style = type.row.copy(fontWeight = FontWeight.Medium),
                        color = colors.foreground,
                        maxLines = 1,
                        modifier = Modifier.alignByBaseline().padding(end = 12.dp),
                    )
                    subagentSpanMs(members, env.nowMs)?.let {
                        Text(formatStepDuration(it), style = type.numeric, color = colors.mutedForeground, maxLines = 1, modifier = Modifier.alignByBaseline())
                    }
                }
                Text(subagentCountParts(counts), style = type.numeric, color = colors.mutedForeground)
            }
            DisclosureChevron(expanded, size = 14.dp, tint = colors.mutedForeground)
        }
        ChatCollapse(expanded) {
            SubagentCard(Modifier.padding(top = 4.dp)) {
                SubagentRows(rows, few, open)
            }
        }
    }
}

/**
 * The rows of an open group. Many of them come a page at a time, those that run and those that failed first. That order
 * is the one of the moment it opened, so no row moves under a finger when a subagent ends; new ones go to the end.
 */
@Composable
private fun SubagentRows(rows: List<SubagentRowState>, few: Boolean, onOpen: (SubagentRowState) -> Unit) {
    val places = remember {
        val first = if (few) rows else rows.sortedBy { SUBAGENT_LIST_ORDER.indexOf(it.status) }
        first.withIndex().associate { (place, row) -> row.toolCallId to place }
    }
    var limit by remember { mutableIntStateOf(FEW_SUBAGENTS) }
    val shown = rows.sortedBy { places[it.toolCallId] ?: Int.MAX_VALUE }.firstRows(limit)
    shown.forEach { row -> SubagentRow(row, onOpen = { onOpen(row) }) }
    val more = rows.size - shown.size
    if (more > 0) {
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .clip(TroupeRadii.LgShape)
                .clickable(interactionSource = null, indication = null, role = Role.Button) { limit += SUBAGENTS_PER_PAGE }
                .pressFill()
                .padding(horizontal = 10.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(moreSubagents(more), style = TroupeTheme.typography.control, color = TroupeTheme.colors.secondaryForeground)
        }
    }
}

private val SUBAGENT_LIST_ORDER = listOf(SubagentStatus.Running, SubagentStatus.Failed, SubagentStatus.Stopped, SubagentStatus.Done)

/** `CARD_CLASS`: radius 12, 1dp border, card fill, 4dp padding, 2dp between rows. */
@Composable
private fun SubagentCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .border(1.dp, colors.border, TroupeRadii.XlShape)
            .background(colors.card, TroupeRadii.XlShape)
            .padding(4.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) { content() }
}

/** "1 working · 2 done": non-zero counts, working and failed in their tone. A line ends only between two counts. */
@Composable
private fun subagentCountParts(counts: SubagentCounts): AnnotatedString {
    val tones = SUBAGENT_COUNT_ORDER.filter { counts[it] > 0 }.map { it to if (it == SubagentStatus.Done) Color.Unspecified else subagentTone(it) }
    return buildAnnotatedString {
        tones.forEachIndexed { index, (status, tone) ->
            if (index > 0) append("\u00A0· ")
            withStyle(SpanStyle(color = tone)) { append("${counts[status]}\u00A0${subagentCountWord(status)}") }
        }
    }
}

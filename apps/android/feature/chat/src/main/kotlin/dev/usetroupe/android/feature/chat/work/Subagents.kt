package dev.usetroupe.android.feature.chat.work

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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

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
        SubagentStatus.Running -> CometSpinner(size = size, color = tone)
        SubagentStatus.Done -> Icon(TroupeIcons.Check, contentDescription = null, tint = tone, modifier = Modifier.size(size))
        else -> Icon(TroupeIcons.X, contentDescription = null, tint = tone, modifier = Modifier.size(size))
    }
}

/**
 * The 32dp avatar (28dp small) with its 10dp corner mark: a spinner while running, else a dot in
 * the status tone, ringed in [ring] (`SubagentAvatar`, `AvatarStatusMark`, `SubagentRow.tsx:71-171`).
 * The agent's own glyph is a follow-up; the generic Bot stands in.
 */
@Composable
internal fun SubagentAvatar(
    status: SubagentStatus,
    waiting: Boolean,
    modifier: Modifier = Modifier,
    size: Dp = 32.dp,
    ring: Color = TroupeTheme.colors.card,
    icon: ImageVector = TroupeIcons.Bot,
    iconTint: Color = TroupeTheme.colors.foreground,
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
            Icon(icon, contentDescription = null, tint = iconTint, modifier = Modifier.size(16.dp))
        }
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
            if (dot == null) CometSpinner(size = 10.dp)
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
        SubagentAvatar(row.status, row.waiting, ring = ring)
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
            text = if (elapsed != null) formatSubagentElapsed(elapsed) else "",
            style = type.numeric,
            color = colors.mutedForeground,
            textAlign = TextAlign.End,
            maxLines = 1,
            modifier = Modifier.widthIn(min = 40.dp),
        )
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
    }
}

/**
 * The phone-only Stop square beside a running row in the Subagents sheet: a 44dp outline button,
 * radius 12, a 10dp filled square (`SubagentRowStop.tsx:34-44`).
 */
@Composable
internal fun SubagentRowStop(title: String, stopping: Boolean, onStop: () -> Unit) {
    val colors = TroupeTheme.colors
    TroupeButton(
        onClick = onStop,
        variant = TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.Icon,
        enabled = !stopping,
        modifier = Modifier.semantics { contentDescription = "Stop $title" },
    ) {
        Icon(TroupeIcons.Stop, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(10.dp))
    }
}

private const val MAX_AVATARS = 3

/**
 * Subagents launched together (`SubagentGroup.tsx`). One subagent is one card. Several get a
 * header with stacked avatars, "{n} subagents", the counts and the span they ran; the list stays
 * open while any runs, then folds and dims to 60%.
 */
@Composable
fun SubagentGroup(calls: List<WorkToolCall>, parentTurn: ParentTurn, modifier: Modifier = Modifier) {
    val env = LocalWorkEnvironment.current
    val members = calls.map { it to subagentStatus(it, parentTurn, env.agentLive) }
    val rows = members.map { (call, status) -> subagentRowState(call, status, env.nowMs) }
    val siblings = calls.map { it.toolCallId }
    val open = { row: SubagentRowState -> env.onEvent(WorkEvent.OpenSubagent(row.toolCallId, siblings)) }
    if (rows.size == 1) {
        SubagentCard(modifier.padding(vertical = 6.dp)) { SubagentRow(rows[0], onOpen = { open(rows[0]) }) }
        return
    }
    val counts = countSubagents(members.map { it.second })
    val live = counts.running > 0
    var expanded by rememberSaveable(calls.firstOrNull()?.toolCallId ?: "") { mutableStateOf(live) }
    var wasLive by remember { mutableStateOf(live) }
    LaunchedEffect(live) {
        if (live) expanded = true else if (wasLive) expanded = false
        wasLive = live
    }
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(modifier.fillMaxWidth().padding(vertical = 6.dp).alpha(if (!expanded && !live) 0.6f else 1f)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .clickable(role = Role.Button) { expanded = !expanded }
                .semantics(mergeDescendants = true) {
                    contentDescription = "${rows.size} subagents: ${subagentCountSummary(counts)}"
                }
                .padding(horizontal = 10.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Avatars overlap by 8dp, each ringed 2dp in the background (`ring-2 ring-background`).
            Box(Modifier.offset(x = (-2).dp)) {
                rows.take(MAX_AVATARS).forEachIndexed { index, row ->
                    Box(
                        Modifier
                            .padding(start = (20 * index).dp)
                            .size(32.dp)
                            .background(colors.background, TroupeRadii.Full),
                        contentAlignment = Alignment.Center,
                    ) {
                        SubagentAvatar(row.status, row.waiting, size = 28.dp, ring = colors.background)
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
                Text("${rows.size} subagents", style = type.row.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1)
                SubagentCountParts(counts)
            }
            val span = subagentSpanMs(members, env.nowMs)
            if (span != null) {
                Text(formatSubagentElapsed(span), style = type.numeric, color = colors.mutedForeground, maxLines = 1)
            }
            DisclosureChevron(expanded, size = 14.dp, tint = colors.mutedForeground)
        }
        ChatCollapse(expanded) {
            SubagentCard(Modifier.padding(top = 4.dp)) {
                rows.forEach { row -> SubagentRow(row, onOpen = { open(row) }) }
            }
        }
    }
}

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

/** "1 working · 2 done": non-zero counts, working and failed in their tone (`SubagentCountParts`). */
@Composable
internal fun SubagentCountParts(counts: SubagentCounts) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography.numeric
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        SUBAGENT_COUNT_ORDER.filter { counts[it] > 0 }.forEachIndexed { index, status ->
            if (index > 0) Text("·", style = type, color = colors.mutedForeground)
            Text(
                "${counts[status]} ${subagentCountWord(status)}",
                style = type,
                color = if (status == SubagentStatus.Done) colors.mutedForeground else subagentTone(status),
            )
        }
    }
}

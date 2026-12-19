package dev.usetroupe.android.feature.chat.work

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop

/** `CHAT_GUTTER_X` at a 412dp chat: `@[400px]:px-5` (`chat-layout.ts:20`). */
internal val ChatGutter = 20.dp

/**
 * The plan bar at the top of the chat column (`PlanPanel.tsx`): "Plan", a spinner while a task
 * runs, "2/5" and a chevron; the body lists each entry with its status icon, priority badge and
 * text (struck through once done). Starts collapsed on a phone; a finished plan closes itself and
 * a new plan opens. Renders nothing without entries.
 */
@Composable
fun PlanPanel(state: PlanUiState, modifier: Modifier = Modifier) {
    val entries = state.entries
    val reduced = TroupeTheme.reducedMotion
    var collapsed by remember { mutableStateOf(state.defaultCollapsed || isSettledPlan(entries)) }
    var toggledDuringForce by remember { mutableStateOf(false) }
    var previous by remember { mutableStateOf(entries) }
    LaunchedEffect(entries) {
        planCollapseOnChange(previous, entries)?.let { collapsed = it }
        if (entries.isNotEmpty()) previous = entries
    }
    LaunchedEffect(state.forceCollapsed) { if (!state.forceCollapsed) toggledDuringForce = false }
    val shownCollapsed = if (state.forceCollapsed && !toggledDuringForce) true else collapsed

    AnimatedVisibility(
        visible = entries.isNotEmpty(),
        modifier = modifier,
        enter = if (reduced) fadeIn(tween(0)) else fadeIn(planSpring()) + slideInVertically(planSpring()) { -it / 8 },
        exit = if (reduced) fadeOut(tween(0)) else fadeOut(planSpring()) + slideOutVertically(planSpring()) { -it / 8 },
    ) {
        PlanCard(
            entries = entries,
            collapsed = shownCollapsed,
            onToggle = {
                collapsed = !shownCollapsed
                if (state.forceCollapsed) toggledDuringForce = true
            },
        )
    }
}

/** `CHAT_SPRING_SOFT`: stiffness 420, damping 38, mass 0.9 (`chat-motion.ts:18-23`). */
private fun <T> planSpring() = spring<T>(dampingRatio = 38f / (2f * kotlin.math.sqrt(420f * 0.9f)), stiffness = 420f / 0.9f)

@Composable
private fun PlanCard(entries: List<PlanItem>, collapsed: Boolean, onToggle: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val completed = entries.count { it.status == PlanStatus.Completed }
    val inProgress = entries.any { it.status == PlanStatus.InProgress }
    val headerStyle = type.numeric.copy(fontWeight = FontWeight.SemiBold)
    Column(
        Modifier
            .padding(horizontal = ChatGutter, vertical = 8.dp)
            .fillMaxWidth()
            .border(1.dp, colors.border.copy(alpha = 0.5f), TroupeRadii.LgShape)
            .background(colors.card.copy(alpha = 0.3f), TroupeRadii.LgShape)
            .semantics { contentDescription = "Execution plan" },
    ) {
        Row(
            modifier = Modifier
                .testTag("plan-bar")
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onToggle,
                )
                .semantics(mergeDescendants = true) {
                    contentDescription = planAccessibleLabel(entries)
                    stateDescription = if (collapsed) "Collapsed" else "Expanded"
                }
                .padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.ListChecks, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(12.dp))
            Text("Plan", style = headerStyle, color = colors.mutedForeground)
            if (inProgress) CometSpinner(Modifier.padding(start = 4.dp), size = 12.dp)
            Spacer(Modifier.weight(1f))
            Text(
                text = buildAnnotatedString {
                    append("$completed")
                    withStyle(SpanStyle(color = colors.mutedForeground.copy(alpha = 0.4f))) { append("/") }
                    append("${entries.size}")
                },
                style = headerStyle,
                color = colors.mutedForeground,
            )
            DisclosureChevron(
                open = !collapsed,
                size = 14.dp,
                tint = colors.mutedForeground,
                icon = TroupeIcons.ChevronDown,
                openAngle = 180f,
            )
        }
        ChatCollapse(!collapsed) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .hairlineTop(colors.border.copy(alpha = 0.4f), width = 1.dp)
                    .heightIn(max = 240.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(start = 8.dp, end = 8.dp, top = 2.dp, bottom = 6.dp),
            ) {
                var openDetail by remember { mutableStateOf<String?>(null) }
                for (entry in entries) {
                    val id = planEntryIdentity(entry)
                    key(id) {
                        PlanEntryRow(
                            entry = entry,
                            detailOpen = openDetail == id,
                            onToggleDetail = { openDetail = if (openDetail == id) null else id },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun PlanEntryRow(entry: PlanItem, detailOpen: Boolean, onToggleDetail: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val detail = entry.detail?.takeIf { it.isNotBlank() }
    Column(Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .then(if (detail != null) Modifier.clickable(role = Role.Button, onClick = onToggleDetail) else Modifier)
                .padding(horizontal = 6.dp, vertical = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            PlanStatusIcon(entry.status)
            PriorityBadge(entry.priority)
            val done = entry.status == PlanStatus.Completed
            Text(
                text = entry.content,
                style = type.row.copy(
                    fontWeight = if (detail != null) FontWeight.Medium else FontWeight.Normal,
                    textDecoration = if (done) TextDecoration.LineThrough else null,
                ),
                color = if (done) colors.mutedForeground else colors.foreground,
                modifier = Modifier.weight(1f),
            )
            if (detail != null) {
                DisclosureChevron(detailOpen, size = 16.dp, tint = colors.mutedForeground, icon = TroupeIcons.ChevronDown, openAngle = 180f)
            }
        }
        if (detail != null) {
            ChatCollapse(detailOpen) {
                Text(
                    detail,
                    style = type.row,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(start = 32.dp, end = 8.dp, bottom = 16.dp),
                )
            }
        }
    }
}

/** Completed is a green check circle, in progress a spinner, else an empty circle; 13dp. */
@Composable
private fun PlanStatusIcon(status: PlanStatus) {
    val colors = TroupeTheme.colors
    when (status) {
        PlanStatus.Completed -> Icon(TroupeIcons.CheckCircle2, contentDescription = null, tint = colors.success, modifier = Modifier.size(13.dp))
        PlanStatus.InProgress -> CometSpinner(size = 13.dp)
        else -> Icon(TroupeIcons.Circle, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(13.dp))
    }
}

/** High red, Medium amber, Low neutral: radius 4, 4/1 padding (`PriorityBadge`, `PlanPanel.tsx:26-36,81-93`). */
@Composable
private fun PriorityBadge(priority: PlanPriority) {
    val colors = TroupeTheme.colors
    val (fill, ink) = when (priority) {
        PlanPriority.High -> colors.destructive.copy(alpha = 0.15f) to colors.destructive
        PlanPriority.Medium -> colors.warning.copy(alpha = 0.15f) to colors.warning
        PlanPriority.Low -> colors.secondary to colors.mutedForeground
    }
    Text(
        text = priority.label,
        style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.Medium),
        color = ink,
        modifier = Modifier.background(fill, TroupeRadii.SmShape).padding(horizontal = 4.dp, vertical = 1.dp),
    )
}

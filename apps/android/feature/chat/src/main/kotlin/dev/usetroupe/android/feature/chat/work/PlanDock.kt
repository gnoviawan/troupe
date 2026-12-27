package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.composer.cardScroll
import dev.usetroupe.android.feature.chat.composer.leastHeight

private val PlanShape = RoundedCornerShape(16.dp)

/** "Plan 2 of 5": the header words, also the collapsed row's lead. */
fun planHeader(progress: PlanProgress): String = "${progress.step} of ${progress.total}"

/** The entry the collapsed row names: the one in progress, else the next to do. */
fun planCurrent(entries: List<PlanItem>): PlanItem? =
    entries.firstOrNull { it.status == PlanStatus.InProgress } ?: entries.firstOrNull { it.status == PlanStatus.Pending }

/**
 * The agent's plan docked above the composer (v2 `C5`): "Plan 2 of 5" over one row per entry, done
 * ones struck through and muted, the running one on a spinner. The header collapses it to one row
 * that names the current entry. Long plans scroll inside the card.
 */
@Composable
fun PlanDock(entries: List<PlanItem>, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val progress = planProgress(entries) ?: return
    var open by rememberSaveable { mutableStateOf(true) }
    val current = planCurrent(entries)
    Column(
        modifier
            .fillMaxWidth()
            .testTag("plan-dock")
            .troupeShadow(TroupeTheme.shadows.control, PlanShape, fill = colors.card)
            .clip(PlanShape)
            .padding(vertical = 4.dp),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .clickable(role = Role.Button, onClickLabel = if (open) "Collapse plan" else "Expand plan") { open = !open }
                .semantics(mergeDescendants = true) {
                    contentDescription = listOfNotNull("Plan, step ${progress.step} of ${progress.total}", current?.content?.takeIf { !open }).joinToString(", ")
                    stateDescription = if (open) "Expanded" else "Collapsed"
                }
                .padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Plan", style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1)
            Text(planHeader(progress), style = TroupeTheme.typography.numeric, color = colors.mutedForeground, maxLines = 1)
            Box(Modifier.weight(1f)) {
                if (!open && current != null) {
                    Text("· ${current.content}", style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            DisclosureChevron(open, size = 16.dp, tint = colors.mutedForeground)
        }
        ChatCollapse(open, Modifier.weight(1f, fill = false).leastHeight()) {
            Column(Modifier.fillMaxWidth().heightIn(max = 232.dp).cardScroll()) {
                entries.forEach { PlanDockRow(it) }
            }
        }
    }
}

@Composable
private fun PlanDockRow(entry: PlanItem) {
    val colors = TroupeTheme.colors
    val settled = entry.status == PlanStatus.Completed || entry.status == PlanStatus.Cancelled
    val word = when (entry.status) {
        PlanStatus.Completed -> "done"
        PlanStatus.Cancelled -> "cancelled"
        PlanStatus.InProgress -> "in progress"
        PlanStatus.Pending -> "to do"
    }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 36.dp)
            .semantics(mergeDescendants = true) { contentDescription = "${entry.content}, $word" }
            .padding(horizontal = 14.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) {
            when (entry.status) {
                PlanStatus.InProgress -> CometSpinner(size = 13.dp)
                PlanStatus.Completed -> Icon(TroupeIcons.CircleCheck, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
                PlanStatus.Cancelled -> Icon(TroupeIcons.CircleMinus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
                PlanStatus.Pending -> Icon(TroupeIcons.Circle, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            }
        }
        Text(
            entry.content,
            style = TroupeTheme.typography.row.copy(textDecoration = if (settled) TextDecoration.LineThrough else null),
            color = if (settled) colors.mutedForeground else colors.foreground,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

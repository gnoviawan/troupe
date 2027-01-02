package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow

/** The steps the Work sheet shows before "Read the whole plan". */
private const val SHORT_PLAN = 3

/** The step in progress with one before and one after it, or as close to that as the plan allows. */
fun shortPlan(entries: List<PlanItem>): List<PlanItem> {
    val active = entries.indexOfFirst { it.status == PlanStatus.InProgress }
    val next = if (active >= 0) active else entries.indexOfFirst { it.status == PlanStatus.Pending }
    val from = (if (next >= 0) next - 1 else entries.size).coerceIn(0, (entries.size - SHORT_PLAN).coerceAtLeast(0))
    return entries.drop(from).take(SHORT_PLAN)
}

/** "Step 3 of 6", or how many are done while none is in progress. */
fun planWords(progress: PlanProgress): String =
    if (progress.step > progress.done) "Step ${progress.step} of ${progress.total}" else "${progress.done} of ${progress.total} done"

/** The running plan over the tabs of the Work sheet: where it is, and the way to all of it. */
@Composable
internal fun PlanSummary(entries: List<PlanItem>, onOpen: () -> Unit) {
    val progress = planProgress(entries) ?: return
    val type = TroupeTheme.typography
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth().padding(bottom = 12.dp).testTag("work-plan")) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = TroupeLayout.SheetInset).padding(bottom = 4.dp).semantics(mergeDescendants = true) { heading() },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Plan", style = type.control, color = colors.foreground, modifier = Modifier.weight(1f))
            Text(planWords(progress), style = type.listSecond, color = colors.mutedForeground)
        }
        shortPlan(entries).forEach { PlanStep(it, maxLines = 2) }
        if (entries.size > SHORT_PLAN) SheetRow("Read the whole plan", icon = TroupeIcons.Maximize2, onClick = onOpen)
    }
}

/** All of the plan, on a page of its own. It opens at the step in progress, with what comes next under it. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun PlanPage(entries: List<PlanItem>) {
    val here = remember { BringIntoViewRequester() }
    LaunchedEffect(Unit) { here.bringIntoView() }
    val active = entries.indexOfFirst { it.status == PlanStatus.InProgress }
    val seen = if (active < 0) active else (active + 2).coerceAtMost(entries.lastIndex)
    Column(Modifier.fillMaxWidth().testTag("work-plan-page")) {
        entries.forEachIndexed { i, entry -> PlanStep(entry, if (i == seen) Modifier.bringIntoViewRequester(here) else Modifier) }
    }
}

@Composable
private fun PlanStep(entry: PlanItem, modifier: Modifier = Modifier, maxLines: Int = Int.MAX_VALUE) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val active = entry.status == PlanStatus.InProgress
    val settled = entry.status == PlanStatus.Completed || entry.status == PlanStatus.Cancelled
    val word = when (entry.status) {
        PlanStatus.Completed -> "done"
        PlanStatus.Cancelled -> "cancelled"
        PlanStatus.InProgress -> "in progress"
        PlanStatus.Pending -> "to do"
    }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 36.dp)
            .semantics(mergeDescendants = true) { contentDescription = "${entry.content}, $word" }
            .padding(horizontal = TroupeLayout.SheetInset, vertical = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.size(width = 20.dp, height = with(LocalDensity.current) { type.listTitle.lineHeight.toDp() }), contentAlignment = Alignment.Center) {
            when (entry.status) {
                PlanStatus.InProgress -> TroupeSpinner(size = 14.dp)
                PlanStatus.Completed -> StepIcon(TroupeIcons.CircleCheck)
                PlanStatus.Cancelled -> StepIcon(TroupeIcons.CircleMinus)
                PlanStatus.Pending -> StepIcon(TroupeIcons.Circle)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                entry.content,
                style = type.listTitle.copy(
                    fontWeight = if (active) FontWeight.Medium else FontWeight.Normal,
                    textDecoration = if (entry.status == PlanStatus.Cancelled) TextDecoration.LineThrough else null,
                ),
                color = if (settled) colors.mutedForeground else colors.foreground,
                maxLines = maxLines,
                overflow = TextOverflow.Ellipsis,
            )
            if (maxLines == Int.MAX_VALUE) entry.detail?.takeIf { it.isNotBlank() }?.let { Text(it, style = type.listSecond, color = colors.mutedForeground) }
        }
    }
}

@Composable
private fun StepIcon(icon: ImageVector) =
    Icon(icon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(16.dp))

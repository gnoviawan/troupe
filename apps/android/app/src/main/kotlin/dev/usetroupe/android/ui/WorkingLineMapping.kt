package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.spliced
import dev.usetroupe.android.feature.chat.work.PlanItem
import dev.usetroupe.android.feature.chat.work.PlanStatus
import dev.usetroupe.android.feature.chat.work.StripStatus
import dev.usetroupe.android.feature.chat.work.SubagentRowState
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.WorkingLine
import dev.usetroupe.android.feature.chat.work.isSettledPlan

/** The running turn in one line, null while none runs. A message steered into the turn does not start it again. */
internal fun workingLine(
    model: TranscriptModel,
    status: StripStatus,
    plan: List<PlanItem>,
    calls: List<WorkToolCall>,
    subagents: List<SubagentRowState>,
    cwd: String,
): WorkingLine? {
    if (status !is StripStatus.Working) return null
    val prompt = turnPrompt(model)
    val from = prompt?.seq ?: 0L
    val files = WorkMapping.changedFiles(calls.filter { (it.seq ?: 0L) >= from }, cwd)
    return WorkingLine(
        text = activeStep(plan) ?: status.text,
        sinceMs = prompt?.atMs?.takeIf { it > 0 } ?: status.sinceMs,
        files = files.size,
        added = files.sumOf { it.added },
        removed = files.sumOf { it.removed },
        subagents = subagents.count { it.status == SubagentStatus.Running },
    )
}

/** What started the running turn. */
private fun turnPrompt(model: TranscriptModel): TranscriptItem.UserMessage? =
    model.items.filterIsInstance<TranscriptItem.UserMessage>().lastOrNull { !it.steered && !it.spliced }

/**
 * The plan the running turn wrote, while something of it is left to do. One of an older turn, or one that a stop left
 * half done, says nothing about what happens now. When the prompt is above the loaded page, all of the page belongs to
 * the turn, and a plan from before the page can be of any turn.
 */
internal fun runningPlan(model: TranscriptModel, status: StripStatus): List<PlanItem> {
    if (status !is StripStatus.Working) return emptyList()
    val from = (turnPrompt(model) ?: model.items.firstOrNull { it.isMessage && !it.spliced })?.seq ?: 0L
    if (model.items.none { it is TranscriptItem.Plan && it.seq >= from }) return emptyList()
    return WorkMapping.plan(model).takeUnless(::isSettledPlan).orEmpty()
}

private fun activeStep(plan: List<PlanItem>): String? {
    val active = plan.indexOfFirst { it.status == PlanStatus.InProgress }
    return if (active < 0) null else "Step ${active + 1} of ${plan.size}"
}

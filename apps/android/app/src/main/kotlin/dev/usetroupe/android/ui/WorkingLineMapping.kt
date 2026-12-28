package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.feature.chat.work.PlanStatus
import dev.usetroupe.android.feature.chat.work.StripStatus
import dev.usetroupe.android.feature.chat.work.SubagentRowState
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.WorkingLine

/** The running turn in one line, null while none runs. A message steered into the turn does not start it again. */
internal fun workingLine(
    model: TranscriptModel,
    status: StripStatus,
    calls: List<WorkToolCall>,
    subagents: List<SubagentRowState>,
    cwd: String,
): WorkingLine? {
    if (status !is StripStatus.Working) return null
    val prompt = model.items.filterIsInstance<TranscriptItem.UserMessage>().lastOrNull { !it.steered }
    val from = prompt?.seq ?: 0L
    val files = WorkMapping.changedFiles(calls.filter { (it.seq ?: 0L) >= from }, cwd)
    return WorkingLine(
        text = planStep(model, from) ?: status.text,
        sinceMs = prompt?.atMs?.takeIf { it > 0 } ?: status.sinceMs,
        files = files.size,
        added = files.sumOf { it.added },
        removed = files.sumOf { it.removed },
        subagents = subagents.count { it.status == SubagentStatus.Running },
    )
}

/** The active step of the plan this turn wrote; an older turn's plan says nothing about it. */
private fun planStep(model: TranscriptModel, from: Long): String? {
    if (model.items.none { it is TranscriptItem.Plan && it.seq >= from }) return null
    val plan = WorkMapping.plan(model)
    val active = plan.indexOfFirst { it.status == PlanStatus.InProgress }
    return if (active < 0) null else "Step ${active + 1} of ${plan.size}"
}

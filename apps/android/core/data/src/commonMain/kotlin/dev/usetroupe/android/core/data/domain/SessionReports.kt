package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.PlanEntry
import dev.usetroupe.android.core.model.SessionPlanReport
import dev.usetroupe.android.core.model.SessionUsageReport
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.UsageCost
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.json.JsonElement

/*
 * What the agent says of itself and replaces as a whole: how full its context is, and its plan. Both come live
 * (`usage_update`, `plan_update`) and with a history page, which has the newest of the log. The place in the log tells
 * which of two is newer.
 */

/** Whether the report at [seq] is older than the one held from [held]. A report outside the log (`0`) is new. */
internal fun isOlderReport(seq: Long, held: Long): Boolean = seq in 1 until held

/** The model with this context usage. A report without tokens says nothing about it. */
internal fun TranscriptModel.withUsage(seq: Long, used: Long, size: Long, cost: UsageCost?): TranscriptModel {
    if (used <= 0 || size <= 0 || isOlderReport(seq, usageSeq)) return this
    val shown = cost?.takeIf { it.amount > 0 && it.currency.isNotEmpty() }
    return copy(usage = ContextUsage(used, size, shown), usageSeq = maxOf(usageSeq, seq))
}

/** Puts the plan written at [seq] in the place of the one there, or else where the log has it. Without [entries] it goes. */
internal fun MutableList<TranscriptItem>.putPlan(seq: Long, entries: List<PlanEntry>) {
    val index = indexOfFirst { it is TranscriptItem.Plan }
    if (entries.isEmpty()) {
        if (index >= 0) removeAt(index)
        return
    }
    val plan = TranscriptItem.Plan(seq = seq, entries = entries)
    if (index >= 0) {
        this[index] = plan
        return
    }
    val next = if (seq > 0) indexOfFirst { it.seq > seq } else -1
    if (next >= 0) add(next, plan) else add(plan)
}

/**
 * The model with the context usage and the plan of a history [page], unless it heard newer ones. They are no new
 * events: a running reply goes on, and the place from which the stream continues stays.
 */
internal fun TranscriptModel.withReports(page: MaterializedSessionPayload): TranscriptModel {
    val used = page.usage?.read(SessionUsageReport.serializer())?.let { withUsage(it.seq, it.used, it.size, it.cost) } ?: this
    val plan = page.plan?.read(SessionPlanReport.serializer())?.takeUnless { isOlderReport(it.seq, planSeq) } ?: return used
    return used.copy(items = used.items.toMutableList().apply { putPlan(plan.seq, plan.entries) }, planSeq = plan.seq)
}

/** A report that does not parse reads as none. */
private fun <T> JsonElement.read(report: DeserializationStrategy<T>): T? =
    runCatching { TroupeJson.decodeFromJsonElement(report, this) }.getOrNull()

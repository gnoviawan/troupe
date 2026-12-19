package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Immutable

/*
 * Plan bar rules, ported from `lib/plan-session.ts:135-159` and `components/chat/PlanPanel.tsx`.
 */

enum class PlanStatus { Pending, InProgress, Completed, Cancelled }

/** Missing or unknown priority renders `Low` (`PlanPanel.tsx:81-93`). */
enum class PlanPriority(val label: String) { High("High"), Medium("Medium"), Low("Low") }

/** One plan entry (ACP `PlanEntry`, plus the optional `id` and `detail` agents send). */
@Immutable
data class PlanItem(
    val content: String,
    val status: PlanStatus = PlanStatus.Pending,
    val priority: PlanPriority = PlanPriority.Low,
    val id: String? = null,
    /** `entry.detail`, else `entry._meta.detail`: the entry becomes an accordion. */
    val detail: String? = null,
)

/** Keys used to tell a new plan from an update: the text, plus the id when present (`planEntryKeys`). */
fun planEntryKeys(entry: PlanItem): List<String> {
    val keys = mutableListOf("content:${entry.content.trim()}")
    val id = entry.id?.trim()
    if (!id.isNullOrEmpty()) keys += "id:$id"
    return keys
}

/** React key and merge identity: an id wins, else the text (`planEntryIdentity`). */
fun planEntryIdentity(entry: PlanItem): String {
    val id = entry.id?.trim()
    return if (!id.isNullOrEmpty()) "id:$id" else "content:${entry.content.trim()}"
}

private fun isSettledStatus(status: PlanStatus) = status == PlanStatus.Completed || status == PlanStatus.Cancelled

/** The list has items and none is still to do or running (`isSettledPlan`). */
fun isSettledPlan(entries: List<PlanItem>): Boolean = entries.isNotEmpty() && entries.all { isSettledStatus(it.status) }

/** Both lists are non-empty and share no entry: a new plan (`isNewPlanList`). */
fun isNewPlanList(previousIds: List<String>, nextIds: List<String>): Boolean {
    if (previousIds.isEmpty() || nextIds.isEmpty()) return false
    val previous = previousIds.toSet()
    return nextIds.none { it in previous }
}

/**
 * What an entries change does to the collapse state (`PlanPanel.tsx:119-140`): a new plan opens
 * unless already finished, a plan that just finished closes, anything else keeps the user's choice.
 * Null means no change.
 */
fun planCollapseOnChange(previous: List<PlanItem>, next: List<PlanItem>): Boolean? {
    val previousIds = previous.flatMap(::planEntryKeys)
    val ids = next.flatMap(::planEntryKeys)
    if (previousIds.isEmpty() || ids.isEmpty()) return null
    val settled = isSettledPlan(next)
    if (isNewPlanList(previousIds, ids)) return settled
    if (settled && !isSettledPlan(previous)) return true
    return null
}

/** "Plan, 2 of 5 tasks, task in progress" (`PlanPanel.tsx:144-146,169-171`). */
fun planAccessibleLabel(entries: List<PlanItem>): String {
    val completed = entries.count { it.status == PlanStatus.Completed }
    val inProgress = entries.count { it.status == PlanStatus.InProgress }
    val taskLabel = if (entries.size == 1) "task" else "tasks"
    val inProgressLabel = if (inProgress == 1) "task in progress" else "$inProgress tasks in progress"
    return "Plan, $completed of ${entries.size} $taskLabel" + if (inProgress > 0) ", $inProgressLabel" else ""
}

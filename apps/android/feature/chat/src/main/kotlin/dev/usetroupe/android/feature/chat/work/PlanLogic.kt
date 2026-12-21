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

/** React key and merge identity: an id wins, else the text (`planEntryIdentity`). */
fun planEntryIdentity(entry: PlanItem): String {
    val id = entry.id?.trim()
    return if (!id.isNullOrEmpty()) "id:$id" else "content:${entry.content.trim()}"
}

private fun isSettledStatus(status: PlanStatus) = status == PlanStatus.Completed || status == PlanStatus.Cancelled

/** The list has items and none is still to do or running (`isSettledPlan`). */
fun isSettledPlan(entries: List<PlanItem>): Boolean = entries.isNotEmpty() && entries.all { isSettledStatus(it.status) }

package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallStatus

/*
 * How a turn's steps lay out, ported from `components/chat/TurnSteps.tsx:21-132`.
 */

/** Steps a turn shows at first, and how many each "Show earlier" adds (`TurnSteps.tsx:22-23`). */
const val TURN_STEP_WINDOW = 40
const val TURN_STEP_PAGE = 50

/** One contiguous run of thoughts and tool calls between two narration messages (`WorkRun`). */
data class WorkRun(val items: List<TimelineItem>, val summary: ToolActivitySummary, val failed: Boolean) {
    val firstKey: String get() = items.first().key
    val lastKey: String get() = items.last().key
}

/** Subagents launched between two narration messages, drawn at the first one's place (`SubagentRun`). */
data class SubagentRun(val key: String, val calls: List<WorkToolCall>)

/** `TurnStepLayout`: the turn's diffstat over every call, plus each member's run or group by key. */
data class TurnStepLayout(
    val summary: ToolActivitySummary?,
    val workRuns: Map<String, WorkRun>,
    val subagentGroups: Map<String, SubagentRun>,
) {
    /** Distinct subagent groups in launch order: a folded turn pins them under its header. */
    val pinnedGroups: List<SubagentRun> get() = subagentGroups.values.distinctBy { it.key }
}

/**
 * Each contiguous run of thoughts and tool calls gets its own disclosure, so narration between two
 * runs keeps its seat. A run with no tool call gets no summary, so a lone thought renders bare.
 * Subagent calls break runs and group together until narration (`layoutTurnSteps`, `:60-104`).
 */
fun layoutTurnSteps(items: List<TimelineItem>): TurnStepLayout {
    val allCalls = ArrayList<WorkToolCall>()
    val runs = HashMap<String, WorkRun>()
    var run: MutableList<TimelineItem>? = null
    // A group's members are final only once it closes, so collect members first.
    var group: GroupAcc? = null
    val groupMembers = ArrayList<Pair<String, GroupAcc>>()

    fun flush() {
        val members = run
        if (members != null) {
            val calls = members.mapNotNull { (it as? TimelineItem.Tool)?.tool }
            val runSummary = if (calls.isNotEmpty()) summarizeToolActivity(calls, thoughts = members.size - calls.size) else null
            if (runSummary != null) {
                val entry = WorkRun(
                    items = members.toList(),
                    summary = runSummary,
                    failed = members.any { it is TimelineItem.Tool && it.tool.status == ToolCallStatus.Failed },
                )
                for (member in members) runs[member.key] = entry
            }
        }
        run = null
    }

    for (item in items) {
        if (item is TimelineItem.Tool) allCalls += item.tool
        if (item is TimelineItem.Tool && item.tool.isSubagentCall) {
            val open = group ?: GroupAcc(item.key).also {
                flush()
                group = it
            }
            open.calls += item.tool
            groupMembers += item.key to open
        } else if (item is TimelineItem.Tool || item is TimelineItem.ThoughtGroup) {
            val open = run ?: mutableListOf<TimelineItem>().also { run = it }
            open += item
        } else {
            flush()
            group = null
        }
    }
    flush()
    val built = HashMap<String, SubagentRun>()
    val groups = LinkedHashMap<String, SubagentRun>()
    for ((memberKey, acc) in groupMembers) {
        groups[memberKey] = built.getOrPut(acc.key) { SubagentRun(acc.key, acc.calls.toList()) }
    }
    return TurnStepLayout(summarizeToolActivity(allCalls), runs, groups)
}

private class GroupAcc(val key: String) {
    val calls = ArrayList<WorkToolCall>()
}

/** What the step window hides: the count and the keys of the oldest steps past [stepLimit]. */
data class HiddenSteps(val count: Int, val keys: Set<String>)

/**
 * Steps are runs (at their first item), subagent groups (at their first member), bare thoughts and
 * narration; everything past the newest [stepLimit] hides (`TurnSteps.tsx:166-178`).
 */
fun hiddenSteps(items: List<TimelineItem>, layout: TurnStepLayout, stepLimit: Int): HiddenSteps {
    val stepKeys = items.filter { item ->
        val run = layout.workRuns[item.key]
        if (run != null) return@filter run.firstKey == item.key
        val group = layout.subagentGroups[item.key]
        if (group != null) return@filter group.key == item.key
        item is TimelineItem.ThoughtGroup || item is TimelineItem.Message
    }.map { it.key }
    val hidden = maxOf(0, stepKeys.size - stepLimit)
    return HiddenSteps(hidden, stepKeys.take(hidden).toSet())
}

/** "Show 3 earlier steps" (`TurnSteps.tsx:191`). */
fun showEarlierLabel(count: Int): String = "Show $count earlier ${if (count == 1) "step" else "steps"}"

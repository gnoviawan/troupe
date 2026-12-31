package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.domain.ModeReach
import dev.usetroupe.android.core.data.domain.modeReach

private val NUMBERED = Regex("""^(#{1,6}\s+)?\**(?:Step\s+)?(\d{1,3})[.:)]\**\s+(.+)$""")
private val BULLET = Regex("""^[-*+]\s+(?:\[[ xX]]\s+)?(.+)$""")
private val LINK = Regex("""\[([^\]]+)]\([^)]*\)""")
private val MARKS = Regex("""\*\*|__|`""")

/**
 * The steps of a plan that an agent wrote in Markdown: its numbered headings, else its longest numbered list, else
 * the bullets of a plan that is nothing but a list. Empty when it is written as text, which then shows as it is.
 */
fun planSteps(plan: String): List<String> {
    var code = false
    val lines = plan.lines().map { it.trimEnd() }.filter { line ->
        val fence = line.trimStart().startsWith("```")
        if (fence) code = !code
        !fence && !code && line.isNotBlank()
    }
    val numbered = lines.mapNotNull(NUMBERED::matchEntire)
    val runs = numbered.groupBy { it.groupValues[1].isNotEmpty() }.mapValues { (_, found) -> longestRun(found) }
    val steps = runs[true]?.takeIf { it.size > 1 } ?: runs[false]?.takeIf { it.size > 1 }
        ?: lines.mapNotNull { BULLET.matchEntire(it)?.groupValues?.get(1) }.takeIf { found -> found.size > 1 && found.size >= lines.count { !it.startsWith(" ") && !it.startsWith("#") } }
    return steps.orEmpty().map { it.replace(LINK, "$1").replace(MARKS, "").trim() }
}

/** A list starts again at a lower number, so a plan can hold several. */
private fun longestRun(found: List<MatchResult>): List<String> {
    val runs = mutableListOf<MutableList<String>>()
    var last = Int.MAX_VALUE
    found.forEach { match ->
        val number = match.groupValues[2].toInt()
        if (number <= last) runs += mutableListOf<String>()
        runs.last() += match.groupValues[3]
        last = number
    }
    return runs.maxByOrNull { it.size }.orEmpty()
}

/**
 * What a tap on a button of a plan does: [start] goes on without a question for each change, [askFirst] goes on and
 * asks. An agent that only goes on and asks has just [start].
 */
@Immutable
data class PlanAnswers(
    val start: PermissionChoice?,
    val askFirst: PermissionChoice?,
    val notYet: RejectAction,
    val others: List<PermissionChoice>,
)

/**
 * Start is the least that [options] let the agent do on its own, whatever comes first, and rather one that keeps the
 * conversation. What this app has no word for keeps the agent's name.
 */
fun planAnswers(options: List<PermissionChoice>, agentId: String?): PlanAnswers {
    val once = options.firstOrNull { it.kind == PermissionKind.AllowOnce }
    val free = options.filter { it.kind == PermissionKind.AllowAlways }
        .minWithOrNull(compareBy({ it.reach(agentId) }, { "clear context" in it.name.lowercase() }))
    val start = free ?: once
    val askFirst = once.takeIf { free != null }
    val notYet = decisionLayout(options).reject
    return PlanAnswers(start, askFirst, notYet, others = options.filter { it != start && it != askFirst && it.optionId != notYet.optionId })
}

/** How far the agent goes on its own after this answer to a plan: by the mode its id names, else by its words. */
internal fun PermissionChoice.reach(agentId: String?): ModeReach {
    val byId = modeReach(agentId, optionId.removePrefix("exit-plan-"))
    return when {
        byId != ModeReach.Unknown -> byId
        modeReach(agentId, name) == ModeReach.NeverAsks -> ModeReach.NeverAsks
        "accept edits" in name.lowercase() -> ModeReach.Partly
        else -> ModeReach.Unknown
    }
}

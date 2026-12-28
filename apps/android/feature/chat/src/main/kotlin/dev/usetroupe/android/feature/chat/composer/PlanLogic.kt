package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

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

/** The plan is nothing but [steps]: the card shows all of it when it shows them. */
internal fun isOnlySteps(plan: String, steps: List<String>): Boolean = plan.lines().count { it.isNotBlank() && !it.startsWith("#") } <= steps.size

/** What a tap on a button of a plan does: [start] goes on without a question for each change, [askFirst] goes on and asks. */
@Immutable
data class PlanAnswers(
    val start: PermissionChoice?,
    val askFirst: PermissionChoice?,
    val notYet: RejectAction,
    val others: List<PermissionChoice>,
)

/** An agent that gives one way to go on has only Start. What this app has no word for keeps the agent's name. */
fun planAnswers(options: List<PermissionChoice>): PlanAnswers {
    val layout = decisionLayout(options)
    val free = layout.always
    val once = layout.primary
    return PlanAnswers(start = free ?: once, askFirst = once.takeIf { free != null }, notYet = layout.reject, others = layout.quiet)
}

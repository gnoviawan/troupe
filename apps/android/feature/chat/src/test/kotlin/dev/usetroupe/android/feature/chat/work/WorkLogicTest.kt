package dev.usetroupe.android.feature.chat.work

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The diff (`tool-call-format.ts`), the formats and the plan rules. */
class WorkLogicTest {
    private fun DiffLine.render(): String {
        val sign = when (type) {
            DiffLineType.Added -> "+"
            DiffLineType.Removed -> "-"
            DiffLineType.Context -> " "
        }
        return "$sign${newLine ?: oldLine ?: ""}:$text"
    }

    private fun numbered(range: IntRange, edits: Map<Int, String> = emptyMap()) =
        range.joinToString("") { (edits[it] ?: "l$it") + "\n" }

    @Test
    fun newAndDeletedFilesAreAllOneSide() {
        assertEquals(listOf("+1:a", "+2:b"), diffLines(null, "a\nb\n").map { it.render() })
        assertEquals(listOf("+1:a"), diffLines("", "a").map { it.render() })
        assertEquals(listOf("-1:a", "-2:b"), diffLines("a\r\nb\r\n", "").map { it.render() })
        assertEquals(LineStat(2, 0), diffLineCounts(null, "a\nb\n"))
        assertEquals(LineStat(0, 2), diffLineCounts("a\nb", ""))
    }

    @Test
    fun anEditShowsThreeLinesOfContext() {
        val lines = diffLines(numbered(1..10), numbered(1..10, mapOf(5 to "E")))
        assertEquals(
            listOf(" 2:l2", " 3:l3", " 4:l4", "-5:l5", "+5:E", " 6:l6", " 7:l7", " 8:l8"),
            lines.map { it.render() },
        )
        assertEquals(DiffChange(index = 3, line = 5), firstChange(lines))
        assertEquals(LineStat(1, 1), diffLineCounts(numbered(1..10), numbered(1..10, mapOf(5 to "E"))))
    }

    @Test
    fun farApartChangesFoldTheMiddle() {
        val lines = diffLines(numbered(1..20), numbered(1..20, mapOf(2 to "X", 18 to "Y")))
        assertEquals(
            listOf(
                " 1:l1", "-2:l2", "+2:X", " 3:l3", " 4:l4", " 5:l5", " :$DIFF_FOLD",
                " 15:l15", " 16:l16", " 17:l17", "-18:l18", "+18:Y", " 19:l19", " 20:l20",
            ),
            lines.map { it.render() },
        )
        assertEquals(LineStat(2, 2), diffLineCounts(numbered(1..20), numbered(1..20, mapOf(2 to "X", 18 to "Y"))))
    }

    @Test
    fun aRemovalSitsAfterTheLastNewLine() {
        val lines = diffLines("a\nb\nc\n", "a\nc\n")
        assertEquals(listOf(" 1:a", "-2:b", " 2:c"), lines.map { it.render() })
        assertEquals(DiffChange(1, 2), firstChange(lines))
        assertNull(firstChange(diffLines("a\n", "a\n")))
    }

    @Test
    fun bigEditsStayBounded() {
        // Past the LCS bound the anchor chain still finds the one changed line.
        val old = (1..3000).joinToString("\n") { "line $it" }
        val new = old.replace("line 1500\n", "line 1500 changed\n").replace("line 10\n", "ten\n")
        assertEquals(LineStat(2, 2), diffLineCounts(old, new))
    }

    @Test
    fun turnDurations() {
        assertNull(formatTurnDuration(null))
        assertEquals("1s", formatTurnDuration(200))
        assertEquals("2s", formatTurnDuration(1_500))
        assertEquals("1m 5s", formatTurnDuration(65_000))
        assertEquals("1h 2m 3s", formatTurnDuration(3_723_000))
        assertEquals("Worked", turnActivityLabel(active = false, durationMs = null))
        assertEquals("Retrying, attempt 2", opencodeStatusLine(2, "started"))
        assertNull(opencodeStatusLine(null, null))
    }

    @Test
    fun toolAndSubagentTimes() {
        assertEquals("250ms", formatToolDuration(250))
        assertEquals("1.2s", formatToolDuration(1_234))
        assertEquals("59.9s", formatToolDuration(59_900))
        assertEquals("75s", formatToolDuration(75_000))
        assertEquals("42s", formatSubagentElapsed(42_900))
        assertEquals("3m 05s", formatSubagentElapsed(185_000))
        assertEquals("1h 02m", formatSubagentElapsed(3_720_000))
        assertEquals("0s", formatSubagentElapsed(-5))
        assertEquals("842 tok", formatTokens(842.0))
        assertEquals("1k tok", formatTokens(1_000.0))
        assertEquals("37.8k tok", formatTokens(37_800.0))
        assertEquals("1.2M tok", formatTokens(1_200_000.0))
    }

    @Test
    fun countsAndSummaries() {
        val counts = countSubagents(listOf(SubagentStatus.Done, SubagentStatus.Running, SubagentStatus.Done))
        assertEquals("1 working, 2 done", subagentCountSummary(counts))
        assertEquals(3, counts.total)
        assertEquals("Needs input", subagentStatusWord(SubagentStatus.Running, waiting = true))
        assertEquals("Stopped", subagentStatusWord(SubagentStatus.Stopped))
        assertEquals("Waiting on 1 background subagent", subagentWaitingLabel(1))
        assertEquals("Waiting on 3 background subagents", subagentWaitingLabel(3))
        assertNull(subagentWaitingLabel(0))
        assertEquals("1 running, 2 ended", backgroundSummary(1, 2))
        assertEquals("2 ended", backgroundSummary(0, 2))
        assertEquals("1 command running in the background", backgroundHint(1))
        assertEquals("2 commands running in the background", backgroundHint(2))
        assertEquals("3 changed files", plural(3, "changed file"))
        assertEquals("1 file", plural(1, "file"))
        assertEquals(2, thoughtLineCount("one\n\n  \ntwo\n"))
        val thoughts = listOf(
            WorkMessage.text("a", MessageRole.Thought, "first"),
            WorkMessage.text("b", MessageRole.Thought, ""),
            WorkMessage.text("c", MessageRole.Thought, "second"),
        )
        assertEquals("first\n\nsecond", thoughtText(thoughts))
    }

    @Test
    fun planRules() {
        val plan = listOf(
            PlanItem("Read the auth module", PlanStatus.Completed, PlanPriority.High),
            PlanItem("Cover login with tests", PlanStatus.InProgress, PlanPriority.Medium),
            PlanItem("Update the changelog", id = "t3"),
        )
        assertEquals("Plan, 1 of 3 tasks, task in progress", planAccessibleLabel(plan))
        assertEquals("Plan, 0 of 1 task", planAccessibleLabel(listOf(PlanItem("x"))))
        assertEquals(listOf("content:Update the changelog", "id:t3"), planEntryKeys(plan[2]))
        assertEquals("id:t3", planEntryIdentity(plan[2]))
        assertFalse(isSettledPlan(plan))
        assertFalse(isSettledPlan(emptyList()))
        val done = plan.map { it.copy(status = PlanStatus.Completed) }
        assertTrue(isSettledPlan(done))
        // A plan that just finished closes; an in-place update keeps the reader's choice.
        assertEquals(true, planCollapseOnChange(plan, done))
        assertNull(planCollapseOnChange(plan, plan.take(2)))
        // A new plan (no shared entry) opens, unless it is already finished.
        val fresh = listOf(PlanItem("Ship it", PlanStatus.Pending))
        assertEquals(false, planCollapseOnChange(plan, fresh))
        assertEquals(true, planCollapseOnChange(plan, fresh.map { it.copy(status = PlanStatus.Completed) }))
        assertNull(planCollapseOnChange(emptyList(), fresh))
        assertTrue(isNewPlanList(listOf("a"), listOf("b")))
        assertFalse(isNewPlanList(listOf("a"), emptyList()))
    }
}

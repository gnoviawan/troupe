package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** `layoutTurnSteps` and the step window (`components/chat/TurnSteps.tsx:21-192`). */
class TurnStepLayoutTest {
    private fun thoughts(id: String) =
        TimelineItem.ThoughtGroup(id, listOf(WorkMessage.text(id, MessageRole.Thought, "hmm")))

    private fun narration(id: String) = TimelineItem.Message(id, WorkMessage.text(id, MessageRole.Agent, "text $id"))

    private fun call(
        id: String,
        kind: ToolKind = ToolKind.Execute,
        status: ToolCallStatus = ToolCallStatus.Completed,
        subagent: SubagentInfo? = null,
    ) = TimelineItem.Tool(id, WorkToolCall(id, title = id, kind = kind, status = status, subagent = subagent))

    private val items = listOf(
        thoughts("tg1"),
        call("c1"),
        call("c2"),
        thoughts("tg2"),
        narration("m1"),
        thoughts("tg3"),
        narration("m2"),
        call("s1", subagent = SubagentInfo("Review the store")),
        call("s2", subagent = SubagentInfo("Review the host")),
        narration("m3"),
        call("c3", kind = ToolKind.Read, status = ToolCallStatus.Failed),
    )

    @Test
    fun narrationSplitsRunsAndALoneThoughtStaysBare() {
        val layout = layoutTurnSteps(items)
        val run = layout.workRuns.getValue("tg1")
        assertEquals(listOf("tg1", "c1", "c2", "tg2"), run.items.map { it.key })
        assertEquals("Thought 2 times, ran 2 commands", run.summary.label)
        assertFalse(run.failed)
        assertSame(run, layout.workRuns["tg2"])
        assertNull(layout.workRuns["tg3"])
        assertNull(layout.workRuns["m1"])
        val failedRun = layout.workRuns.getValue("c3")
        assertTrue(failedRun.failed)
        assertEquals("Read 1 file", failedRun.summary.label)
    }

    @Test
    fun subagentsGroupUntilNarration() {
        val layout = layoutTurnSteps(items)
        val group = layout.subagentGroups.getValue("s2")
        assertEquals("s1", group.key)
        assertEquals(listOf("s1", "s2"), group.calls.map { it.toolCallId })
        assertSame(group, layout.subagentGroups["s1"])
        assertEquals(listOf("s1"), layout.pinnedGroups.map { it.key })
        assertNull(layout.workRuns["s1"])
    }

    @Test
    fun theTurnSummaryCoversEveryCall() {
        assertEquals("Ran 2 commands, ran 2 agents, read 1 file", layoutTurnSteps(items).summary?.label)
        assertNull(layoutTurnSteps(listOf(narration("m"))).summary)
    }

    @Test
    fun theWindowHidesTheOldestSteps() {
        val layout = layoutTurnSteps(items)
        val hidden = hiddenSteps(items, layout, stepLimit = 3)
        assertEquals(4, hidden.count)
        assertEquals(setOf("tg1", "m1", "tg3", "m2"), hidden.keys)
        assertEquals(0, hiddenSteps(items, layout, TURN_STEP_WINDOW).count)
        assertEquals("Show 4 earlier steps", showEarlierLabel(hidden.count))
        assertEquals("Show 1 earlier step", showEarlierLabel(1))
    }
}

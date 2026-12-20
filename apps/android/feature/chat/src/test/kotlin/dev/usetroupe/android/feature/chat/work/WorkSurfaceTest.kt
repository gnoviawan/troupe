package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The live strip's counts and the Work sheet's tabs (mockup `chat-working`, `d-plan`, `d-subagent-detail`). */
class WorkSurfaceTest {
    private val plan = listOf(
        PlanItem("a", PlanStatus.Completed),
        PlanItem("b", PlanStatus.Completed),
        PlanItem("c", PlanStatus.InProgress),
        PlanItem("d", PlanStatus.Pending),
    )

    private fun subagent(id: String, status: SubagentStatus) = SubagentRowState(id, id, status)

    private fun command(id: String, state: BackgroundCommandState) = BackgroundCommand(id, id, "run $id", 0, state)

    @Test
    fun planCountsTheStepInProgressThenTheSettledOnes() {
        assertEquals(PlanProgress(step = 3, total = 4, done = 2), planProgress(plan))
        val waiting = plan.map { if (it.status == PlanStatus.InProgress) it.copy(status = PlanStatus.Pending) else it }
        assertEquals(PlanProgress(step = 2, total = 4, done = 2), planProgress(waiting))
        val cancelled = plan.map { it.copy(status = PlanStatus.Cancelled) }
        assertEquals(PlanProgress(step = 4, total = 4, done = 4), planProgress(cancelled))
        assertNull(planProgress(emptyList()))
    }

    @Test
    fun theStripSumsChangesAndCountsSubagents() {
        val strip = liveStrip(
            status = StripStatus.Working("Running bun test login"),
            plan = plan,
            changes = ChangesUiState(
                listOf(
                    ChangedFile("a.ts", "", added = 12, removed = 1),
                    ChangedFile("b.ts", "", added = 1, unseen = true),
                ),
            ),
            subagents = listOf(subagent("s1", SubagentStatus.Running), subagent("s2", SubagentStatus.Done)),
            background = listOf(command("x1", BackgroundCommandState.Running), command("x2", BackgroundCommandState.Ended)),
        )
        assertEquals(ChangesCount(files = 2, added = 13, removed = 1, unseen = true), strip.changes)
        assertEquals(2, strip.subagents)
        assertTrue(strip.subagentsRunning)
        assertEquals(1, strip.backgroundRunning)
        assertEquals("Running bun test login", strip.statusText)
        assertTrue(strip.visible)
        assertEquals(
            "Running bun test login. Plan step 3 of 4. 2 changed files, 13 added, 1 removed, new. 2 subagents",
            strip.label,
        )
    }

    @Test
    fun aQuickChatHasNoChangesSegmentOrTab() {
        val strip = liveStrip(StripStatus.Idle, emptyList(), ChangesUiState(listOf(ChangedFile("a.ts", "", 1)), hidden = true), emptyList(), emptyList())
        assertNull(strip.changes)
        assertFalse(strip.visible)
        assertEquals(listOf(WorkTab.Plan, WorkTab.Subagents, WorkTab.Background), workTabs(changesHidden = true))
        assertEquals(WorkTab.entries, workTabs(changesHidden = false))
    }

    @Test
    fun anIdleStripSaysWhatRunsInTheBackground() {
        val strip = liveStrip(StripStatus.Idle, emptyList(), ChangesUiState(), emptyList(), listOf(command("x1", BackgroundCommandState.Running)))
        assertTrue(strip.visible)
        assertEquals(backgroundHint(1), strip.statusText)
    }

    @Test
    fun aSubagentScreenAlwaysShowsTheParentSegment() {
        val strip = liveStrip(StripStatus.Idle, emptyList(), ChangesUiState(), emptyList(), emptyList(), parent = "Fix the flaky login test")
        assertTrue(strip.visible)
        assertEquals("Fix the flaky login test", strip.parent)
    }

    @Test
    fun theStripIgnoresTheClock() {
        val state = WorkFakes.chatWorking.state
        assertEquals(state.strip, state.copy(nowMs = state.nowMs + 1_000).strip)
    }

    @Test
    fun eachSegmentOpensItsOwnTab() {
        val strip = WorkFakes.chatWorking.state.strip
        val tabs = WorkTab.entries
        val closed = WorkSheet()
        assertEquals(WorkSheet(open = true, tab = WorkTab.Plan), closed.onTap(StripTap.Plan, strip, tabs))
        assertEquals(WorkSheet(open = true, tab = WorkTab.Changes), closed.onTap(StripTap.Changes, strip, tabs))
        assertEquals(WorkSheet(open = true, tab = WorkTab.Subagents), closed.onTap(StripTap.Subagents, strip, tabs))
    }

    @Test
    fun theStatusOpensTheTabThatExplainsIt() {
        val tabs = WorkTab.entries
        val sheet = WorkSheet()
        assertEquals(WorkTab.Plan, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Working("x"), plan = PlanProgress(1, 2, 0)), tabs).tab)
        assertEquals(WorkTab.Changes, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Working("x"), changes = ChangesCount(1, 1, 0, false)), tabs).tab)
        assertEquals(WorkTab.Subagents, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Working("x"), subagents = 1), tabs).tab)
        assertEquals(WorkTab.Background, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Idle, plan = PlanProgress(1, 2, 0), backgroundRunning = 1), tabs).tab)
        assertEquals(WorkTab.Background, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Failed("lint failed")), tabs).tab)
    }

    @Test
    fun aTabTheChatLacksFallsBackToTheFirst() {
        val tabs = workTabs(changesHidden = true)
        assertEquals(WorkTab.Plan, WorkSheet().onTap(StripTap.Changes, LiveStrip(), tabs).tab)
    }

    @Test
    fun selectingAndClosingKeepTheTab() {
        val open = WorkSheet(open = true, tab = WorkTab.Plan).select(WorkTab.Background)
        assertEquals(WorkSheet(open = true, tab = WorkTab.Background), open)
        assertEquals(WorkSheet(open = false, tab = WorkTab.Background), open.close())
    }
}

package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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
    fun theStripCountsEachSegmentAndMarksWhatRuns() {
        val strip = liveStrip(
            status = StripStatus.Working("Running tests"),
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
        assertEquals(SegmentCount(2, running = true), strip.subagents)
        assertEquals(SegmentCount(2, running = true), strip.background)
        assertEquals("Running tests", strip.statusText)
        assertTrue(strip.visible)
        assertEquals(
            "Running tests. 2 subagents, running. 2 background commands, running. 2 changed files, new",
            strip.label,
        )
    }

    @Test
    fun anIdleChatShowsOnlyItsSegmentsAndNothingWhenThereIsNothingToCount() {
        val strip = liveStrip(StripStatus.Idle, ChangesUiState(listOf(ChangedFile("a.ts", "", 3))), listOf(subagent("s", SubagentStatus.Done)), emptyList())
        assertNotNull(strip.changes)
        assertTrue("the segments still open the Work sheet after the turn", strip.visible)
        assertNull("no word, no spinner", strip.statusText)
        assertFalse(liveStrip(StripStatus.Idle, ChangesUiState(), emptyList(), emptyList()).visible)
        assertFalse("a quick chat's hidden changes do not count", liveStrip(StripStatus.Idle, ChangesUiState(listOf(ChangedFile("a.ts", "", 3)), hidden = true), emptyList(), emptyList()).visible)
    }

    @Test
    fun aFailedStepKeepsTheStripUp() {
        assertTrue(liveStrip(StripStatus.Failed("bun run lint failed"), ChangesUiState(), emptyList(), emptyList()).visible)
    }

    @Test
    fun aQuickChatHasNoChangesSegmentOrTab() {
        val strip = liveStrip(StripStatus.Working("Editing"), ChangesUiState(listOf(ChangedFile("a.ts", "", 1)), hidden = true), emptyList(), emptyList())
        assertNull(strip.changes)
        assertEquals(listOf(WorkTab.Subagents, WorkTab.Background), workTabs(changesHidden = true))
        assertEquals(listOf(WorkTab.Changes, WorkTab.Subagents, WorkTab.Background), workTabs(changesHidden = false))
    }

    @Test
    fun anIdleStripSaysWhatStillRunsInShortWords() {
        val background = liveStrip(StripStatus.Idle, ChangesUiState(), emptyList(), listOf(command("x1", BackgroundCommandState.Running)))
        assertTrue(background.visible)
        assertEquals(STRIP_WORD_BACKGROUND, background.statusText)
        val subagents = liveStrip(StripStatus.Idle, ChangesUiState(), listOf(subagent("s", SubagentStatus.Running)), emptyList())
        assertEquals(STRIP_WORD_SUBAGENTS, subagents.statusText)
        listOf(STRIP_WORD_BACKGROUND, STRIP_WORD_SUBAGENTS).forEach { assertTrue("$it fits the strip", it.length <= 18) }
        assertEquals("the short word when it does not fit beside three segments", STRIP_WORD_WAITING, subagents.shortStatusText)
        assertNull("In background is short already", background.shortStatusText)
        assertEquals(STRIP_WORD_WAITING, LiveStrip(StripStatus.Working("2 subagents working", short = STRIP_WORD_WAITING)).shortStatusText)
        assertNull(LiveStrip(StripStatus.Working("Running tests")).shortStatusText)
    }

    @Test
    fun aSubagentScreenAlwaysShowsTheParentSegment() {
        val strip = liveStrip(StripStatus.Idle, ChangesUiState(), emptyList(), emptyList(), parent = "Fix the flaky login test")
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
        assertEquals(WorkSheet(open = true, tab = WorkTab.Changes), closed.onTap(StripTap.Changes, strip, tabs))
        assertEquals(WorkSheet(open = true, tab = WorkTab.Subagents), closed.onTap(StripTap.Subagents, strip, tabs))
        assertEquals(WorkSheet(open = true, tab = WorkTab.Background), closed.onTap(StripTap.Background, strip, tabs))
    }

    @Test
    fun theStatusOpensTheTabThatExplainsIt() {
        val tabs = WorkTab.entries
        val sheet = WorkSheet()
        val changes = ChangesCount(1, 1, 0, false)
        assertEquals(WorkTab.Subagents, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Working("x"), changes = changes, subagents = SegmentCount(1, true)), tabs).tab)
        assertEquals(WorkTab.Background, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Idle, changes = changes, background = SegmentCount(1, true)), tabs).tab)
        assertEquals(WorkTab.Changes, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Working("x"), changes = changes), tabs).tab)
        assertEquals(WorkTab.Background, sheet.onTap(StripTap.Status, LiveStrip(StripStatus.Failed("lint failed")), tabs).tab)
    }

    @Test
    fun aTabTheChatLacksFallsBackToTheFirst() {
        val tabs = workTabs(changesHidden = true)
        assertEquals(WorkTab.Subagents, WorkSheet().onTap(StripTap.Changes, LiveStrip(), tabs).tab)
        assertEquals(WorkSheet(open = true, tab = WorkTab.Subagents), WorkSheet().openOn(WorkTab.Changes, tabs))
    }

    @Test
    fun selectingAndClosingKeepTheTab() {
        val open = WorkSheet(open = true, tab = WorkTab.Changes).select(WorkTab.Background)
        assertEquals(WorkSheet(open = true, tab = WorkTab.Background), open)
        assertEquals(WorkSheet(open = false, tab = WorkTab.Background), open.close())
    }

    @Test
    fun eachTabCountsItsRows() {
        val state = WorkFakes.backgroundV2
        assertEquals(3, state.tabCount(WorkTab.Changes))
        assertEquals(2, state.tabCount(WorkTab.Subagents))
        assertEquals(3, state.tabCount(WorkTab.Background))
        assertNull(ChatWorkUiState().tabCount(WorkTab.Changes))
    }

    @Test
    fun theChangesHeadingSaysWhereTheListCameFrom() {
        assertEquals("This chat · 3 files, not committed", changesHeading(WorkFakes.gitChanges.changes))
        assertEquals("This chat · 1 file", changesHeading(ChangesUiState(listOf(ChangedFile("a.ts", "")))))
        assertTrue(discardQuestion(3).startsWith("Discard changes in 3 files?"))
    }

    @Test
    fun aBackgroundRowSaysHowItEndedInWords() {
        val rows = WorkFakes.backgroundV2.background
        val now = WorkFakes.NOW
        assertEquals(listOf(CommandOutcome.Running, CommandOutcome.Passed, CommandOutcome.Failed), rows.map { it.outcome() })
        assertEquals("4m 00s", rows[0].detail(now))
        assertEquals("Passed · exit 0 · 38s", rows[1].detail(now))
        assertEquals("Failed · exit 1 · 6s", rows[2].detail(now))
    }

    @Test
    fun thePlanDockNamesTheStepInProgress() {
        assertEquals("3 of 4", planHeader(planProgress(plan)!!))
        assertEquals("c", planCurrent(plan)?.content)
        assertEquals("d", planCurrent(plan.map { if (it.status == PlanStatus.InProgress) it.copy(status = PlanStatus.Completed) else it })?.content)
    }
}

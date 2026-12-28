package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The words of the line over the input, and what the Work sheet shows (mockups `c-work`, `t-work`). */
class WorkSurfaceTest {
    private val plan = listOf(
        PlanItem("a", PlanStatus.Completed),
        PlanItem("b", PlanStatus.Completed),
        PlanItem("c", PlanStatus.InProgress),
        PlanItem("d", PlanStatus.Pending),
    )
    private val files = ChangesUiState(listOf(ChangedFile("a.ts", "", added = 12, removed = 1), ChangedFile("b.ts", "", added = 1, unseen = true)))

    private fun subagent(id: String, status: SubagentStatus) = SubagentRowState(id, id, status)

    private fun command(id: String, state: BackgroundCommandState) = BackgroundRow(BackgroundCommand(id, id, "run $id", 0, state))

    @Test
    fun planCountsTheStepInProgressThenTheSettledOnes() {
        assertEquals(PlanProgress(step = 3, total = 4, done = 2), planProgress(plan))
        val waiting = plan.map { if (it.status == PlanStatus.InProgress) it.copy(status = PlanStatus.Pending) else it }
        assertEquals(PlanProgress(step = 2, total = 4, done = 2), planProgress(waiting))
        val cancelled = plan.map { it.copy(status = PlanStatus.Cancelled) }
        assertEquals(PlanProgress(step = 4, total = 4, done = 4), planProgress(cancelled))
        assertNull(planProgress(emptyList()))
        assertEquals("Step 3 of 4", planWords(planProgress(plan)!!))
        assertEquals("2 of 4 done", planWords(planProgress(waiting)!!))
    }

    @Test
    fun theShortPlanIsTheStepInProgressWithItsNeighbours() {
        fun shown(active: Int, of: Int = 30) =
            shortPlan(List(of) { PlanItem("$it", if (it < active) PlanStatus.Completed else if (it == active) PlanStatus.InProgress else PlanStatus.Pending) }).map { it.content }
        assertEquals(listOf("0", "1", "2"), shown(0))
        assertEquals(listOf("14", "15", "16"), shown(15))
        assertEquals(listOf("27", "28", "29"), shown(29))
        assertEquals("all of it is done", listOf("27", "28", "29"), shown(30))
        assertEquals(listOf("0", "1"), shown(1, of = 2))
        assertEquals("the next one to do when none is in progress", listOf("b", "d", "e"), shortPlan(plan.filter { it.content != "c" } + PlanItem("e", PlanStatus.Pending)).map { it.content })
    }

    @Test
    fun theRunningTurnSaysItsStepItsTimeAndWhatTheChatChanged() {
        val state = ChatWorkUiState(
            status = StripStatus.Working("Running tests"),
            working = WorkingLine("Step 3 of 6", sinceMs = 1_000),
            subagents = listOf(subagent("s1", SubagentStatus.Running), subagent("s2", SubagentStatus.Running), subagent("s3", SubagentStatus.Done)),
            changes = files,
        )
        val line = state.workLine()!!
        assertEquals(WorkLine("Step 3 of 6", sinceMs = 1_000, files = 2, added = 13, removed = 1, subagents = 2, tab = WorkTab.Subagents), line)
        assertEquals("Step 3 of 6, 2 subagents, 2 files changed", line.label)
        assertEquals("the sheet and the line after the turn count the same", listOf(2, 2), listOf(state.tabCount(WorkTab.Changes), state.copy(status = StripStatus.Idle, working = null, subagents = emptyList()).workLine()?.files))
        assertEquals("one second later it is the same line", line, state.copy(nowMs = 2_000).workLine())
    }

    @Test
    fun aFailedStepAndAChatWithNothingToSay() {
        assertEquals(WorkTone.Failed, ChatWorkUiState(status = StripStatus.Failed("bun run lint failed")).workLine()?.tone)
        assertNull(ChatWorkUiState().workLine())
        assertNull("a quick chat's changes do not count", ChatWorkUiState(changes = files.copy(hidden = true)).workLine())
    }

    @Test
    fun afterTheTurnItSaysWhatRunsElseWhatThereIsToLookAt() {
        val done = subagent("s", SubagentStatus.Done)
        val ended = command("x", BackgroundCommandState.Ended)
        fun words(state: ChatWorkUiState) = state.workLine()!!.let { Triple(it.text, it.tone, it.tab) }
        val full = ChatWorkUiState(changes = files, subagents = listOf(done), background = listOf(ended))
        assertEquals(Triple("Subagents working", WorkTone.Running, WorkTab.Subagents), words(full.copy(subagents = listOf(subagent("s", SubagentStatus.Running)))))
        assertEquals(Triple("1 command running", WorkTone.Running, WorkTab.Background), words(full.copy(background = listOf(command("x", BackgroundCommandState.Running)))))
        assertEquals(Triple("2 files changed", WorkTone.Quiet, WorkTab.Changes), words(full))
        assertEquals(Triple("1 subagent", WorkTone.Quiet, WorkTab.Subagents), words(full.copy(changes = ChangesUiState())))
        assertEquals(Triple("1 command", WorkTone.Quiet, WorkTab.Background), words(ChatWorkUiState(background = listOf(ended))))
    }

    @Test
    fun behindARequestItSaysOnlyWhatThereIsToLookAt() {
        val runs = subagent("s", SubagentStatus.Running)
        val command = command("x", BackgroundCommandState.Running)
        val plan = listOf(PlanItem("a", PlanStatus.Completed), PlanItem("b", PlanStatus.InProgress))
        val all = ChatWorkUiState(status = StripStatus.Working("Editing"), plan = plan, changes = files, subagents = listOf(runs), background = listOf(command))
        val rest = all.restLine()!!
        assertEquals(WorkLine("2 files changed", WorkTone.Quiet, files = 2, added = 13, removed = 1, tab = WorkTab.Changes), rest)
        assertEquals("2 files changed", rest.label)
        fun words(state: ChatWorkUiState) = state.restLine()?.let { it.text to it.tab }
        val noFiles = all.copy(changes = ChangesUiState())
        assertEquals("1 subagent" to WorkTab.Subagents, words(noFiles))
        assertEquals("1 command running" to WorkTab.Background, words(noFiles.copy(subagents = emptyList())))
        assertEquals("the plan is over every tab", "Plan: step 2 of 2" to WorkTab.Changes, words(noFiles.copy(subagents = emptyList(), background = emptyList())))
        assertNull(ChatWorkUiState(status = StripStatus.Working("Editing")).restLine())
    }

    @Test
    fun aQuickChatHasNoChangesTab() {
        assertEquals(listOf(WorkTab.Subagents, WorkTab.Background), workTabs(changesHidden = true))
        assertEquals(WorkTab.entries, workTabs(changesHidden = false))
        assertEquals(WorkSheet(open = true, tab = WorkTab.Subagents), WorkSheet().openOn(WorkTab.Changes, workTabs(changesHidden = true)))
    }

    @Test
    fun aPageOfTheSheetComesBackToItsTab() {
        val open = WorkSheet().openOn(WorkTab.Changes, WorkTab.entries).select(WorkTab.Background)
        assertEquals(WorkSheet(open = true, tab = WorkTab.Background, page = WorkPage.Plan), open.show(WorkPage.Plan))
        assertEquals(open, open.show(WorkPage.Plan).back())
        assertEquals("closed, it keeps its tab", WorkSheet(open = false, tab = WorkTab.Background), open.close())
        assertNull("opened again it starts at its tabs", open.show(WorkPage.Discard).close().openOn(WorkTab.Changes, WorkTab.entries).page)
    }

    @Test
    fun eachTabCountsItsRows() {
        val state = WorkFakes.backgroundV2
        assertEquals(listOf(3, 2, 3), WorkTab.entries.map(state::tabCount))
        assertNull(ChatWorkUiState().tabCount(WorkTab.Changes))
        assertEquals("Discard changes in 3 files?", discardQuestion(3))
    }

    @Test
    fun aBackgroundRowSaysHowItEndedInWords() {
        val rows = WorkFakes.backgroundV2.background
        assertEquals(listOf(CommandOutcome.Running, CommandOutcome.Passed, CommandOutcome.Failed), rows.map { it.outcome() })
        assertEquals(listOf("Running, 4m 00s", "Passed, 38s", "Failed, exit 1, 6s"), rows.map { it.detail(WorkFakes.NOW) })
    }
}

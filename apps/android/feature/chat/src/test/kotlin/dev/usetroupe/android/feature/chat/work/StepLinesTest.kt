package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A turn's steps: the runs they fold into, and each step's sentence, duration and failure. */
class StepLinesTest {
    private fun activity(fake: WorkFake, index: Int = -1): TurnActivityItem {
        val groups = fake.items.filterIsInstance<TurnActivityItem>()
        return if (index < 0) groups.last() else groups[index]
    }

    /** The steps inside the runs, as the reader sees them once opened. */
    private fun List<StepLine>.steps(): List<StepLine> = flatMap { (it as? RunLine)?.members ?: listOf(it) }

    @Test
    fun aLiveTurnReadsAsSentencesWithTheirDurations() {
        val lines = stepLines(activity(WorkFakes.chatWorking).items, active = true).steps().filterIsInstance<CallLine>()
        assertEquals(
            listOf(
                "Read login.spec.ts",
                "Searched “waitForTimeout”",
                "Edited login.spec.ts",
                "Created wait-for-session.ts",
                "Running bun test login",
            ),
            lines.map { it.sentence.text },
        )
        assertEquals(listOf(1_000L, 2_000L, 1_000L, 500L, null), lines.map { it.durationMs })
        assertTrue(lines.last().running)
        assertTrue(lines.last().sentence.code)
        assertEquals(ToolIconName.Create, lines[3].icon)
        assertEquals(LineStat(12, 1), lines[2].diff)
        assertEquals("tests/e2e/login.spec.ts", lines[2].diffPath)
        assertNull(lines[0].diffPath)
    }

    @Test
    fun everythingBetweenTwoMessagesIsOneRun() {
        val lines = stepLines(activity(WorkFakes.interleavedTurn).items, active = true)
        assertEquals(listOf(RunLine::class, NarrationLine::class, RunLine::class), lines.map { it::class })
        val (first, last) = lines.filterIsInstance<RunLine>()
        assertEquals("Thought 3 times, ran 8 commands", first.summary.label)
        assertEquals(11, first.members.size)
        assertEquals("Thought 2 times, ran 4 commands, edited 1 file, running 1 command", last.summary.label)
        assertEquals(12 to 1, last.summary.added to last.summary.removed)
    }

    @Test
    fun aRunDoesNotRepeatTheCountsOfItsTurn() {
        val items = activity(WorkFakes.longTurn).items
        val lines = stepLines(items, active = false)
        val run = lines.withoutCountsOf(ToolActivitySummary("", added = 86, removed = 12)).single() as RunLine
        assertEquals(0 to 0, run.summary.added to run.summary.removed)
        assertEquals("Thought, read 44 files, edited 3 files, ran 2 commands", run.summary.label)
        assertEquals("a part of the turn's keeps its own", lines, lines.withoutCountsOf(ToolActivitySummary("", added = 90, removed = 12)))
    }

    @Test
    fun aTurnFoldsTheSameWhileItRunsAndAfter() {
        val items = activity(WorkFakes.longTurn).items
        val live = stepLines(items, active = true)
        assertEquals(live, stepLines(items, active = false))
        val run = live.single() as RunLine
        assertEquals("Thought, read 44 files, edited 3 files, ran 2 commands", run.summary.label)
        assertEquals(86 to 12, run.summary.added to run.summary.removed)
        assertEquals(8_000L, (run.members.first() as ThoughtLine).durationMs)
        assertEquals(50, run.members.size)
    }

    @Test
    fun aRunKeepsItsKeyWhileItGrows() {
        val items = activity(WorkFakes.interleavedTurn).items
        val keys = (2..items.size).map { stepLines(items.take(it), active = true).first().key }
        assertEquals(1, keys.distinct().size)
    }

    @Test
    fun thoughtsWithNoCallAmongThemStayBare() {
        val items = activity(WorkFakes.interleavedTurn).items
        assertTrue(stepLines(items.take(1), active = true).single() is ThoughtLine)
    }

    @Test
    fun aLoneCallFoldsTooAndAFailureMarksItsRun() {
        fun run(status: ToolCallStatus) =
            stepLines(listOf(TimelineItem.Tool("c", WorkToolCall("c", kind = ToolKind.Execute, status = status))), active = true).single() as RunLine
        assertEquals("Ran 1 command", run(ToolCallStatus.Completed).summary.label)
        assertEquals("Running 1 command", run(ToolCallStatus.InProgress).summary.label)
        assertTrue(!run(ToolCallStatus.Completed).failed)
        assertTrue(run(ToolCallStatus.Failed).failed)
    }

    @Test
    fun aSettledFailureOpensWithTheTailOfItsOutput() {
        val failed = stepLines(activity(WorkFakes.failedTurn).items, active = false).steps().filterIsInstance<FailedLine>().single()
        assertEquals(failed, lastFailedStep(activity(WorkFakes.failedTurn).items))
        assertEquals("Ran bun run lint", failed.line.sentence.text)
        assertEquals(3_000L, failed.line.durationMs)
        assertEquals(FAILED_TAIL_LINES, failed.tail.size)
        assertEquals("error: script \"lint\" exited with code 1", failed.tail.last())
        assertEquals("bun run lint failed", failedStripText(failed.line))
        assertTrue(askToFixText(failed).startsWith("This step failed: Ran bun run lint."))
        assertTrue("Missing return type on function" in askToFixText(failed))
    }

    private fun failedWith(text: String): FailedLine {
        val call = WorkToolCall("c", kind = ToolKind.Edit, status = ToolCallStatus.Failed, content = listOf(ToolCallContent.Content(ContentBlock.Text(text))))
        return lastFailedStep(listOf(TimelineItem.Tool("c", call)))!!
    }

    @Test
    fun aFailureThatIsOnlyWordsHasThem() {
        assertEquals(listOf("File has not been read yet."), failedWith("File has not been read yet.").tail)
        val fenced = failedWith("```\nFile has not been read yet.\nRead it first.\n```")
        assertEquals(listOf("File has not been read yet.", "Read it first."), fenced.tail)
        assertTrue(askToFixText(fenced).contains("\n\n```\nFile has not been read yet.\nRead it first.\n```"))
    }

    @Test
    fun onlyTheCodeBlockAroundAllOfItIsTakenOff() {
        assertEquals("exit code 1", failedWith("```console\nexit code 1\n```").output)
        assertEquals("```\na\n```", failedWith("````\n```\na\n```\n````").output)
        for (two in listOf("```\na\n```\nand\n```\nb\n```", "```\na\n ```\nand\n ```\nb\n```")) assertEquals(two, failedWith(two).output)
        assertEquals("a", failedWith("```\na\n  ```").output)
    }

    @Test
    fun whatGoesOutToBeFixedStaysInOneBlock() {
        val text = askToFixText(failedWith("Write it like this:\n```\nlogin()\n```"))
        assertTrue(text, text.contains("\n\n````\nWrite it like this:\n```\nlogin()\n```\n````\n\n"))
    }

    @Test
    fun aFailureInALiveTurnStaysAPlainLine() {
        val lines = stepLines(activity(WorkFakes.failedTurn).items, active = true).steps()
        assertTrue(lines.none { it is FailedLine })
        assertTrue(lines.filterIsInstance<CallLine>().any { it.call.status == ToolCallStatus.Failed })
    }

    @Test
    fun subagentsLaunchedTogetherShareOneLine() {
        val items = WorkFakes.reviewers.map { TimelineItem.Tool(it.toolCallId, it) }
        val lines = stepLines(items, active = true)
        assertEquals(1, lines.size)
        assertEquals(2, (lines.single() as SubagentLine).calls.size)
    }

    @Test
    fun aCallBetweenTwoSubagentsDoesNotSplitTheirRow() {
        val (first, second) = WorkFakes.reviewers.map { TimelineItem.Tool(it.toolCallId, it) }
        val lines = stepLines(listOf(first, TimelineItem.Tool("q", WorkFakes.searchSleep), second), active = true)
        assertEquals(listOf(SubagentLine::class, RunLine::class), lines.map { it::class })
        assertEquals(2, (lines.first() as SubagentLine).calls.size)
    }

    @Test
    fun theHeaderSaysHowLongTheTurnTook() {
        assertEquals("Working for 1m 12s", turnHeaderLabel(active = true, startedAt = 0, durationMs = null, nowMs = 72_000))
        assertEquals("Working…", turnHeaderLabel(active = true, startedAt = null, durationMs = null, nowMs = 72_000))
        assertEquals("Thinking", turnHeaderLabel(active = true, startedAt = 0, durationMs = null, nowMs = 72_000, statusLine = "Thinking"))
        assertEquals("Worked for 4m 10s", turnHeaderLabel(active = false, startedAt = 0, durationMs = 250_000, nowMs = 0))
        assertEquals("Worked", turnHeaderLabel(active = false, startedAt = null, durationMs = null, nowMs = 0))
    }

    @Test
    fun stepDurationsRoundToSeconds() {
        assertEquals("1s", formatStepDuration(400))
        assertEquals("48s", formatStepDuration(48_000))
        assertEquals("1m 48s", formatStepDuration(108_400))
        assertEquals("1 step failed", failedStepsLabel(1))
        assertEquals("2 steps failed", failedStepsLabel(2))
        assertEquals("20 failed", failedShortLabel(20))
    }

    @Test
    fun aStoppedTurnSaysWhichStepItStopped() {
        val items = activity(WorkFakes.stoppedTurn).items
        val stopped = stepLines(items, active = false, stopped = true).steps().filterIsInstance<CallLine>().single { it.stopped }
        assertEquals("Stopped bun test login", stopped.sentence.text)
        assertEquals(ToolIconName.Stopped, stopped.icon)
        assertTrue(!stopped.running)
        val unstopped = stepLines(items, active = false).steps().filterIsInstance<CallLine>()
        assertTrue(unstopped.none { it.stopped })
    }
}

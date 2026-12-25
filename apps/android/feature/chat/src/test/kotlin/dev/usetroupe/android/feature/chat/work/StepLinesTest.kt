package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** One-line steps: sentences, durations, folding and failures (mockup `chat-working`, `d-long-turn`, `d-failed-turn`). */
class StepLinesTest {
    private fun activity(fake: WorkFake, index: Int = -1): TurnActivityItem {
        val groups = fake.items.filterIsInstance<TurnActivityItem>()
        return if (index < 0) groups.last() else groups[index]
    }

    @Test
    fun aLiveTurnReadsAsSentencesWithTheirDurations() {
        val lines = stepLines(activity(WorkFakes.chatWorking).items, active = true).filterIsInstance<CallLine>()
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
    fun aLiveTurnNeverFolds() {
        val lines = stepLines(activity(WorkFakes.chatWorking).items, active = true)
        assertTrue(lines.none { it is FoldLine })
    }

    @Test
    fun aSettledTurnFoldsRunsOfOneKind() {
        val lines = stepLines(activity(WorkFakes.longTurn).items, active = false)
        val thought = lines.filterIsInstance<ThoughtLine>().single()
        assertEquals(8_000L, thought.durationMs)
        val folds = lines.filterIsInstance<FoldLine>()
        assertEquals(listOf("Read 44 files", "Edited 3 files", "Ran 2 commands"), folds.map { it.label })
        assertEquals("src/settings, src/theme, 5 more folders", folds[0].subtitle)
        assertEquals(listOf(108_500L, 93_000L, 41_000L), folds.map { it.durationMs })
        assertEquals(LineStat(86, 12), folds[1].diff)
        assertTrue(folds[1].files)
        assertEquals(listOf("src/settings/settings-page.tsx", "src/theme/theme-store.ts", "src/settings/settings.css"), folds[1].members.map { it.diffPath })
        assertEquals("bun x tsc --noEmit, bun run lint", folds[2].subtitle)
    }

    @Test
    fun aSingleStepDoesNotFold() {
        val lines = stepLines(activity(WorkFakes.failedTurn).items, active = false)
        assertTrue(lines.none { it is FoldLine && it.members.size < FOLD_MIN })
    }

    @Test
    fun aSettledFailureOpensWithTheTailOfItsOutput() {
        val failed = stepLines(activity(WorkFakes.failedTurn).items, active = false).filterIsInstance<FailedLine>().single()
        assertEquals("Ran bun run lint", failed.line.sentence.text)
        assertEquals(3_000L, failed.line.durationMs)
        assertEquals(FAILED_TAIL_LINES, failed.tail.size)
        assertEquals("error: script \"lint\" exited with code 1", failed.tail.last())
        assertEquals("bun run lint failed", failedStripText(failed.line))
        assertTrue(askToFixText(failed).startsWith("This step failed: Ran bun run lint."))
        assertTrue("Missing return type on function" in askToFixText(failed))
    }

    @Test
    fun aFailureInALiveTurnStaysAPlainLine() {
        val lines = stepLines(activity(WorkFakes.failedTurn).items, active = true)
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
    fun parentFolderKeepsTheLastTwoFolders() {
        assertEquals("src/settings", parentFolder("/repo/src/settings/page.tsx"))
        assertEquals("src", parentFolder("src/page.tsx"))
        assertNull(parentFolder("page.tsx"))
    }

    @Test
    fun aStoppedTurnSaysWhichStepItStoppedAndKeepsItOutOfAFold() {
        val items = activity(WorkFakes.stoppedTurn).items
        val stopped = stepLines(items, active = false, stopped = true).filterIsInstance<CallLine>().single { it.stopped }
        assertEquals("Stopped bun test login", stopped.sentence.text)
        assertEquals(ToolIconName.Stopped, stopped.icon)
        assertTrue(!stopped.running)
        val unstopped = stepLines(items, active = false).filterIsInstance<CallLine>()
        assertTrue(unstopped.none { it.stopped })
    }
}

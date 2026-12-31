package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.isDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.work.LineStat
import dev.usetroupe.android.feature.chat.work.LocalWorkEnvironment
import dev.usetroupe.android.feature.chat.work.MessageRole
import dev.usetroupe.android.feature.chat.work.STOPPED_NOTICE
import dev.usetroupe.android.feature.chat.work.TimelineItem
import dev.usetroupe.android.feature.chat.work.TranscriptWorkRow
import dev.usetroupe.android.feature.chat.work.WorkEnvironment
import dev.usetroupe.android.feature.chat.work.WorkMessage
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.WorkTranscriptItem
import dev.usetroupe.android.feature.chat.work.agentText
import dev.usetroupe.android.feature.chat.work.buildTimeline
import dev.usetroupe.android.feature.chat.work.consolidateThoughtGroups
import dev.usetroupe.android.feature.chat.work.groupTurnActivity
import dev.usetroupe.android.feature.chat.work.workTranscriptRows
import kotlin.math.abs
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * What a reader sees when a turn ends, and at the start of a chat, in the real transcript list with
 * the real turn grouping. Swipes are touch input, so follow and unpin run as they do on a phone.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class TurnEndTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var state by mutableStateOf(ChatTranscriptUiState())
    private val events = mutableListOf<TranscriptEvent>()

    private fun show(first: ChatTranscriptUiState, dark: Boolean = true, motion: Boolean = false) {
        state = first
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = !motion) {
                CompositionLocalProvider(LocalWorkEnvironment provides WorkEnvironment(nowMs = NOW, agentName = "Claude Code")) {
                    Column(Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg)) {
                        PageHeader(title = "Fix the flaky login test", line = "Claude Code · troupe-web", onBack = {})
                        Box(Modifier.weight(1f)) {
                            ChatTranscriptScreen(
                                state = state,
                                onEvent = { events += it },
                                agentWork = { TranscriptWorkRow(it) },
                                composer = { ChatComposer(ComposerFakes.composerEmpty, onEvent = {}) },
                            )
                        }
                    }
                }
            }
        }
        composeRule.waitForIdle()
    }

    private fun update(next: ChatTranscriptUiState) {
        state = next
        composeRule.waitForIdle()
    }

    private fun capture(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/turn-end/$name.png")

    /** A finger moves the list by [dp] and rests before it lifts, so nothing flings: positive shows older rows. */
    private fun drag(dp: Int) {
        composeRule.onRoot().performTouchInput {
            down(Offset(centerX, if (dp > 0) height * 0.3f else height * 0.65f))
            repeat(DRAG_MOVES) { moveBy(Offset(0f, dp * density / DRAG_MOVES)) }
            advanceEventTime(300)
            up()
        }
        composeRule.waitForIdle()
    }

    /** What the agent says before step "check-n-i": each step has its own message, so each is its own folded run. */
    private fun step(name: String): SemanticsNodeInteraction = text("Now $name.")

    private fun openRun(label: String) {
        composeRule.onNodeWithContentDescription(label, substring = true).performClick()
        composeRule.waitForIdle()
    }

    private fun text(text: String): SemanticsNodeInteraction = composeRule.onNodeWithText(text, substring = true)

    // ---- the end of a turn -------------------------------------------------------------------

    private fun endsWithAFailedStep(dark: Boolean) {
        val theme = if (dark) "dark" else "light"
        show(chat(turn(1, 6, failed = setOf(4), narrated = false), active = true), dark)
        update(chat(turn(1, 6, failed = setOf(4), reply = REPLY, narrated = false)))
        capture("failed-step_folded_$theme")
        text(REPLY).assertIsDisplayed()
        text("1 step failed").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Failed, Ran check-1-4", substring = true).assertDoesNotExist()

        text("1 step failed").performClick()
        composeRule.waitForIdle()
        capture("failed-step_run_$theme")
        openRun("Ran 6 commands, a step failed")
        capture("failed-step_open_$theme")
        composeRule.onNodeWithContentDescription("Failed, Ran check-1-4", substring = true).assertIsDisplayed()
        text("Try again").assertIsDisplayed()
        text("Ask Claude Code to fix").assertIsDisplayed()
    }

    @Test
    fun aTurnWithAFailedStepFoldsWhenTheReplyArrivesDark() = endsWithAFailedStep(dark = true)

    @Test
    fun aTurnWithAFailedStepFoldsWhenTheReplyArrivesLight() = endsWithAFailedStep(dark = false)

    @Test
    fun aLiveTurnTheReaderFoldedStaysFoldedWhenAStepFails() {
        show(chat(turn(1, 4), active = true))
        step("check-1-4").assertIsDisplayed()
        text("Working for").performClick()
        composeRule.waitForIdle()
        step("check-1-4").assertDoesNotExist()
        update(chat(turn(1, 5, failed = setOf(5)), active = true))
        step("check-1-5").assertDoesNotExist()
        update(chat(turn(1, 5, failed = setOf(5), reply = REPLY)))
        step("check-1-5").assertDoesNotExist()
        text(REPLY).assertIsDisplayed()
    }

    @Test
    fun aTurnWithoutAReplyStaysOpenUntilANewerTurnStarts() {
        show(chat(turn(1, 4, failed = setOf(4), narrated = false), active = true))
        update(chat(turn(1, 4, failed = setOf(4), narrated = false)))
        openRun("Ran 4 commands, a step failed")
        composeRule.onNodeWithContentDescription("Failed, Ran check-1-4", substring = true).assertIsDisplayed()
        update(chat(turn(1, 4, failed = setOf(4), narrated = false), turn(2, 2), active = true))
        composeRule.onNodeWithContentDescription("Failed, Ran check-1-4", substring = true).assertDoesNotExist()
        step("check-2-2").assertIsDisplayed()
    }

    @Test
    fun aTurnThatEndsWhileTheReaderIsElsewhereIsFoldedWhenTheyComeBack() {
        val older = turn(1, 2, reply = LONG_REPLY)
        show(chat(older, turn(2, 8), active = true))
        repeat(6) { drag(400) }
        step("check-2-8").assertIsNotDisplayed()
        update(chat(older, turn(2, 8, reply = REPLY)))
        repeat(12) { drag(-400) }
        text(REPLY).assertIsDisplayed()
        step("check-2-8").assertDoesNotExist()
    }

    @Test
    fun aReaderWhoScrolledUpKeepsTheirPlaceWhenTheTurnEnds() {
        show(chat(turn(1, 60, failed = setOf(20)), active = true))
        drag(400)
        drag(400)
        val (name, before) = readingAt()
        capture("reading_before-the-end")
        update(chat(turn(1, 63, failed = setOf(20)), active = true))
        assertNear(before, topOf(step(name)))
        update(chat(turn(1, 63, failed = setOf(20), reply = REPLY)))
        capture("reading_after-the-end")
        step(name).assertIsDisplayed()
        assertNear(before, topOf(step(name)))

        composeRule.onNodeWithContentDescription("Scroll to latest", substring = true).performClick()
        composeRule.waitForIdle()
        text(REPLY).assertIsDisplayed()
        step(name).assertDoesNotExist()
    }

    // ---- a turn that ends in a step ------------------------------------------------------------

    private fun icon(name: String) = composeRule.onNodeWithContentDescription(name)

    private fun endsInAStep(dark: Boolean) {
        val theme = if (dark) "dark" else "light"
        show(chat(turn(1, 2), active = true), dark)
        icon("Copy").assertDoesNotExist()
        icon("More actions").assertDoesNotExist()
        update(chat(turn(1, 2)))
        capture("ends-in-a-step_open_$theme")
        assertAbove(step("check-1-2"), icon("Copy"))
        icon("Copy").performClick()
        assertEquals(TranscriptEvent.Copy("Now check-1-1.\n\nNow check-1-2."), events.last())

        text("Worked for").performClick()
        composeRule.waitForIdle()
        capture("ends-in-a-step_folded_$theme")
        step("check-1-2").assertDoesNotExist()
        assertAbove(text("Worked"), icon("More actions"))
    }

    @Test
    fun aTurnThatEndsInAStepHasTheIconsOfAnAnswerDark() = endsInAStep(dark = true)

    @Test
    fun aTurnThatEndsInAStepHasTheIconsOfAnAnswerLight() = endsInAStep(dark = false)

    /** Both rows are 48 dp high for the finger: closer, and they would lie over each other. */
    @Test
    fun theIconsTouchTheLastStep() {
        fun middle(node: SemanticsNodeInteraction) = node.getUnclippedBoundsInRoot().let { (it.top.value + it.bottom.value) / 2 }
        show(chat(turn(1, 2)))
        val step = composeRule.onAllNodesWithContentDescription("Ran", substring = true).onLast()
        assertEquals(48f, middle(icon("More actions")) - middle(step), 0.5f)
    }

    @Test
    fun theIconsStandUnderTheNoteOfAStoppedTurn() {
        show(chat(turn(1, 2), stopped = true))
        capture("ends-in-a-step_stopped")
        assertAbove(text(STOPPED_NOTICE), icon("Copy"))
    }

    @Test
    fun theMenuOfSuchATurnTakesAllItsWordsAndALongPressOnlyThose() {
        show(chat(turn(1, 2)))
        icon("More actions").performClick()
        composeRule.onNodeWithText("Select text").assertDoesNotExist()
        composeRule.onNodeWithText("Share").performClick()
        assertEquals(TranscriptEvent.Share("Now check-1-1.\n\nNow check-1-2."), events.last())

        step("check-1-1").performTouchInput { longClick() }
        composeRule.onNodeWithText("Select text").assertDoesNotExist()
        composeRule.onNodeWithText("Share").performClick()
        assertEquals(TranscriptEvent.Share("Now check-1-1."), events.last())
    }

    @Test
    fun aLongPressOnTheWordsOfARunningTurnOpensNothing() {
        show(chat(turn(1, 2), active = true))
        step("check-1-1").performTouchInput { longClick() }
        composeRule.onNodeWithText("Share").assertDoesNotExist()
    }

    @Test
    fun theListFollowsToTheIconsWhenTheTurnEnds() {
        show(chat(turn(1, 60), active = true))
        update(chat(turn(1, 60)))
        capture("ends-in-a-step_live-edge")
        val more = icon("More actions")
        more.assertIsDisplayed()
        assertEquals("cut off by the end of the list", more.getUnclippedBoundsInRoot().bottom.value, more.getBoundsInRoot().bottom.value, 0.5f)
    }

    @Test
    fun theIconsMoveNothingUnderAReaderWhoScrolledUpAndAreNoNewMessage() {
        show(chat(turn(1, 60), active = true))
        drag(400)
        drag(400)
        val (name, before) = readingAt()
        update(chat(turn(1, 60)))
        capture("ends-in-a-step_reading")
        assertNear(before, topOf(step(name)))
        val jump = icon("Scroll to latest")
        jump.assertIsDisplayed()
        jump.performClick()
        composeRule.waitForIdle()
        icon("More actions").assertIsDisplayed()
    }

    // ---- a turn that waits for an answer -------------------------------------------------------

    @Test
    fun nothingCountsWhileTheTurnWaitsForAnAnswer() {
        show(chat(turn(1, 2), active = true, waiting = true))
        text("Working").assertDoesNotExist()
        text("Worked").assertDoesNotExist()
        step("check-1-2").assertIsDisplayed()
        capture("waits-for-an-answer")
        update(chat(turn(1, 2), active = true))
        text("Working for").assertIsDisplayed()
    }

    @Test
    fun aReaderWhoScrolledUpKeepsTheirPlaceWhenTheAgentAsks() {
        show(chat(turn(1, 60), active = true))
        drag(400)
        val (name, before) = readingAt()
        update(chat(turn(1, 60), active = true, waiting = true))
        assertNear(before, topOf(step(name)))
        text("Working for").assertDoesNotExist()
        text("Working…").assertIsDisplayed()
    }

    // ---- the Working row while scrolling through a turn ----------------------------------------

    private fun longLiveTurn(dark: Boolean) {
        val theme = if (dark) "dark" else "light"
        show(chat(turn(1, 200), active = true), dark)
        drag(400)
        drag(400)
        capture("live-200_middle_$theme")
        assertUnderTheTitleBar(text("Working for"))

        // Down again, toward newer steps: still there.
        drag(-150)
        assertUnderTheTitleBar(text("Working for"))

        scrollToTop()
        capture("live-200_start_$theme")
        text("Working for").assertIsDisplayed()
        assertAbove(text("Prompt 1"), text("Working for"))
    }

    @Test
    fun theWorkingRowStaysUnderTheTitleBarDark() = longLiveTurn(dark = true)

    @Test
    fun theWorkingRowStaysUnderTheTitleBarLight() = longLiveTurn(dark = false)

    @Test
    fun aFinishedOpenTurnKeepsItsRowInViewToo() {
        show(chat(turn(1, 60, failed = (1..60 step 2).toSet(), reply = REPLY)))
        text("Worked").performClick()
        composeRule.waitForIdle()
        scrollToTop()
        drag(-400)
        drag(-400)
        capture("finished_middle")
        assertUnderTheTitleBar(text("Worked for"))
    }

    @Test
    fun theNextOpenTurnTakesOver() {
        show(chat(turn(1, 40, failed = (1..40 step 2).toSet()), active = false))
        val first = turn(1, 40, failed = (1..40 step 2).toSet(), reply = REPLY)
        update(chat(first))
        text("Worked").performClick()
        composeRule.waitForIdle()
        update(chat(first, turn(2, 60), active = true))
        composeRule.onNodeWithContentDescription("Scroll to latest", substring = true).let { if (it.isDisplayed()) it.performClick() }
        composeRule.waitForIdle()
        assertUnderTheTitleBar(text("Working for"))
        repeat(40) {
            val top = if (text("Prompt 2").isDisplayed()) topOf(text("Prompt 2")) else 0f
            if (top !in 64f..124f) drag(if (top > 124f) -60 else 60)
        }
        capture("two-turns_between")
        // Past the first turn its row is gone; the second turn's is an ordinary row under the prompt.
        text("Worked for").assertIsNotDisplayed()
        assertAbove(text("Prompt 2"), text("Working for"))
        repeat(3) { drag(200) }
        capture("two-turns_first")
        assertUnderTheTitleBar(text("Worked for"))
    }

    @Test
    fun aTapOnTheRowFoldsTheTurnAndLeavesItInView() {
        show(chat(turn(1, 6, reply = REPLY), turn(2, 200), active = true))
        drag(400)
        drag(400)
        text("Working for").performClick()
        composeRule.waitForIdle()
        capture("tapped-folded")
        text("Working for").assertIsDisplayed()
        step("check-2-190").assertDoesNotExist()
        text("Prompt 2").assertIsDisplayed()
    }

    /** A turn over an hour with 20 failed steps, as the folded row and as the row under the title bar. */
    private fun keepsItsWholeTime(name: String, diff: LineStat?, check: () -> Unit) {
        show(chat(turn(1, 40, failed = (1..40 step 2).toSet(), reply = REPLY, lastsMs = 6_012_000, diff = diff)))
        capture("${name}_folded")
        assertWholeTime()
        check()

        text("Worked for").performClick()
        composeRule.waitForIdle()
        scrollToTop()
        drag(-400)
        drag(-400)
        capture("${name}_sticky")
        assertUnderTheTitleBar(text("Worked for 1h 40m"))
        assertWholeTime()
        check()
    }

    private fun assertWholeTime() {
        val time = composeRule.onNodeWithText("Worked for 1h 40m", useUnmergedTree = true)
        time.assertIsDisplayed()
        val layouts = mutableListOf<TextLayoutResult>()
        time.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        assertFalse("the time is cut", layouts.single().isLineEllipsized(0))
    }

    private fun words(text: String) = composeRule.onNodeWithText(text, useUnmergedTree = true)

    @Test
    @Config(qualifiers = "w384dp-h915dp-xxhdpi")
    fun aLongTimeDropsNoChangesFirst() = keepsItsWholeTime("long-time", diff = null) {
        words("20 steps failed").assertIsDisplayed()
        words("no changes").assertIsNotDisplayed()
    }

    @Test
    @Config(qualifiers = "w384dp-h915dp-xxhdpi")
    fun aLongTimeKeepsTheCountsAndShortensTheFailures() = keepsItsWholeTime("long-time-diff", diff = LineStat(204, 31)) {
        // Once: the run that holds the edit does not say them again.
        words("+204 −31").assertIsDisplayed()
        words("20 steps failed").assertIsNotDisplayed()
    }

    /** With motion on: the rows on screen hold still and the fold closes over them, from below. */
    @Test
    fun aTapInTheMiddleFoldsOverTheRowsOnScreen() {
        show(chat(turn(1, 60, failed = (1..60 step 2).toSet(), reply = LONG_REPLY)), motion = true)
        scrollToTop()
        text("Worked").performClick()
        composeRule.waitForIdle()
        drag(-400)
        drag(-400)
        val (name, before) = readingAt(below = 160f)

        composeRule.mainClock.autoAdvance = false
        text("Worked for").performClick()
        repeat(3) { composeRule.mainClock.advanceTimeByFrame() }
        capture("tap_48ms")
        assertNear(before, topOf(step(name)))
        composeRule.mainClock.autoAdvance = true
        composeRule.waitForIdle()
        capture("tap_folded")
        text("Worked for").assertIsDisplayed()
        text("Paragraph 1 ").assertIsDisplayed()
    }

    // ---- the start of a chat -----------------------------------------------------------------

    private fun startOfChat(dark: Boolean) {
        show(chat(turn(1, 60), active = true), dark)
        drag(400)
        drag(400)
        capture("mid-turn_${if (dark) "dark" else "light"}")
        composeRule.onNodeWithText(START_LINE).assertIsHidden()
        scrollToTop()
        capture("start-of-chat_${if (dark) "dark" else "light"}")
        composeRule.onNodeWithText(START_LINE).assertIsDisplayed()
        assertAbove(composeRule.onNodeWithText(START_LINE), text("Prompt 1"))
    }

    @Test
    fun theStartOfTheChatIsItsFirstRowDark() = startOfChat(dark = true)

    @Test
    fun theStartOfTheChatIsItsFirstRowLight() = startOfChat(dark = false)

    @Test
    fun loadingOlderMessagesCoversNoRowAndKeepsThePlaceWhenThePageLands() {
        val loading = OlderHistory(OlderHistoryPhase.Loading, atHead = false)
        show(chat(turn(3, 60), active = true).copy(olderHistory = loading))
        drag(400)
        composeRule.onNodeWithText("Loading earlier messages").assertIsHidden()
        scrollToTop()
        composeRule.onNodeWithText("Loading earlier messages").assertIsDisplayed()
        assertAbove(composeRule.onNodeWithText("Loading earlier messages"), text("Prompt 3"))
        capture("older-loading")

        val before = topOf(text("Prompt 3"))
        update(chat(turn(1, 3, reply = LONG_REPLY), turn(2, 3, reply = REPLY), turn(3, 60), active = true).copy(olderHistory = OlderHistory(atHead = false)))
        text("Prompt 3").assertIsDisplayed()
        assertNear(before, topOf(text("Prompt 3")))
        capture("older-landed")
    }

    @Test
    fun aFailedLoadCoversNoRow() {
        show(chat(turn(3, 60), active = true).copy(olderHistory = OlderHistory(OlderHistoryPhase.Error, atHead = false)))
        drag(400)
        composeRule.onNodeWithText("Try again").assertIsHidden()
        scrollToTop()
        composeRule.onNodeWithText("Try again").assertIsDisplayed()
        assertAbove(composeRule.onNodeWithText("Try again"), text("Prompt 3"))
        capture("older-error")
    }

    // ---- helpers -----------------------------------------------------------------------------

    /** The first step fully on screen, [below] the top fade, and where it is. */
    private fun readingAt(below: Float = 120f): Pair<String, Float> = (1..60).firstNotNullOf { i ->
        val node = step("check-1-$i")
        if (node.isDisplayed() && topOf(node) > below) "check-1-$i" to topOf(node) else null
    }

    private fun topOf(node: SemanticsNodeInteraction): Float = node.getUnclippedBoundsInRoot().top.value

    private fun SemanticsNodeInteraction.assertIsHidden() = assertTrue("drawn over the rows", !isDisplayed())

    /** The one row of the turn sits at the top of the list, not under or above it. */
    private fun assertUnderTheTitleBar(row: SemanticsNodeInteraction) {
        row.assertIsDisplayed()
        val bar = composeRule.onNodeWithText("troupe-web", substring = true).getUnclippedBoundsInRoot().bottom.value
        val top = topOf(row)
        assertTrue("the row is at $top dp, the title ends at $bar dp", top >= bar && top < bar + 24f)
    }

    private fun assertNear(expected: Float, actual: Float) = assertTrue("moved from $expected dp to $actual dp", abs(expected - actual) < 1f)

    private fun assertAbove(upper: SemanticsNodeInteraction, lower: SemanticsNodeInteraction) {
        val bottom = upper.getUnclippedBoundsInRoot().bottom
        val top = lower.getUnclippedBoundsInRoot().top
        assertTrue("$bottom overlaps the row at $top", bottom <= top + 1.dp)
    }

    private fun scrollToTop() = repeat(24) { drag(400) }

    private class Turn(val messages: List<WorkMessage>, val calls: List<WorkToolCall>)

    /**
     * Turn [n]: a prompt, [steps] commands "check-n-i" (the [failed] ones fail), then [reply] when it ended with one, after
     * [lastsMs]. With a [diff], its last step is an edit with those counts. When [narrated], the agent
     * says something before each step, so the steps do not fold into one run.
     */
    private fun turn(
        n: Int,
        steps: Int,
        failed: Set<Int> = emptySet(),
        reply: String? = null,
        lastsMs: Long = 70_000,
        diff: LineStat? = null,
        narrated: Boolean = true,
    ): Turn {
        val at = START + (n - 1) * 100_000L
        val seq = n * 1_000L
        val messages = listOfNotNull(
            WorkMessage.text("u$n", MessageRole.User, "Prompt $n", at, seq),
            reply?.let { WorkMessage.text("a$n", MessageRole.Agent, it, at + lastsMs, seq + 900) },
        ) + if (narrated) (1..steps).map { i -> WorkMessage.text("n$n-$i", MessageRole.Agent, "Now check-$n-$i.", at + i * 1_000, seq + 2 * i) } else emptyList()
        val calls = (1..steps).map { i ->
            WorkToolCall(
                toolCallId = "c$n-$i",
                title = "check-$n-$i",
                kind = if (diff != null && i == steps) ToolKind.Edit else ToolKind.Execute,
                diffStat = diff.takeIf { i == steps },
                status = if (i in failed) ToolCallStatus.Failed else ToolCallStatus.Completed,
                rawInput = buildJsonObject { put("command", JsonPrimitive("check-$n-$i")) },
                terminalOutput = if (i in failed) "error: check $i exited with code 1" else "",
                timestamp = at + i * 1_000,
                observedEndedAt = at + i * 1_000 + 900,
                seq = seq + 2 * i + 1,
            )
        }
        return Turn(messages, calls)
    }

    private fun chat(vararg turns: Turn, active: Boolean = false, waiting: Boolean = false, stopped: Boolean = false): ChatTranscriptUiState {
        val items = groupTurnActivity(consolidateThoughtGroups(buildTimeline(turns.flatMap { it.messages }, turns.flatMap { it.calls })), active)
        val work = workTranscriptRows(items).associateBy { it.key }
        val rows = items.mapNotNull { item ->
            work[item.key]?.let { row -> row.copy(work = (row.work as WorkTranscriptItem).copy(waiting = active && waiting, stopped = stopped)) } ?: (item as? TimelineItem.Message)?.message?.let { message ->
                val text = agentText(message)
                if (message.role == MessageRole.User) TranscriptRow.User(item.key, item.key, text) else TranscriptRow.Assistant(item.key, item.key, text)
            }
        }
        return ChatTranscriptUiState(rows = rows, runningIndicator = active)
    }

    private companion object {
        const val START = 1_766_140_000_000L
        /** After the start of every turn a test shows, so each live one has a time to read. */
        const val NOW = START + 272_000L
        const val DRAG_MOVES = 20
        const val START_LINE = "Start of this chat"
        const val REPLY = "One check failed, so I left the change out."
        val LONG_REPLY = (1..30).joinToString("\n\n") { "Paragraph $it of a long reply that fills the screen." }
    }
}

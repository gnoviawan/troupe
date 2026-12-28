package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.WorkDock
import dev.usetroupe.android.feature.chat.work.WorkLine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** One thing at a time stands over the input, and what is behind it is one tap away (mockups `c-queue`, `d-plan`, `d-long`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class ComposerTrayTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ComposerEvent>()
    private var opened = 0
    private var state by mutableStateOf(ComposerFakes.working)
    private val dock = WorkDock(WorkLine("Step 3 of 6", files = 3, added = 42, removed = 7)) { opened++ }
    private val trays = listOf("decision-card", "plan-card", "turn-error-card", "limit-card", "queue-card", "work-line", "tray-behind", "tray-failure")

    private fun show(first: ComposerUiState) {
        state = first
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                ComposerScreen(
                    state,
                    onEvent = {
                        events += it
                        state = state.reduce(it)
                    },
                    dock = dock,
                )
            }
        }
    }

    /** The tags of [trays] on the screen now. */
    private fun up(): Set<String> {
        composeRule.waitForIdle()
        return trays.filter { tag -> composeRule.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().any { it.layoutInfo.isPlaced } }.toSet()
    }

    private val failure = ComposerFakes.turnFailed.notice

    @Test
    fun theRequestStandsBeforeTheFailureTheQueueAndTheLine() {
        val all = ComposerFakes.approval.copy(notice = failure, queue = ComposerFakes.waiting(3).queue)
        show(all)
        val request = up()
        assertEquals(setOf("tray-failure", "tray-behind", "work-line"), request - "decision-card")
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
        state = all.copy(permission = null)
        assertEquals(setOf("turn-error-card", "tray-behind", "work-line"), up())
        state = all.copy(permission = null, notice = null)
        assertEquals("the line is the head of the queue", setOf("queue-card", "work-line"), up())
        state = ComposerFakes.working
        assertEquals(setOf("work-line"), up())
    }

    @Test
    fun aLimitStandsBeforeTheQueueAndAfterARequest() {
        val queue = ComposerFakes.waiting(3).queue
        show(ComposerFakes.limitReached.copy(busy = true, queue = queue))
        assertEquals(setOf("limit-card", "tray-behind", "work-line"), up())
        composeRule.onNodeWithText("Go on with Personal").assertIsDisplayed()
        state = ComposerFakes.approval.copy(notice = ComposerFakes.limitReached.notice, queue = queue)
        assertFalse("limit-card" in up())
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
    }

    @Test
    fun whatIsBehindARequestOpensWithOneTap() {
        show(ComposerFakes.approval.copy(notice = failure, queue = ComposerFakes.waiting(3).queue))
        composeRule.onNodeWithText("3 queued").performClick()
        assertEquals(ComposerSheet.Queue, state.sheet)
        composeRule.onNodeWithTag("queue-sheet").assertIsDisplayed()
        state = state.copy(sheet = null)
        composeRule.onNodeWithContentDescription("3 files changed").performClick()
        assertEquals(1, opened)
        composeRule.onNodeWithText("The agent stopped").performClick()
        assertTrue((state.notice as ComposerNotice.TurnError).detailsOpen)
        composeRule.onNodeWithText("What happened").assertIsDisplayed()
    }

    @Test
    fun threeMessagesShowAndTheRestAreBehindOneRow() {
        show(ComposerFakes.waiting(9))
        assertEquals(listOf("Use 429, not 503", "Add a test for a burst of 50", "Then write one line in the changelog"), rows())
        composeRule.onNodeWithText("6 more").performClick()
        composeRule.onNodeWithTag("queue-sheet").assertIsDisplayed()
        composeRule.onNodeWithText("9 queued").assertIsDisplayed()
        state = ComposerFakes.waiting(3)
        composeRule.waitForIdle()
        assertEquals(3, rows().size)
        composeRule.onNodeWithTag("queue-more").assertDoesNotExist()
    }

    private fun words(node: SemanticsNode) = node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString().orEmpty()

    private fun rows() = composeRule.onAllNodes(SemanticsMatcher("a message") { words(it).startsWith("Edit: ") }).fetchSemanticsNodes().map { words(it).removePrefix("Edit: ") }

    @Test
    fun theFirstMessageGoesIntoTheTurnOnlyWhenTheAgentTakesOne() {
        show(ComposerFakes.waiting(2, steer = true))
        composeRule.onAllNodesWithText("Steer").assertCountEquals(1)
        composeRule.onNodeWithContentDescription("Steer: Use 429, not 503").performClick()
        state = ComposerFakes.waiting(2)
        composeRule.onAllNodesWithText("Steer").assertCountEquals(0)
        composeRule.onNodeWithContentDescription("Send now: Use 429, not 503").performClick()
        composeRule.onNodeWithContentDescription("Remove from queue: Add a test for a burst of 50").performClick()
        assertEquals(listOf(ComposerEvent.SendQueuedNow("w0"), ComposerEvent.SendQueuedNow("w0"), ComposerEvent.RemoveQueued("w1")), events)
    }

    @Test
    fun aTapOnAMessageTakesItBackIntoTheInput() {
        show(ComposerFakes.waiting(2))
        composeRule.onNodeWithContentDescription("Edit: Add a test for a burst of 50").performClick()
        assertEquals("Add a test for a burst of 50", state.draft.text)
        state = ComposerFakes.working.copy(queue = listOf(QueuedPrompt("files", "", textOnly = false)))
        composeRule.onNode(hasContentDescription("Queued: Message with attachments")).assertIsDisplayed()
    }

    @Test
    fun aMessageIsMovedByAFingerAndByAScreenReader() {
        show(ComposerFakes.waiting(3).copy(sheet = ComposerSheet.Queue))
        composeRule.waitForIdle()
        val sheet = composeRule.onNodeWithTag("queue-sheet")
        val row = sheet.fetchSemanticsNode().size.height / 3f
        sheet.performTouchInput {
            down(Offset(120f, row / 2))
            advanceEventTime(700)
            repeat(10) { moveBy(Offset(0f, row / 5)) }
            up()
        }
        composeRule.waitForIdle()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.MoveQueued(0, 2)), events.filterIsInstance<ComposerEvent.MoveQueued>())
        events.clear()
        // The computer did not take the order, so the sheet goes back to its own.
        composeRule.mainClock.advanceTimeBy(1_100)
        fun moves(words: String) = composeRule.onAllNodes(hasContentDescription(words)).fetchSemanticsNodes().last().config.getOrNull(SemanticsActions.CustomActions).orEmpty()
        val middle = moves("Edit: Add a test for a burst of 50")
        assertEquals(listOf("Move up", "Move down"), middle.map { it.label })
        composeRule.runOnIdle { middle.first().action() }
        assertEquals(listOf<ComposerEvent>(ComposerEvent.MoveQueued(1, 0)), events)
    }

    @Test
    fun theSheetLeavesWithTheLastMessage() {
        show(ComposerFakes.waiting(1).copy(sheet = ComposerSheet.Queue))
        composeRule.onNodeWithTag("queue-sheet").assertIsDisplayed()
        state = state.copy(queue = emptyList())
        composeRule.waitForIdle()
        assertNull(state.sheet)
        state = state.copy(queue = ComposerFakes.waiting(1).queue)
        composeRule.onNodeWithTag("queue-sheet").assertDoesNotExist()
    }

    @Test
    fun aPlanIsAnsweredAndStartAsksOnceMoreInTheAgentsWords() {
        show(ComposerFakes.planAsked)
        composeRule.onNodeWithText("Start with this plan?").assertIsDisplayed()
        composeRule.onNodeWithText("6 steps").assertIsDisplayed()
        composeRule.onNodeWithText("Add a token bucket per user").assertIsDisplayed()
        composeRule.onNodeWithText("Cover the burst case in tests").assertIsDisplayed()
        composeRule.onNodeWithText("Count requests without a user by address").assertDoesNotExist()
        composeRule.onNodeWithText("Or say what to change", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("Start").performClick()
        assertEquals("it came under a finger that was there already", emptyList<ComposerEvent>(), events)
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Start").performClick()
        composeRule.onNodeWithText("Start without asking first?").assertIsDisplayed()
        composeRule.onNodeWithText("Yes, and auto-accept edits").assertIsDisplayed()
        SystemClock.sleep(500)
        composeRule.onAllNodesWithText("Start")[1].performClick()
        assertEquals(ComposerEvent.RespondPermission("perm-plan", "acceptEdits"), events.last())
        assertNull(state.sheet)
        events.clear()
        composeRule.onNodeWithText("Ask first").performClick()
        composeRule.onNodeWithText("Not yet").performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.RespondPermission("perm-plan", "default"), ComposerEvent.RespondPermission("perm-plan", "plan")), events)
    }

    @Test
    fun theWholePlanIsReadInItsSheetOverTheSameAnswers() {
        show(ComposerFakes.planAsked)
        composeRule.onNodeWithText("Read the whole plan").performClick()
        composeRule.onNodeWithTag("plan-whole").assertIsDisplayed()
        composeRule.onNodeWithText("Nothing else in the route changes.", substring = true).assertExists()
        SystemClock.sleep(500)
        composeRule.onAllNodesWithText("Not yet")[1].performClick()
        assertEquals(ComposerEvent.RespondPermission("perm-plan", "plan"), events.last())
    }

    @Test
    fun aFailureSaysWhatToDoNext() {
        show(ComposerFakes.turnFailed)
        composeRule.onNodeWithText("Claude API returned 529: overloaded. Your changes are kept.").assertIsDisplayed()
        composeRule.onNodeWithText("Details").performClick()
        composeRule.onNodeWithText("Code -32603", substring = true).assertIsDisplayed()
        composeRule.onAllNodesWithText("Try again")[1].performClick()
        assertEquals(listOf(ComposerEvent.ToggleErrorDetails, ComposerEvent.RetryTurn), events)
        state = state.copy(notice = ComposerNotice.TurnError("Boom"))
        composeRule.onNodeWithText("What happened").assertDoesNotExist()
        composeRule.onNodeWithText("Details").assertDoesNotExist()
    }
}

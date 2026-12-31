package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.width
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.WorkDock
import dev.usetroupe.android.feature.chat.work.WorkLine
import dev.usetroupe.android.feature.chat.work.WorkTab
import dev.usetroupe.android.feature.chat.work.WorkTone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import kotlin.math.ceil

/** One thing at a time stands over the input, and what is behind it is one tap away (mockups `c-queue`, `d-plan`, `d-long`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class ComposerTrayTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ComposerEvent>()
    private val opened = mutableListOf<WorkTab>()
    private var state by mutableStateOf(ComposerFakes.working)
    private val dock = WorkDock(
        line = WorkLine("Step 3 of 6", files = 3, added = 42, removed = 7, subagents = 2, tab = WorkTab.Subagents),
        rest = WorkLine("3 files changed", WorkTone.Quiet, files = 3, added = 42, removed = 7),
        onOpen = { opened += it },
    )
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

    /** "3 queued" is read to its last letter in a row that is just wide enough. */
    @Test
    fun aRowFadesOnlyWordsThatDoNotFit() {
        var width by mutableStateOf(300)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { RowOver("3 queued", Modifier.width(width.dp)) {} }
        }
        val words = composeRule.onNodeWithText("3 queued", useUnmergedTree = true)
        val drawn = mutableListOf<TextLayoutResult>()
        words.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(drawn) }
        val letters = ceil(drawn.single().getLineRight(0)).toInt()
        fun seen(): List<Color> = words.captureToImage().toPixelMap().let { map -> (0 until minOf(letters, map.width)).flatMap { x -> List(map.height) { y -> map[x, y] } } }
        val whole = seen()
        val rest = composeRule.runOnIdle { width } - words.getUnclippedBoundsInRoot().width.value.toInt()

        composeRule.runOnIdle { width = rest + letters + 1 }
        assertEquals("whole where it just fits", whole, seen())
        composeRule.runOnIdle { width = rest + letters - 8 }
        assertNotEquals("faded where it does not", whole.take(seen().size), seen())
    }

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
        assertEquals("the tab the row names", listOf(WorkTab.Changes), opened)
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
        SystemClock.sleep(500)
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
        SystemClock.sleep(500)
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
        assertEquals(listOf<ComposerEvent>(ComposerEvent.MoveQueued("w0", 2)), events.filterIsInstance<ComposerEvent.MoveQueued>())
        events.clear()
        // The computer did not take the order, so the sheet goes back to its own.
        composeRule.mainClock.advanceTimeBy(1_100)
        fun moves(words: String) = composeRule.onAllNodes(hasContentDescription(words)).fetchSemanticsNodes().last().config.getOrNull(SemanticsActions.CustomActions).orEmpty()
        val middle = moves("Edit: Add a test for a burst of 50")
        assertEquals(listOf("Move up", "Move down"), middle.map { it.label })
        composeRule.runOnIdle { middle.first().action() }
        assertEquals(listOf<ComposerEvent>(ComposerEvent.MoveQueued("w1", 0)), events)
    }

    @Test
    fun aLongPressOnTheTrayOpensTheOrderAndAScreenReaderMovesThere() {
        show(ComposerFakes.waiting(2))
        SystemClock.sleep(500)
        val row = composeRule.onNodeWithContentDescription("Edit: Use 429, not 503")
        assertEquals("Change the order", row.fetchSemanticsNode().config.getOrNull(SemanticsActions.OnLongClick)?.label)
        val moves = row.fetchSemanticsNode().config.getOrNull(SemanticsActions.CustomActions).orEmpty()
        assertEquals(listOf("Move down"), moves.map { it.label })
        composeRule.runOnIdle { moves.single().action() }
        assertEquals(listOf<ComposerEvent>(ComposerEvent.MoveQueued("w0", 1)), events)
        row.performTouchInput { longClick() }
        assertEquals(ComposerSheet.Queue, state.sheet)
        composeRule.onNodeWithTag("queue-sheet").assertIsDisplayed()
        assertTrue("the message stays in the queue", state.draft.isBlank)
        // A message with files cannot be edited, but it can be moved.
        state = ComposerFakes.working.copy(queue = List(2) { QueuedPrompt("f$it", "", textOnly = false) })
        composeRule.onAllNodes(hasContentDescription("Queued: Message with attachments"))[0].performTouchInput { longClick() }
        assertEquals(ComposerSheet.Queue, state.sheet)
        state = ComposerFakes.waiting(1)
        composeRule.waitForIdle()
        assertNull("one message has no order", row.fetchSemanticsNode().config.getOrNull(SemanticsActions.OnLongClick))
    }

    @Test
    fun whatWaitsSinceTheAppWasClosedHasOneSentenceAndOneButton() {
        show(ComposerFakes.paused(2))
        SystemClock.sleep(500)
        composeRule.onNodeWithText("The app was closed before these were sent.").assertIsDisplayed()
        composeRule.onAllNodes(hasContentDescription("Send now: Use 429, not 503")).assertCountEquals(0)
        composeRule.onNodeWithContentDescription("Send what waits").performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.SendHeld), events)

        state = ComposerFakes.paused(2, asking = true)
        composeRule.onNodeWithText("Checking whether they were sent…").assertIsDisplayed()
        composeRule.onAllNodes(hasContentDescription("Send what waits")).assertCountEquals(0)
        composeRule.onAllNodes(hasContentDescription("Remove from queue", substring = true)).assertCountEquals(0)
        state = state.copy(enabled = false)
        composeRule.onNodeWithText("These wait until your computer is back.").assertIsDisplayed()

        state = ComposerFakes.paused(1, doubt = true)
        composeRule.onNodeWithText("The computer cannot say whether it has this message.").assertIsDisplayed()
        composeRule.onNodeWithText("Send again").assertIsDisplayed()
        composeRule.onAllNodes(hasContentDescription("Edit", substring = true)).assertCountEquals(1)
        composeRule.onAllNodes(hasContentDescription("Remove from queue", substring = true)).assertCountEquals(1)
    }

    @Test
    fun aMessageThatCameAfterOneOfBeforeMovesOnlyAmongItsOwn() {
        val queue = ComposerFakes.paused(1).queue + ComposerFakes.waiting(3).queue.drop(1)
        show(ComposerFakes.working.copy(queue = queue))
        val row = composeRule.onNodeWithContentDescription("Edit: Then write one line in the changelog")
        val moves = row.fetchSemanticsNode().config.getOrNull(SemanticsActions.CustomActions).orEmpty()
        composeRule.runOnIdle { moves.single().action() }
        assertEquals(listOf<ComposerEvent>(ComposerEvent.MoveQueued("w2", 0)), events)
    }

    @Test
    fun aTapMeantForTheMessageThatJustLeftDoesNotRemoveTheNext() {
        val five = ComposerFakes.waiting(5)
        show(five)
        SystemClock.sleep(500)
        state = five.copy(queue = five.queue.drop(1))
        composeRule.onNodeWithContentDescription("Remove from queue: Add a test for a burst of 50").performClick()
        composeRule.onNodeWithContentDescription("Send now: Add a test for a burst of 50").performClick()
        assertEquals(emptyList<ComposerEvent>(), events)
        SystemClock.sleep(500)
        composeRule.onNodeWithContentDescription("Remove from queue: Add a test for a burst of 50").performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.RemoveQueued("w1")), events)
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
        composeRule.onNodeWithText("Yes, auto-accept edits").assertIsDisplayed()
        SystemClock.sleep(500)
        composeRule.onAllNodesWithText("Start")[1].performClick()
        assertEquals(ComposerEvent.RespondPermission("perm-plan", "exit-plan-accept-edits"), events.last())
        assertNull(state.sheet)
        events.clear()
        composeRule.onNodeWithText("Ask first").performClick()
        composeRule.onNodeWithText("Not yet").performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.RespondPermission("perm-plan", "exit-plan-default"), ComposerEvent.RespondPermission("perm-plan", "reject")), events)
    }

    @Test
    fun theWholePlanIsReadInItsSheetOverTheSameAnswers() {
        show(ComposerFakes.planAsked)
        composeRule.onNodeWithText("Read the whole plan").performClick()
        composeRule.onNodeWithTag("plan-whole").assertIsDisplayed()
        composeRule.onNodeWithText("Nothing else in the route changes.", substring = true).assertExists()
        SystemClock.sleep(500)
        composeRule.onAllNodesWithText("Not yet")[1].performClick()
        assertEquals(ComposerEvent.RespondPermission("perm-plan", "reject"), events.last())
    }

    @Test
    fun theWayToTheWholePlanIsThereForEveryPlan() {
        val request = ComposerFakes.planAsked.permission!!
        val plans = listOf(
            "## 1. Drop the old table\nThis deletes every row in production.\n## 2. Write the new one",
            "1. Read the route and every caller of it, then write down what each of them expects back\n2. Fix it",
            "1. Read it\n2. Fix it",
            "I read the route and then I fix it.",
        )
        show(ComposerFakes.planAsked)
        plans.forEach { plan ->
            state = ComposerFakes.planAsked.copy(permission = request.copy(plan = plan))
            composeRule.waitForIdle()
            composeRule.onNodeWithText("Read the whole plan").assertIsDisplayed()
        }
    }

    @Test
    fun aStartAfterWhichTheAgentNeverAsksSaysSo() {
        val warning = "Claude Code will edit files and run any command on the computer without asking. Use it only in a folder you can lose."
        show(ComposerFakes.planAsked("exit-plan-auto" to "Yes, and use auto mode", "exit-plan-bypass" to "Yes, and bypass permissions"))
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Start").performClick()
        composeRule.onNodeWithText("Yes, and use auto mode").assertIsDisplayed()
        composeRule.onNodeWithText(warning).assertDoesNotExist()
        state = ComposerFakes.planAsked("exit-plan-bypass" to "Yes, and bypass permissions")
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Start").performClick()
        composeRule.onNodeWithText(warning).assertIsDisplayed()
        composeRule.onNodeWithText("Yes, and bypass permissions").assertIsDisplayed()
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

package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What of the line stays when its words are long or the phone is narrow (mockup `c-work`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class WorkLineTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var width by mutableStateOf(396.dp)
    private var text by mutableStateOf(1f)
    private var opened = 0

    private fun show(line: WorkLine, now: Long = 134_000) = composeRule.setContent {
        CompositionLocalProvider(LocalWorkEnvironment provides WorkEnvironment(nowMs = now), LocalDensity provides Density(1f, text)) {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.width(width)) { WorkLineRow(line, onOpen = { opened++ }) }
            }
        }
    }

    /** The parts in the order they stand, by their place on the screen. */
    private fun seen(vararg parts: String): List<String> = parts.filter { part ->
        val nodes = composeRule.onAllNodes(hasText(part), useUnmergedTree = true).fetchSemanticsNodes()
        nodes.any { it.layoutInfo.isPlaced }
    }

    private val changes = "+42 −7"

    @Test
    fun aShortStepLeavesRoomForAllOfItAndATapOpensWork() {
        show(WorkLine("Step 3 of 6", sinceMs = 0, files = 3, added = 42, removed = 7))
        assertEquals(listOf("Step 3 of 6", "2m 14s", "3 files", changes), seen("Step 3 of 6", "2m 14s", "3 files", changes))
        composeRule.onNodeWithContentDescription("Step 3 of 6, 3 files changed").assertHeightIsEqualTo(44.dp).performClick()
        assertEquals(1, opened)
    }

    @Test
    fun besideSubagentsTheCountsAreEnough() {
        show(WorkLine("Step 3 of 6", sinceMs = 0, files = 3, added = 42, removed = 7, subagents = 2))
        assertEquals(listOf("2m 14s", "2", changes), seen("2m 14s", "2", "3 files", changes))
    }

    @Test
    fun aLongStepKeepsTheCountsLongest() {
        val long = "Running bun test tests/e2e/uploads/rate-limit.spec.ts --reporter line"
        show(WorkLine(long, sinceMs = 0, files = 3, added = 42, removed = 7, subagents = 0))
        val left = listOf(396, 330, 270, 200, 150).map { dp ->
            width = dp.dp
            composeRule.waitForIdle()
            val bounds = composeRule.onNodeWithText(long, useUnmergedTree = true).fetchSemanticsNode()
            assertTrue("the words keep a place at $dp", bounds.layoutInfo.isPlaced)
            seen("2m 14s", "3 files", changes)
        }
        assertEquals("nothing comes back in less room", left.sortedByDescending { it.size }, left)
        assertEquals(listOf("2m 14s", "3 files", changes), left.first())
        assertTrue("the word goes first: $left", left.none { "3 files" in it && "2m 14s" !in it })
        assertTrue("the counts go last: $left", left.none { "2m 14s" in it && changes !in it })
        assertEquals("the line has them all once, then none", emptyList<String>(), left.last())
    }

    @Test
    fun largeTextMakesTheLineHigherAndKeepsItWhole() {
        text = 2f
        show(WorkLine("Step 3 of 6", sinceMs = 0, files = 3, added = 42, removed = 7))
        composeRule.onNodeWithTag("work-line").assertHeightIsAtLeast(44.dp)
        val row = composeRule.onNodeWithTag("work-line").fetchSemanticsNode()
        val words = composeRule.onNodeWithText("Step 3 of 6", useUnmergedTree = true).fetchSemanticsNode()
        assertTrue("${words.size} in ${row.size}", words.size.height <= row.size.height)
    }

    @Test
    fun thePageOfThePlanLeavesWithThePlan() {
        val steps = List(5) { PlanItem("step $it", if (it == 0) PlanStatus.InProgress else PlanStatus.Pending) }
        var state by mutableStateOf(ChatWorkUiState(plan = steps, status = StripStatus.Working("Editing"), nowMs = 1))
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { ChatWorkScreen(state, onEvent = {}, initialSheet = WorkTab.Changes) {} }
        }
        composeRule.onNodeWithText("Read the whole plan").performClick()
        composeRule.onNodeWithTag("work-plan-page").assertExists()
        state = state.copy(plan = emptyList(), status = StripStatus.Idle)
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("work-plan-page").assertDoesNotExist()
        composeRule.onNodeWithTag("work-plan").assertDoesNotExist()
        composeRule.onNodeWithText("No changes from this chat yet.").assertExists()
        state = state.copy(plan = steps, status = StripStatus.Working("Editing"))
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("work-plan-page").assertDoesNotExist()
    }

    @Test
    fun aTurnThatStartsWhileDiscardIsAskedTurnsItOffAndSaysWhy() {
        val events = mutableListOf<WorkEvent>()
        val changes = ChangesUiState(listOf(ChangedFile("a.ts", "", added = 12, removed = 1)), source = ChangesSource.Git, canDiscard = true)
        var state by mutableStateOf(ChatWorkUiState(changes = changes))
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { ChatWorkScreen(state, onEvent = { events += it }, initialSheet = WorkTab.Changes) {} }
        }
        composeRule.onNodeWithTag("discard-all").performClick()
        composeRule.onNodeWithTag("discard-confirm").assertIsEnabled()
        state = state.copy(changes = changes.copy(turnActive = true))
        composeRule.onNodeWithTag("discard-confirm").assertIsNotEnabled().performClick()
        composeRule.onNodeWithText("Discard changes in 1 file?").assertExists()
        composeRule.onNodeWithText("Stop the turn to discard.").assertIsDisplayed()
        assertEquals(emptyList<WorkEvent>(), events)
        state = state.copy(changes = changes)
        composeRule.onNodeWithTag("discard-confirm").performClick()
        assertEquals(listOf<WorkEvent>(WorkEvent.DiscardAll), events)
    }

    @Test
    fun aTurnThisPhoneNeverSawStartHasNoTime() {
        show(WorkLine("Working", files = 1, added = 3))
        assertEquals(emptyList<String>(), seen("0s", "2m 14s"))
        assertEquals(listOf("1 file", "+3"), seen("1 file", "+3"))
    }
}

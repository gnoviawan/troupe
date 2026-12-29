package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ToolCallStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A turn that used more than a hundred subagents, in the chat and in the Work sheet. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
abstract class ManySubagentsScreenshots(private val look: String, private val dark: Boolean = true) {
    @get:Rule
    val composeRule = createComposeRule()

    private fun subagent(index: Int, status: SubagentStatus): WorkToolCall {
        val base = WorkFakes.reviewers.first()
        val start = WorkFakes.NOW - 42 * 3_600_000L - 54 * 60_000L
        val runs = status == SubagentStatus.Running
        return base.copy(
            toolCallId = "many-$index",
            title = "Task ${index + 1}",
            status = if (runs) ToolCallStatus.InProgress else ToolCallStatus.Completed,
            timestamp = start,
            subagent = base.subagent?.copy(
                title = "Task ${index + 1}",
                activity = if (runs) SubagentActivity.Running else SubagentActivity.Idle,
                endReason = when (status) {
                    SubagentStatus.Failed -> SubagentEndReason.Failed
                    SubagentStatus.Stopped -> SubagentEndReason.Cancelled
                    else -> SubagentEndReason.Completed
                },
                startedAt = start,
                endedAt = if (runs) null else WorkFakes.NOW,
                detail = "7 tools · Running tests",
                detailFailed = status == SubagentStatus.Failed,
            ),
        )
    }

    /** 121 done, then 16 failed, then 1 stopped. */
    private val ended = List(138) { subagent(it, if (it < 121) SubagentStatus.Done else if (it < 137) SubagentStatus.Failed else SubagentStatus.Stopped) }

    private fun shoot(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/many-subagents/${name}_$look.png")
    }

    private fun content(body: @Composable () -> Unit) = composeRule.setContent {
        TroupeTheme(dark = dark, reducedMotion = true) {
            Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { body() }
        }
    }

    private fun group(calls: () -> List<WorkToolCall>, turn: ParentTurn) = content {
        CompositionLocalProvider(LocalWorkEnvironment provides ChatWorkUiState(nowMs = WorkFakes.NOW).environment {}) {
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp)) { SubagentGroup(calls(), turn) }
        }
    }

    private fun header() = composeRule.onNodeWithContentDescription("138 subagents", substring = true)

    /** The titles of the rows on the page, in their order. */
    private fun rows(): List<String> = composeRule
        .onAllNodes(SemanticsMatcher("a subagent's row") { node -> node.config.getOrNull(SemanticsProperties.ContentDescription)?.any { it.startsWith("Task ") } == true })
        .fetchSemanticsNodes()
        .map { it.config[SemanticsProperties.ContentDescription].first().substringBefore(",") }

    @Test
    fun theHeaderSaysHowTheyStand() {
        group({ ended }, ParentTurn.Ended)
        shoot("group")
        assertEquals("folded", emptyList<String>(), rows())

        val counts = composeRule.onNode(hasText("121\u00A0done", substring = true), useUnmergedTree = true)
        val layouts = mutableListOf<TextLayoutResult>()
        counts.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val words = layouts.single()
        val lines = List(words.lineCount) { words.layoutInput.text.text.substring(words.getLineStart(it), words.getLineEnd(it)).trim() }
        assertEquals("121\u00A0done\u00A0· 16\u00A0failed\u00A0· 1\u00A0stopped", lines.joinToString(" "))
        assertTrue("a line ends between two counts: $lines", lines.dropLast(1).all { it.endsWith("·") })
    }

    @Test
    fun aTapOpensAFewAndTheFailedOnesComeFirst() {
        group({ ended }, ParentTurn.Ended)
        header().performClick()
        shoot("group_open")
        assertEquals((122..126).map { "Task $it" }, rows())

        composeRule.onNodeWithText("Show 20 more").performScrollTo().performClick()
        composeRule.waitForIdle()
        assertEquals("the failed ones, the stopped one, then the others", (122..138).map { "Task $it" } + (1..8).map { "Task $it" }, rows())
    }

    @Test
    fun whileTheyWorkTheGroupStaysFoldedAndNoRowMoves() {
        var calls by mutableStateOf(List(138) { subagent(it, if (it < 130) SubagentStatus.Done else SubagentStatus.Running) })
        group({ calls }, ParentTurn.Active)
        shoot("group_live")
        assertEquals("folded", emptyList<String>(), rows())

        header().performClick()
        composeRule.waitForIdle()
        val before = rows()
        assertEquals("those that work come first", (131..135).map { "Task $it" }, before)

        calls = calls.mapIndexed { index, call -> if (index == 130) subagent(index, SubagentStatus.Done) else call }
        composeRule.waitForIdle()
        assertEquals("one ended", before, rows())

        calls = List(138) { subagent(it, SubagentStatus.Done) }
        composeRule.waitForIdle()
        assertEquals("all ended, and the reader has it open", before, rows())
    }

    @Test
    fun theWorkSheetGivesEachOneLine() {
        val long = "Checked the upload route, the bucket and the limits, and wrote down each caller with the header it sends and the answer it gets back."
        val state = ChatWorkUiState(
            nowMs = WorkFakes.NOW,
            subagents = List(138) {
                SubagentRowState("s$it", "Task ${it + 1}", if (it == 9) SubagentStatus.Running else SubagentStatus.Done, detail = if (it == 9) "7 tools · Running tests" else long, elapsedMs = 52_000)
            },
        )
        content { ChatWorkScreen(state, onEvent = {}, initialSheet = WorkTab.Subagents) {} }
        shoot("sheet")

        val lines = composeRule.onAllNodes(hasText(long, substring = true), useUnmergedTree = true)
        lines.assertCountEquals(SUBAGENTS_PER_PAGE - 1)
        val layouts = mutableListOf<TextLayoutResult>()
        lines[0].performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        assertEquals(1, layouts.single().lineCount)

        composeRule.onAllNodesWithText("Task 21", substring = true).assertCountEquals(0)
        composeRule.onNodeWithText("Show 20 more").performScrollTo().performClick()
        composeRule.onNodeWithText("Task 21", substring = true).assertExists()
    }
}

@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ManySubagentsDarkTest : ManySubagentsScreenshots("dark")

@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ManySubagentsLightTest : ManySubagentsScreenshots("light", dark = false)

@Config(sdk = [34], qualifiers = "w360dp-h640dp-xhdpi")
class ManySubagentsSmallTest : ManySubagentsScreenshots("small")

@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi", fontScale = 2f)
class ManySubagentsLargeTextTest : ManySubagentsScreenshots("large-text")

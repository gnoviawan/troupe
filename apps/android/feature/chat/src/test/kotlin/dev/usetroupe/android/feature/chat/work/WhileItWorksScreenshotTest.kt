package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerScreen
import dev.usetroupe.android.feature.chat.composer.ComposerSheet
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.composer.rememberComposerOpening
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What stands over the input while the agent works, with the words of the mockups (`c-work`, `c-steer`, `c-queue`, `d-plan`, `t-work`, `d-long`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
abstract class WhileItWorksScreenshots(private val look: String, private val dark: Boolean = true) {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<WorkEvent>()

    private val turn = ChatWorkUiState(
        status = StripStatus.Working("Editing"),
        working = WorkingLine("Working", sinceMs = WorkFakes.NOW - 134_000, files = 3, added = 42, removed = 7),
        changes = ChangesUiState(
            files = listOf(
                ChangedFile("routes/upload.ts", "routes", 24, 3, ChangedFileStatus.Modified),
                ChangedFile("lib/bucket.ts", "lib", 14, 0, ChangedFileStatus.Added, unseen = true),
                ChangedFile("config/limits.ts", "config", 4, 4, ChangedFileStatus.Modified),
            ),
            source = ChangesSource.Git,
            canDiscard = true,
        ),
        agentName = WorkFakes.AGENT,
        nowMs = WorkFakes.NOW,
    )

    private fun step(words: String) = turn.copy(working = turn.working?.copy(text = words))

    private fun plan(steps: Int, active: Int) = List(steps) {
        PlanItem(
            "Step ${it + 1}: ${if (it % 4 == 1) "read each route that takes an upload and write down who calls it" else "change the route"}",
            if (it + 1 < active) PlanStatus.Completed else if (it + 1 == active) PlanStatus.InProgress else PlanStatus.Pending,
        )
    }

    private val bypass = "exit-plan-bypass" to "Yes, and bypass permissions"

    private val running = List(2) { SubagentRowState("s$it", if (it == 0) "Read the upload tests" else "Find who calls the route", SubagentStatus.Running, detail = "Reading upload.spec.ts", elapsedMs = 48_000, canStop = true) }

    private fun show(name: String, work: ChatWorkUiState, composer: ComposerUiState = ComposerFakes.working, sheet: WorkTab? = null, writing: Boolean = false, before: () -> Unit = {}) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                    PageHeader(title = "Rate limit the upload route", line = "api-server · rate-limit", onBack = {})
                    ChatWorkScreen(work, onEvent = { events += it }, modifier = Modifier.weight(1f), initialSheet = sheet) { dock ->
                        ComposerScreen(composer, onEvent = {}, opening = rememberComposerOpening(open = writing), transcript = { Spacer(Modifier.weight(1f)) }, dock = dock)
                    }
                }
            }
        }
        composeRule.waitForIdle()
        before()
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/while-it-works/${name}_$look.png")
    }

    @Test fun work() = show("c-work", turn.copy(working = turn.working?.copy(text = "Step 3 of 6"), subagents = running))

    @Test fun workLongStep() = show("c-work_long-step", step("Running bun test tests/e2e/uploads/rate-limit.spec.ts --reporter line"))

    @Test fun workAfterTheTurn() = show("c-work_after", turn.copy(status = StripStatus.Idle, working = null), ComposerFakes.working.copy(busy = false))

    @Test fun steer() = show("c-steer", turn, ComposerFakes.working.copy(draft = ComposerDraft("Use 429, not 503"), canSteer = true), writing = true) {
        composeRule.onNodeWithText("Steer").assertIsDisplayed()
    }

    @Test fun oneWaits() = show("c-queue_1", turn, ComposerFakes.waiting(1, steer = true))

    @Test fun threeWait() = show("c-queue_3", turn, ComposerFakes.waiting(3))

    @Test fun nineWait() = show("c-queue_9", turn, ComposerFakes.waiting(9))

    private val rest = turn.copy(status = StripStatus.Idle, working = null)

    @Test fun oneWaitsSinceTheAppWasClosed() = show("c-queue_closed-1", rest, ComposerFakes.paused(1))

    @Test fun threeWaitSinceTheAppWasClosed() = show("c-queue_closed-3", rest, ComposerFakes.paused(3))

    @Test fun threeThatAreLookedUp() = show("c-queue_closed-checking", rest, ComposerFakes.paused(3, asking = true))

    @Test fun oneTheComputerCannotSay() = show("c-queue_closed-doubt", rest, ComposerFakes.paused(1, doubt = true))

    @Test fun threeThatWaitForTheComputer() = show("c-queue_closed-away", rest, ComposerFakes.paused(3, asking = true).copy(enabled = false))

    @Test fun threeInTheSheetSinceTheAppWasClosed() = show("c-queue_closed-sheet", rest, ComposerFakes.paused(3).copy(sheet = ComposerSheet.Queue))

    @Test fun nineInTheSheet() = show("c-queue_sheet", turn, ComposerFakes.waiting(9, steer = true).copy(sheet = ComposerSheet.Queue))

    @Test fun planAsked() = show("d-plan", turn, ComposerFakes.planAsked)

    @Test fun planWhole() = show("d-plan_whole", turn, ComposerFakes.planAsked.copy(sheet = ComposerSheet.Command("perm-plan")))

    @Test fun planStart() = show("d-plan_start", turn, ComposerFakes.planAsked.copy(sheet = ComposerSheet.ConfirmAlways("perm-plan", "exit-plan-accept-edits", "Yes, auto-accept edits", "Ready to code?")))

    /** The answers of a chat whose agent may also go on without ever asking: the last one has a row of its own. */
    @Test fun planWithMoreAnswers() = show("d-plan_answers", turn, ComposerFakes.planAsked("exit-plan-auto" to "Yes, and use auto mode", bypass))

    @Test fun planNeverAsks() = show("d-plan_never-asks", turn, ComposerFakes.planAsked(bypass).copy(sheet = ComposerSheet.ConfirmAlways("perm-plan", bypass.first, bypass.second, "Ready to code?")))

    @Test fun requestOverTheQueue() = show("d-long", turn, ComposerFakes.approval.copy(queue = ComposerFakes.waiting(3).queue))

    @Test fun failureOverTheQueue() = show("turn-failed", turn.copy(status = StripStatus.Idle, working = null), ComposerFakes.turnFailed.copy(queue = ComposerFakes.waiting(2).queue))

    @Test fun failureDetails() = show("turn-failed_details", turn, ComposerFakes.turnFailedDetails)

    @Test fun changesTab() = show("t-work", turn.copy(status = StripStatus.Idle, working = null), sheet = WorkTab.Changes)

    @Test fun subagentsTab() = show("t-work_subagents", turn.copy(subagents = running), sheet = WorkTab.Subagents)

    @Test fun backgroundTab() = show("t-work_background", turn.copy(background = WorkFakes.backgroundV2.background), sheet = WorkTab.Background)

    @Test fun shortPlanOverTheTabs() = show("t-work_plan", turn.copy(plan = plan(30, 17)), sheet = WorkTab.Changes)

    /** Thirty steps have a page of their own, which opens where the agent is, and the way back is the title's. */
    @Test fun thirtySteps() = show("t-work_plan-30", turn.copy(plan = plan(30, 17)), sheet = WorkTab.Changes) {
        composeRule.onNodeWithText("Read the whole plan").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("work-plan-page").assertExists()
        composeRule.onNodeWithContentDescription("Step 17: change the route, in progress").assertIsDisplayed()
    }

    @Test fun discardAsksOnItsOwnPage() = show("t-work_discard", turn.copy(status = StripStatus.Idle, working = null), sheet = WorkTab.Changes) {
        composeRule.onNodeWithText("Discard all").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Discard changes in 3 files?").assertIsDisplayed()
        assertEquals("nothing goes before the second tap", emptyList<WorkEvent>(), events)
    }
}

@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class WhileItWorksDarkTest : WhileItWorksScreenshots("dark")

@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class WhileItWorksLightTest : WhileItWorksScreenshots("light", dark = false)

@Config(sdk = [34], qualifiers = "w360dp-h640dp-xhdpi")
class WhileItWorksSmallTest : WhileItWorksScreenshots("small")

@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi", fontScale = 2f)
class WhileItWorksLargeTextTest : WhileItWorksScreenshots("large-text")

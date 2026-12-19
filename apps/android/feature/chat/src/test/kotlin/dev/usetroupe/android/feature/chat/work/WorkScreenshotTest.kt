package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerScreen
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Agent work rows, the plan bar, the status rail and its sheets at the PWA's 412x915 dp phone
 * viewport. Captures that mirror a PWA screenshot carry its name. The user bubble is a stand-in
 * for the transcript unit's own row.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class WorkScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/work/$name.png")
    }

    /** The chat column: work chrome around the composer dock and a transcript of [fake]. */
    private fun chat(name: String, fake: WorkFake, sheet: StatusKind? = null, dark: Boolean = true) = capture(name, dark) {
        ChatWorkScreen(fake.state, onEvent = {}, initialSheet = sheet) {
            ComposerScreen(ComposerFakes.composerBusy, onEvent = {}, transcript = { FakeTranscript(fake) })
        }
    }

    private fun chrome(name: String, state: ChatWorkUiState, sheet: StatusKind? = null, dark: Boolean = true) =
        chat(name, WorkFake(state, emptyList()), sheet, dark)

    /** Work rows on the chat background with the environment a chat would provide. */
    private fun rows(name: String, state: ChatWorkUiState = ChatWorkUiState(nowMs = WorkFakes.NOW), dark: Boolean = true, content: @Composable ColumnScope.() -> Unit) =
        capture(name, dark) {
            CompositionLocalProvider(LocalWorkEnvironment provides state.environment {}) {
                Column(
                    Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    content = content,
                )
            }
        }

    // Mirrors of the PWA captures.
    @Test fun planExpanded() = chat("09-plan-expanded", WorkFakes.planExpanded)

    @Test fun busyDock() = chat("12a-busy-dock-plan-changes-pill", WorkFakes.busyDock)

    @Test fun subagentsRunning() = chat("13a-subagents-running", WorkFakes.subagentsRunning)

    @Test fun subagentsSheet() = chat("13b-subagents-sheet", WorkFakes.subagentsSheet, StatusKind.Subagents)

    // Light.
    @Test fun planExpandedLight() = chat("09-plan-expanded_light", WorkFakes.planExpanded, dark = false)

    @Test fun changesSheetLight() = chrome("work_changes_sheet_rows_light", WorkFakes.changesRows, StatusKind.Changes, dark = false)

    // Rail and sheets.
    @Test fun railAllSegments() = chrome("work_rail_all_segments", WorkFakes.railAll)

    @Test fun subagentsSheetMixed() = chrome("work_subagents_sheet_mixed", WorkFakes.railAll, StatusKind.Subagents)

    @Test fun backgroundSheet() = chrome("work_background_sheet", WorkFakes.background, StatusKind.Background)

    @Test fun changesSheetRows() = chrome("work_changes_sheet_rows", WorkFakes.changesRows, StatusKind.Changes)

    @Test fun changesSheetLoading() = chrome("work_changes_sheet_loading", WorkFakes.changesLoading, StatusKind.Changes)

    @Test fun changesSheetEmpty() = chrome("work_changes_sheet_empty", WorkFakes.changesEmpty, StatusKind.Changes)

    @Test fun changesSheetError() = chrome("work_changes_sheet_error", WorkFakes.changesError, StatusKind.Changes)

    @Test fun changesSheetDiscarding() = chrome("work_changes_sheet_discarding", WorkFakes.changesDiscarding, StatusKind.Changes)

    @Test fun changesSheetConfirm() = capture("work_changes_sheet_confirm") {
        TroupeMobileSheet(
            visible = true,
            onDismissRequest = {},
            title = StatusKind.Changes.title,
            bodyPadding = PaddingValues(start = 8.dp, end = 8.dp),
            bodySpacing = 0.dp,
        ) { _ ->
            ChangesPanel(WorkFakes.changesConfirm.rail.changes, onEvent = {}, initialConfirm = true)
        }
    }

    // Plan.
    @Test fun planCollapsed() = capture("work_plan_collapsed") { PlanPanel(PlanUiState(WorkFakes.planEntries)) }

    @Test fun planWithDetail() = capture("work_plan_detail") { PlanPanel(WorkFakes.planWithDetail) }

    // Turns.
    @Test fun turnDone() = chat("work_turn_worked_collapsed", WorkFakes.turnDone)

    @Test fun turnAttention() = chat("work_turn_needs_attention", WorkFakes.turnAttention)

    @Test fun turnLong() = chat("work_turn_show_earlier", WorkFakes.turnLong)

    @Test fun workRunOpen() = rows("work_run_open") {
        val (group, _) = WorkFakes.busyDock.activity()!!
        val run = layoutTurnSteps(group.items).workRuns.values.first()
        WorkRunGroup(run, isLiveTail = false, initiallyOpen = true)
    }

    // Tool cards.
    @Test fun toolCardsCollapsed() = rows("work_tool_cards_collapsed", WorkFakes.background) {
        ToolCallCard(WorkFakes.commandDone)
        ToolCallCard(WorkFakes.readCall)
        ToolCallCard(WorkFakes.searchCall)
        ToolCallCard(WorkFakes.runningCommand)
        ToolCallCard(WorkFakes.failedCommand)
        ToolCallCard(WorkFakes.commandDone.copy(toolCallId = "x-pending", status = ToolCallStatus.Pending, terminalOutput = null))
    }

    @Test fun toolCardExpanded() = rows("work_tool_card_expanded") {
        ToolCallCard(WorkFakes.commandDone, initiallyOpen = true)
        ToolCallCard(WorkFakes.searchCall, initiallyOpen = true)
    }

    @Test fun toolCardFailedExpanded() = rows("work_tool_card_failed_expanded") {
        ToolCallCard(WorkFakes.failedCommand, initiallyOpen = true)
    }

    @Test fun editDiffs() = rows("work_edit_diff_collapsed") {
        ToolCallCard(WorkFakes.editCall)
        ToolCallCard(WorkFakes.createCall)
    }

    @Test fun editDiffExpanded() = rows("work_edit_diff_expanded") {
        val diff = WorkFakes.editCall.content.first() as ToolCallContent.Diff
        EditDiffBlock(diff, onOpenFile = { _, _ -> }, initiallyExpanded = true)
        val created = WorkFakes.createCall.content.first() as ToolCallContent.Diff
        EditDiffBlock(created, running = true, onOpenFile = null, initiallyExpanded = true)
    }

    // Thoughts.
    @Test fun thoughtStreaming() = rows("work_thought_streaming") {
        ThoughtGroup(WorkFakes.thoughtsStreaming, isLiveTail = true)
    }

    @Test fun thoughtSettled() = rows("work_thought_settled") {
        ThoughtGroup(WorkFakes.thoughtsSettled, isLiveTail = false)
        ThoughtGroup(WorkFakes.thoughtsSettled.map { it.copy(id = "t-open") }, isLiveTail = false, initiallyOpen = true)
    }

    // Subagents.
    @Test fun subagentGroupSettled() = rows("work_subagent_group_settled") {
        val done = WorkFakes.subagentsRunning.activity()!!.first.items
            .filterIsInstance<TimelineItem.Tool>()
            .map { it.tool }
            .mapIndexed { i, call ->
                call.copy(
                    status = ToolCallStatus.Completed,
                    subagent = call.subagent?.copy(
                        activity = SubagentActivity.Idle,
                        endReason = if (i == 0) SubagentEndReason.Completed else SubagentEndReason.Failed,
                        endedAt = WorkFakes.NOW - 1_000,
                        detailFailed = i == 1,
                        detail = if (i == 1) "Rate limited" else "6 tools",
                    ),
                )
            }
        SubagentGroup(done, ParentTurn.Ended)
        SubagentGroup(done.take(1), ParentTurn.Ended)
    }
}

/** The transcript part of a fake: stand-in user bubbles, work rows, plain replies. */
@Composable
private fun ColumnScope.FakeTranscript(fake: WorkFake) {
    Column(
        Modifier
            .weight(1f)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        fake.items.forEach { item ->
            when {
                item is TimelineItem.Message && item.message.role == MessageRole.User -> UserBubble(agentText(item.message))
                item is TimelineItem.Message -> PlainNarration(item.message, true)
                else -> {
                    val parent = (item as? TurnActivityItem)?.let { activityParentTurn(fake.items, it) } ?: ParentTurn.Ended
                    WorkRow(item, parent)
                }
            }
        }
    }
}

@Composable
private fun UserBubble(text: String) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        Text(
            text,
            style = TroupeTheme.typography.body,
            color = TroupeTheme.colors.foreground,
            modifier = Modifier
                .widthIn(max = 300.dp)
                .background(TroupeTheme.colors.secondary, RoundedCornerShape(24.dp))
                .padding(horizontal = 16.dp, vertical = 12.dp),
        )
    }
}

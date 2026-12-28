package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerScreen
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.composer.QueuedPrompt
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The work surface at the PWA's 412x915 dp phone viewport: the line on top of the composer, the
 * Work sheet's tabs, one-line steps and the turn states. Captures named after a mockup screen
 * (`chat-working`, `d-plan`, …) mirror it. The user bubble stands in for the transcript's own row.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class WorkScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, before: () -> Unit = {}, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.waitForIdle()
        before()
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/work/$name.png")
    }

    /** A chat screen: top bar, a transcript of [fake], the work line, the composer, the Work sheet. */
    private fun chat(
        name: String,
        fake: WorkFake,
        sheet: WorkTab? = null,
        dark: Boolean = true,
        title: String = WorkFakes.CHAT_TITLE,
        subtitle: String = "Claude Code · troupe-web",
        busy: Boolean = true,
        from: String? = null,
        composer: ComposerUiState = if (busy) ComposerFakes.composerBusy else ComposerFakes.composerEmpty,
        before: () -> Unit = {},
    ) = capture(name, dark, before) {
        Column(Modifier.fillMaxSize()) {
            PageHeader(title = title, line = subtitle, onBack = {})
            ChatWorkScreen(fake.state, onEvent = {}, modifier = Modifier.weight(1f), initialSheet = sheet) { dock ->
                ComposerScreen(composer, onEvent = {}, transcript = { FakeTranscript(fake, from) }, dock = dock)
            }
        }
    }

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

    // ---- Mockup screens ---------------------------------------------------------------------

    @Test fun chatWorking() = chat("chat-working", WorkFakes.chatWorking)

    @Test fun chatWorkingLight() = chat("chat-working_light", WorkFakes.chatWorking, dark = false)

    // ---- Chat UI v2, flows C and F ---------------------------------------------------------

    @Test fun c1LiveTurn() = chat("v2-c1-live-turn", WorkFakes.liveTurn)

    /** Opens the run of steps whose row starts with [label]. */
    private fun openRun(label: String) {
        composeRule.onNodeWithContentDescription(label, substring = true).performClick()
        composeRule.waitForIdle()
    }

    @Test fun stepsFolded() = chat("steps_folded", WorkFakes.interleavedTurn)

    @Test fun stepsFoldedLight() = chat("steps_folded_light", WorkFakes.interleavedTurn, dark = false)

    @Test fun stepsOpen() = chat("steps_open", WorkFakes.interleavedTurn) { openRun("Thought 2 times") }

    @Test fun c2ThoughtAndOutput() = chat("v2-c2-thought-output", WorkFakes.thoughtAndOutput) {
        openRun("Thought, ran 1 command")
        composeRule.onAllNodesWithText("Thought for", substring = true)[0].performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Ran bun test visual --ci", substring = true).performClick()
    }

    @Test fun c3EditDiff() = chat("v2-c3-edit-diff", WorkFakes.liveTurn) {
        openRun("Read 1 file, ran 1 search")
        composeRule.onNodeWithContentDescription("Edited login.spec.ts", substring = true).performClick()
    }

    @Test fun c4Queue() = chat(
        "v2-c4-queue",
        WorkFakes.liveTurn,
        composer = ComposerFakes.composerBusy.copy(queue = listOf(QueuedPrompt("q1", "Then open a PR with a short summary"))),
    )

    @Test fun c5Plan() = chat("v2-c5-plan", WorkFakes.chatWorking)

    @Test fun c6Stopped() = chat("v2-c6-stopped", WorkFakes.stoppedTurn, busy = false)

    @Test fun f1Changes() = chat("v2-f1-changes", WorkFake(WorkFakes.gitChanges, emptyList()), WorkTab.Changes, busy = false)

    @Test fun f1DiscardConfirm() = chat("v2-f1-discard-confirm", WorkFake(WorkFakes.gitChanges, emptyList()), WorkTab.Changes, busy = false) {
        composeRule.onNodeWithTag("discard-all").performClick()
    }

    @Test fun f5Background() = chat("v2-f5-background", WorkFake(WorkFakes.backgroundV2, emptyList()), WorkTab.Background, busy = false)

    @Test fun f5BackgroundOutput() = chat("v2-f5-background-output", WorkFake(WorkFakes.backgroundV2, emptyList()), WorkTab.Background, busy = false) {
        composeRule.onNodeWithText("bun run lint", substring = true).performClick()
    }

    // ---- Earlier mockup screens --------------------------------------------------------------

    @Test fun changes() = chat("changes", WorkFakes.chatWorking, WorkTab.Changes)

    @Test fun changesLight() = chat("changes_light", WorkFakes.chatWorking, WorkTab.Changes, dark = false)

    @Test fun subagents() = chat("d-subagents", WorkFakes.chatWorking.copy(state = WorkFakes.subagentsSheet), WorkTab.Subagents)

    @Test fun background() = chat("d-background", WorkFakes.chatWorking.copy(state = WorkFakes.backgroundSheet), WorkTab.Background)

    @Test fun stripIdle() = chat(
        "strip-idle",
        WorkFakes.chatWorking.copy(
            state = WorkFakes.chatWorking.state.copy(status = StripStatus.Idle, plan = emptyList(), subagents = emptyList(), background = emptyList()),
        ),
        busy = false,
    )

    /** A failed step no longer keeps its turn open: the reader opens it. */
    private fun openFailedTurn() {
        composeRule.onNodeWithText("1 step failed").performClick()
        composeRule.waitForIdle()
        openRun("Read 1 file, edited 1 file")
    }

    @Test fun failedTurn() = chat("d-failed-turn", WorkFakes.failedTurn, busy = false, before = ::openFailedTurn)

    @Test fun failedTurnLight() = chat("d-failed-turn_light", WorkFakes.failedTurn, busy = false, dark = false, before = ::openFailedTurn)

    @Test
    @Config(qualifiers = "w320dp-h740dp-xxhdpi")
    fun failedTurnNarrow() {
        val label = "Ask Claude Code to fix"
        chat("d-failed-turn_320", WorkFakes.failedTurn, busy = false) {
            openFailedTurn()
            composeRule.onNodeWithText(label).performScrollTo()
        }
        composeRule.onNodeWithText("Try again").assertIsDisplayed()
        val drawn = mutableListOf<TextLayoutResult>()
        composeRule.onNodeWithText(label, useUnmergedTree = true).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(drawn) }
        assertEquals("the button shows all its words", label.length, drawn.single().getLineEnd(0, visibleEnd = true))
    }

    @Test fun failedTurnFolded() = chat("d-failed-turn_folded", WorkFakes.failedTurn, busy = false)

    /** The finished turn opens on a tap; the earlier one stays folded. */
    @Test fun longTurn() = chat("d-long-turn", WorkFakes.longTurn, busy = false, title = "Add dark mode to settings") {
        composeRule.onNodeWithText("Worked 4m 10s", substring = true).performClick()
    }

    @Test fun longTurnFolded() = chat("d-long-turn_folded", WorkFakes.longTurn, busy = false, title = "Add dark mode to settings")

    @Test fun longTurnSteps() = chat("d-long-turn_steps", WorkFakes.longTurn, busy = false, title = "Add dark mode to settings") {
        composeRule.onNodeWithText("Worked 4m 10s", substring = true).performClick()
        composeRule.waitForIdle()
        openRun("Thought, read 44 files")
    }

    @Test fun subagentDetail() = chat(
        "d-subagent-detail",
        WorkFakes.subagentDetail,
        title = "Find other tests that sleep",
        subtitle = "Subagent of ${WorkFakes.CHAT_TITLE}",
        from = WorkFakes.AGENT,
    )

    // ---- Sheet states -----------------------------------------------------------------------

    @Test fun changesEmpty() = chat("work_sheet_changes_empty", WorkFake(WorkFakes.emptyWork, emptyList()), WorkTab.Changes)

    @Test fun subagentsEmpty() = chat("work_sheet_subagents_empty", WorkFake(WorkFakes.emptyWork, emptyList()), WorkTab.Subagents)

    @Test fun backgroundEmpty() = chat("work_sheet_background_empty", WorkFake(WorkFakes.emptyWork, emptyList()), WorkTab.Background)

    @Test fun backgroundLog() = chat("work_sheet_background_log", WorkFakes.chatWorking.copy(state = WorkFakes.backgroundSheet), WorkTab.Background) {
        composeRule.onNodeWithText("bun run dev", substring = true).performClick()
        composeRule.onAllNodesWithText("View full log")[0].performClick()
    }

    @Test fun quickChatTabs() = chat(
        "work_sheet_quick_chat",
        WorkFakes.chatWorking.copy(state = WorkFakes.subagentsSheet.copy(changes = ChangesUiState(hidden = true))),
        WorkTab.Subagents,
    )

    // ---- The line alone ---------------------------------------------------------------------

    private fun lines(name: String, dark: Boolean) = capture(name, dark) {
        Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            listOf(
                WorkFakes.chatWorking.state,
                WorkFakes.failedTurn.state,
                WorkFakes.subagentDetail.state,
                WorkFakes.longTurn.state,
                ChatWorkUiState(background = WorkFakes.backgroundSheet.background.take(1), nowMs = WorkFakes.NOW),
                WorkFakes.gitChanges,
                WorkFakes.emptyWork,
            ).forEach { state ->
                CompositionLocalProvider(LocalWorkEnvironment provides state.environment {}) { state.workLine()?.let { WorkLineRow(it, onOpen = {}) } }
            }
        }
    }

    @Test fun lines() = lines("work_line_states", dark = true)

    @Test fun linesLight() = lines("work_line_states_light", dark = false)

    // ---- Tool cards -------------------------------------------------------------------------

    @Test fun toolCardsCollapsed() = rows("work_tool_cards_collapsed", WorkFakes.backgroundSheet) {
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

    @Test fun editDiffExpanded() = rows("work_edit_diff_expanded") {
        val diff = WorkFakes.editCall.content.first() as ToolCallContent.Diff
        EditDiffBlock(diff, onOpenFile = { _, _ -> }, initiallyExpanded = true)
        val created = WorkFakes.createCall.content.first() as ToolCallContent.Diff
        EditDiffBlock(created, running = true, onOpenFile = null, initiallyExpanded = true)
    }

    // ---- Thoughts and subagent groups -------------------------------------------------------

    @Test fun thoughtStreaming() = rows("work_thought_streaming") {
        ThoughtGroup(WorkFakes.thoughtsStreaming, isLiveTail = true)
    }

    @Test fun thoughtSettled() = rows("work_thought_settled") {
        ThoughtGroup(WorkFakes.thoughtsSettled, isLiveTail = false)
        ThoughtGroup(WorkFakes.thoughtsSettled.map { it.copy(id = "t-open") }, isLiveTail = false, initiallyOpen = true)
    }

    @Test fun subagentGroupSettled() = rows("work_subagent_group_settled") {
        val done = WorkFakes.reviewers.mapIndexed { i, call ->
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

    /**
     * Mockup F3: each subagent wears the logo of the agent that runs it, from the chat's logo map
     * in the transcript and from its row state in a list; an unknown agent keeps the Bot.
     */
    @Test fun subagentLogos() {
        val logos = mapOf(WorkFakes.reviewers[0].toolCallId to AgentLogoSpec(templateId = "codex-acp"))
        rows("work_subagent_logos", state = ChatWorkUiState(nowMs = WorkFakes.NOW, subagentLogos = logos)) {
            SubagentGroup(WorkFakes.reviewers, ParentTurn.Active)
            SubagentRow(
                SubagentRowState("logo-gemini", "Audit settings pages", SubagentStatus.Running, detail = "Reading 12 files", elapsedMs = 52_000, agentLogo = AgentLogoSpec(templateId = "gemini")),
                onOpen = {},
            )
            SubagentRow(
                SubagentRowState("logo-none", "Audit marketing pages", SubagentStatus.Done, detail = "Done", elapsedMs = 31_000),
                onOpen = {},
            )
        }
    }
}

/** The transcript part of a fake: stand-in user bubbles, work rows, plain replies. */
@Composable
private fun ColumnScope.FakeTranscript(fake: WorkFake, from: String?) {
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
                item is TimelineItem.Message && item.message.role == MessageRole.User -> UserBubble(agentText(item.message), from)
                item is TimelineItem.Message -> PlainNarration(item.message, true)
                else -> {
                    val parent = (item as? TurnActivityItem)?.let { activityParentTurn(fake.items, it) } ?: ParentTurn.Ended
                    val stopped = fake.stopped && item == fake.items.lastOrNull { it is TurnActivityItem }
                    WorkRow(item, parent, stopped = stopped)
                }
            }
        }
    }
}

@Composable
private fun UserBubble(text: String, from: String?) {
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (from != null) Text("From $from", style = TroupeTheme.typography.row, color = TroupeTheme.colors.mutedForeground)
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
}

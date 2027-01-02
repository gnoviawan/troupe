package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.SwitchMarker
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.OlderHistoryPhase
import dev.usetroupe.android.feature.chat.transcript.Thinking
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.work.TimelineItem
import dev.usetroupe.android.feature.chat.work.TurnActivityItem
import dev.usetroupe.android.feature.chat.work.WorkTranscriptItem
import dev.usetroupe.android.feature.chat.work.agentText
import dev.usetroupe.android.feature.chat.work.turnHeaderLabel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The model onto the transcript's thinking row, Retry and Edit gating, and the new-chat draft. */
class ChatTranscriptMappingTest {
    private val agent = TranscriptAgent("Claude Code", AgentLogoSpec(templateId = "claude-acp"))

    private fun prompt(turn: String, seq: Long, text: String, atMs: Long = 0) =
        TranscriptItem.UserMessage("turn:$turn", seq, TurnId(turn), listOf(ContentBlock.Text(text)), text, atMs = atMs)

    private fun reply(seq: Long, text: String, streaming: Boolean = false) =
        TranscriptItem.AssistantText("agent:$seq", seq, "agent:$seq", text, streaming = streaming)

    private val settled = TranscriptModel(
        chatId = SessionId("c1"),
        title = "Fix the flaky login test",
        items = listOf(
            prompt("t1", 1, "The login test fails one run in five."),
            reply(2, "The test waits for the redirect with a fixed sleep."),
        ),
        completedTurns = setOf(TurnId("t1")),
        hasOlder = false,
    )

    /** The open turn `t2`: its prompt arrived at 5 s and nothing else yet. */
    private val justSent = settled.copy(
        items = settled.items + prompt("t2", 3, "Now fix the signup test too.", atMs = 5_000),
        openTurn = TurnId("t2"),
    ).recomputed()

    private fun map(model: TranscriptModel?, canWrite: Boolean = true, opening: ChatMapping.Opening = ChatMapping.Opening.Open): ChatTranscriptUiState =
        ChatMapping.transcript(model, opening, OlderHistoryPhase.Idle, projectName = "troupe-web", quick = false, agent = agent, canWrite = canWrite, chatTitle = "Fix the flaky login test")

    @Test
    fun theThinkingRowStandsInUntilTheFirstOutputArrives() {
        val waiting = map(justSent)
        assertEquals(Thinking(startedAtMs = 5_000), waiting.thinking)
        assertEquals(agent, waiting.agent)
        assertTrue("the prompt is the last row", waiting.rows.last() is TranscriptRow.User)

        val emptyCaret = map(justSent.copy(items = justSent.items + reply(4, "", streaming = true)))
        assertNotNull("an empty streaming reply is not output", emptyCaret.thinking)
        assertTrue(emptyCaret.rows.last() is TranscriptRow.User)

        val firstWords = map(justSent.copy(items = justSent.items + reply(4, "I'll start with", streaming = true)))
        assertNull(firstWords.thinking)
        // While the turn runs its reply streams inside the turn's live activity, not as a reply row.
        val live = ((firstWords.rows.last() as TranscriptRow.AgentWork).work as WorkTranscriptItem).item as TurnActivityItem
        assertTrue(live.active)
        assertEquals(listOf("I'll start with"), live.items.filterIsInstance<TimelineItem.Message>().map { agentText(it.message) })

        val firstStep = map(
            justSent.copy(
                items = justSent.items + TranscriptItem.ToolCall(key = "tool:r1", seq = 4, toolCallId = "r1", title = "Read signup.spec.ts", kind = ToolKind.Read, status = ToolCallStatus.InProgress),
            ),
        )
        assertNull("a step ends it too", firstStep.thinking)
    }

    @Test
    fun aSettledChatHasNoThinkingRow() {
        assertNull(map(settled).thinking)
    }

    @Test
    fun retryAndEditAreOfferedOnlyOnAWritableIdleChat() {
        val idle = map(settled)
        val lastReply = idle.rows.filterIsInstance<TranscriptRow.Assistant>().single()
        assertTrue(lastReply.retryOffered)
        assertTrue(idle.editEnabled)

        val viewOnly = map(settled, canWrite = false)
        assertFalse(viewOnly.rows.filterIsInstance<TranscriptRow.Assistant>().single().retryOffered)
        assertFalse(viewOnly.editEnabled)

        val running = map(justSent.copy(items = justSent.items + reply(4, "Working on it", streaming = true)))
        assertFalse(running.rows.filterIsInstance<TranscriptRow.Assistant>().any { it.retryOffered })
        assertFalse(running.editEnabled)
    }

    /** A chat opened from Home in the middle of a turn: its text is all from the history, and only the computer says that it works. */
    @Test
    fun aChatTheComputerWorksOnReadsAsWorkingAndOffersNothingOfAFinishedTurn() {
        val opened = settled.copy(items = listOf(prompt("t1", 1, "Add a rate limit.", atMs = 60_000), reply(2, "I will count those by address.")))
        val works = map(TranscriptFold.hostActivity(opened, works = true))
        assertEquals("no reply row, so no Copy and no Retry", 0, works.rows.count { it is TranscriptRow.Assistant })
        assertFalse(works.rows.filterIsInstance<TranscriptRow.User>().single().retryOffered)
        assertFalse(works.editEnabled)
        val turn = works.work()
        assertTrue(turn.active)
        assertEquals("Working for 2m 13s", turnHeaderLabel(turn.active, turn.startedAt, turn.durationMs, nowMs = 193_000))

        val over = map(TranscriptFold.hostActivity(TranscriptFold.hostActivity(opened, works = true), works = false))
        assertTrue(over.rows.filterIsInstance<TranscriptRow.Assistant>().single().retryOffered)
        assertTrue(over.editEnabled)
    }

    @Test
    fun aRunningTurnWhosePromptIsNotLoadedHasNoTime() {
        val opened = settled.copy(items = listOf(reply(80, "Still at it.").copy(atMs = 190_000)))
        val turn = map(TranscriptFold.hostActivity(opened, works = true)).work()
        assertEquals("Working…", turnHeaderLabel(turn.active, turn.startedAt, turn.durationMs, nowMs = 193_000))
    }

    @Test
    fun aTurnThatWaitsForAnAnswerSaysSoAndThinksNothing() {
        val card = PermissionCard(requestId = "p1", sessionId = SessionId("c1"), agentId = AgentId("a1"), title = "rm -rf dist", kind = ToolKind.Execute, options = emptyList(), toolCallId = null)
        val asked = map(justSent.copy(restoredPermissions = listOf(card)))
        assertNull(asked.thinking)
        assertTrue(((asked.rows.last() as TranscriptRow.AgentWork).work as WorkTranscriptItem).waiting)
        assertFalse(((map(justSent.copy(items = justSent.items + reply(4, "On it"))).rows.last() as TranscriptRow.AgentWork).work as WorkTranscriptItem).waiting)
    }

    private fun ChatTranscriptUiState.work() = ((rows.last() as TranscriptRow.AgentWork).work as WorkTranscriptItem).item as TurnActivityItem

    @Test
    fun aTurnThatEndsInAStepTakesTheIconsOfTheLastReply() {
        val step = TranscriptItem.ToolCall(key = "tool:e1", seq = 5, toolCallId = "e1", title = "Edit settings.ts", kind = ToolKind.Edit, status = ToolCallStatus.Completed)
        val running = justSent.copy(items = justSent.items + reply(4, "Settings has a theme switch now.") + step)
        val live = map(running)
        assertNull("a running turn has no icons", (live.rows.last() as TranscriptRow.AgentWork).reply)
        assertTrue(live.rows.filterIsInstance<TranscriptRow.Assistant>().single().lastReply)

        val ended = running.copy(completedTurns = setOf(TurnId("t1"), TurnId("t2")), openTurn = null, runState = settled.runState)
        val rows = map(ended).rows
        assertEquals(live.rows.map { it.key }, rows.map { it.key })
        val reply = (rows.last() as TranscriptRow.AgentWork).reply!!
        assertEquals("Settings has a theme switch now.", reply.turnText)
        assertTrue(reply.retryOffered)
        assertFalse("the older turn's icons go", rows.filterIsInstance<TranscriptRow.Assistant>().single().lastReply)
        assertFalse((map(ended, canWrite = false).rows.last() as TranscriptRow.AgentWork).reply!!.retryOffered)
    }

    @Test
    fun anOlderReplyDoesNotOfferRetryForANewerPrompt() {
        // The newest turn ended without a reply: Retry would re-send its prompt, not the reply's.
        val unanswered = settled.copy(
            items = settled.items + prompt("t2", 3, "And the signup test?"),
            completedTurns = setOf(TurnId("t1"), TurnId("t2")),
        )
        assertFalse(map(unanswered).rows.filterIsInstance<TranscriptRow.Assistant>().any { it.retryOffered })
        // That unanswered prompt offers "Retry from here" itself; the earlier prompt does not.
        assertEquals(listOf(false, true), map(unanswered).rows.filterIsInstance<TranscriptRow.User>().map { it.retryOffered })
    }

    @Test
    fun aPhotoWithNoWordsIsItsOwnRowAndCanBeRetried() {
        val photo = ContentBlock.Image(data = "aGk=", mimeType = "image/jpeg")
        val alone = TranscriptItem.UserMessage("turn:t2", 3, TurnId("t2"), listOf(photo), "")
        val rows = map(settled.copy(items = settled.items + alone, completedTurns = setOf(TurnId("t1"), TurnId("t2")))).rows
        val row = rows.last() as TranscriptRow.User
        assertEquals("", row.text)
        assertTrue(row.attachments.single() is SentAttachment.Image)
        assertTrue(row.retryOffered)
        assertEquals(emptyList<SentAttachment>(), rows.filterIsInstance<TranscriptRow.User>().first().attachments)
    }

    @Test
    fun theErrorScreensNewChatDraftQuotesTheTitleAndLastPrompt() {
        val gone = map(settled.copy(gone = true))
        assertEquals(ChatPhase.SessionGone, gone.phase)
        assertEquals(
            "Pick up from the chat \"Fix the flaky login test\". Its last prompt was:\n\n> The login test fails one run in five.\n\n",
            gone.newChatDraft,
        )

        val failedBeforeAnyModel = map(null, opening = ChatMapping.Opening.Failed("connection closed"))
        assertEquals(ChatPhase.RestoreFailed("connection closed"), failedBeforeAnyModel.phase)
        assertEquals("Pick up from the chat \"Fix the flaky login test\".\n\n", failedBeforeAnyModel.newChatDraft)
        assertNull(ChatMapping.newChatDraft(title = " ", lastPrompt = null))
    }

    @Test
    fun aSwitchedChatReadsOldTurnsThenTheNamedDividerThenTheNewTurns() {
        val marker = SwitchMarker(
            key = "switch-splice:old:switch:seq-3",
            seq = -1,
            fromConfigId = "fake-longrun",
            toConfigId = "fake-second",
            newSessionId = SessionId("c1"),
            summaryText = "# Conversation handoff\n\nUser: The login test fails.",
        )
        val switched = settled.copy(
            items = listOf(
                prompt("old", -3, "The login test fails one run in five.").copy(key = "switch-splice:old:turn:old"),
                reply(-2, "Fixed in the old chat.").copy(key = "switch-splice:old:agent:-2"),
                prompt("t2", 1, "Now the signup test."),
                reply(2, "Done."),
            ),
            switches = listOf(marker),
        )
        val names = mapOf("fake-longrun" to "Fake Longrun", "fake-second" to "Fake Second")
        val rows = ChatMapping.transcript(switched, ChatMapping.Opening.Open, OlderHistoryPhase.Idle, "troupe-web", quick = false, agentNames = names).rows
        assertEquals(
            listOf(TranscriptRow.User::class, TranscriptRow.Assistant::class, TranscriptRow.AgentSwitch::class, TranscriptRow.User::class, TranscriptRow.Assistant::class),
            rows.map { it::class },
        )
        assertEquals(TranscriptRow.AgentSwitch(marker.key, "Fake Longrun", "Fake Second", marker.summaryText), rows[2])
        val unnamed = map(switched).rows.filterIsInstance<TranscriptRow.AgentSwitch>().single()
        assertNull("an agent this computer does not list falls back to the divider's words", unnamed.fromName)
    }

    @Test
    fun aSummaryOnlyHandoffDrawsNoBubbleAndItsThinkingRowFollowsTheDivider() {
        val boundary = TranscriptItem.UserMessage("turn:t2", 3, TurnId("t2"), emptyList(), "", handoffBoundary = true)
        val marker = SwitchMarker("switch-splice:old:switch:seq-9", 2, "fake-longrun", "fake-second", SessionId("c1"), "summary")
        val handingOff = settled.copy(items = settled.items + boundary, switches = listOf(marker), openTurn = TurnId("t2")).recomputed()
        val state = map(handingOff)
        assertTrue(state.rows.none { it is TranscriptRow.User && it.key == "turn:t2" })
        assertNotNull(state.thinking)
        assertTrue("the divider stays on screen while the new agent thinks", state.rows.last() is TranscriptRow.AgentSwitch)
    }

    /** Runs the fold's run-state rule: an open turn is running. */
    private fun TranscriptModel.recomputed(): TranscriptModel =
        copy(runState = if (openTurn != null) dev.usetroupe.android.core.data.domain.RunState.Running else runState)
}

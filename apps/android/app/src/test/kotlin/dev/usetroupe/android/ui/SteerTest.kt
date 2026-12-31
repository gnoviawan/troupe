package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.PromptRoute
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ContextMeter
import dev.usetroupe.android.feature.chat.composer.ReportedCost
import dev.usetroupe.android.feature.chat.transcript.ThinkingStep
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.work.ParentTurn
import dev.usetroupe.android.feature.chat.work.PlanItem
import dev.usetroupe.android.feature.chat.work.StripStatus
import dev.usetroupe.android.feature.chat.work.WorkTranscriptItem
import dev.usetroupe.android.feature.chat.work.WorkingLine
import dev.usetroupe.android.feature.chat.work.workLine
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** A chat with a turn running, from the host's frames: steering, the context meter and the working line. */
@OptIn(ExperimentalCoroutinesApi::class)
class SteerTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val ids = """"agentId":"agent-1","sessionId":"c2""""

    private fun TranscriptModel.then(seq: Long, type: WsEventType, payload: String, atMs: Long = 1_000L * seq) =
        TranscriptFold.apply(this, seq, SessionEvents.decode(type, TroupeJson.parseToJsonElement("{$ids,$payload}")), atMs = atMs)

    private fun TranscriptModel.tool(seq: Long, id: String, kind: String, status: String, more: String = "") =
        then(seq, WsEventType.ToolCall, """"toolCall":{"toolCallId":"$id","title":"$id","kind":"$kind","status":"$status"$more}""")

    /** The prompt, one finished edit and a command that still runs. */
    private fun runningTurn() = TranscriptModel(SessionId("c2"), hasOlder = false)
        .then(1, WsEventType.UserPrompt, """"turnId":"t1","content":[{"type":"text","text":"Fix the login"}]""")
        .tool(2, "edit-1", "edit", "completed", ""","content":[{"type":"diff","path":"/w/a.kt","oldText":"one","newText":"two\nthree"}],"locations":[{"path":"/w/a.kt"}]""")
        .tool(3, "run-1", "execute", "in_progress")

    private fun TranscriptModel.steered(seq: Long, id: String = "s-1") =
        then(seq, WsEventType.UserSteer, """"turnId":"t1","steerId":"$id","content":[{"type":"text","text":"Keep the old API"}]""")

    private inner class Chat(private val scope: TestScope, steerable: Boolean = true) {
        val ws = FakeWorkspace().apply {
            live("c2")
            this.steerable.value = steerable
            transcript("c2", runningTurn())
            promptFlow("c2").value = PromptState(running = true, turnId = TurnId("t1"), route = PromptRoute.Open(AgentId("agent-1")))
        }
        val sessions = FakeSessions(ws)
        val vm = ChatViewModel(sessions, InMemoryLastPlaceStore(), clock = { 9_000L }, compute = main.dispatcher, mediaLoader = mediaOf(sessions))
        val composer get() = vm.composer.value
        val rows get() = vm.transcript.value.rows

        init {
            scope.backgroundScope.launch { vm.composer.collect {} }
            scope.backgroundScope.launch { vm.transcript.collect {} }
            scope.backgroundScope.launch { vm.work.collect {} }
            vm.show("c2")
            scope.runCurrent()
        }

        fun type(text: String) = on(ComposerEvent.DraftChanged(ComposerDraft(text)))

        fun on(event: ComposerEvent) {
            vm.onComposer(event)
            scope.runCurrent()
        }
    }

    @Test
    fun aSteeredDraftShowsAtOnceAndTheHostsEchoIsTheSameRow() = runTest(main.dispatcher) {
        val chat = Chat(this)
        assertTrue(chat.composer.canSteer)
        chat.type("Keep the old API")
        chat.on(ComposerEvent.Steer)

        assertEquals(listOf("Keep the old API" to null), chat.ws.steers)
        assertTrue(chat.composer.draft.isBlank)
        val sent = chat.rows.last() as TranscriptRow.User
        assertEquals("Keep the old API", sent.text)
        assertTrue(sent.pending)
        assertTrue("the turn goes on", chat.ws.stops.isEmpty() && chat.ws.submitted.isEmpty())

        val steer = chat.ws.promptFlow("c2").value.steering.single().prompt.id
        chat.ws.transcriptOf("c2").update { it.steered(4, steer) }
        runCurrent()
        assertEquals(sent.copy(pending = false), chat.rows.single { it.key == sent.key })
    }

    @Test
    fun sendNowSteersAWaitingMessage() = runTest(main.dispatcher) {
        val chat = Chat(this)
        chat.ws.promptFlow("c2").update { it.copy(queued = listOf(QueuedPrompt("q1", "first", 1), QueuedPrompt("q2", "second", 2))) }
        runCurrent()
        chat.on(ComposerEvent.SendQueuedNow("q2"))

        assertEquals(listOf("second" to null), chat.ws.steers)
        assertEquals(listOf("first"), chat.composer.queue.map { it.summary })
        assertTrue(chat.ws.stops.isEmpty())
    }

    @Test
    fun steerIsOfferedOnlyWhenItWorks() = runTest(main.dispatcher) {
        assertFalse("the agent cannot be steered", Chat(this, steerable = false).composer.canSteer)

        val chat = Chat(this)
        chat.ws.switchFlow("c2").value = SwitchState.Armed(SwitchTarget("codex", "Codex"))
        runCurrent()
        assertFalse("the next message goes to another agent", chat.composer.canSteer)
        chat.ws.switchFlow("c2").value = SwitchState.Idle
        chat.sessions.setLink(LinkState.Connected(write = false))
        runCurrent()
        assertFalse("this phone may not write", chat.composer.canSteer)
        chat.sessions.setLink(LinkState.Connected(write = true))
        chat.ws.promptFlow("c2").value = PromptState()
        chat.ws.transcriptOf("c2").update { it.then(9, WsEventType.PromptComplete, """"turnId":"t1","stopReason":"end_turn"""") }
        runCurrent()
        assertFalse("nothing runs", chat.composer.canSteer)
    }

    @Test
    fun aSteerThatComesTooLateIsANormalMessage() = runTest(main.dispatcher) {
        val chat = Chat(this)
        chat.type("Keep the old API")
        // The turn ended in the domain, and the screen has not drawn that yet.
        chat.ws.promptFlow("c2").value = PromptState()
        chat.on(ComposerEvent.Steer)

        assertTrue(chat.ws.steers.isEmpty())
        assertEquals(listOf("Keep the old API"), chat.ws.submitted.map { it.third })
    }

    @Test
    fun retryAfterASteeredTurnSendsItsPrompt() = runTest(main.dispatcher) {
        val chat = Chat(this)
        chat.ws.promptFlow("c2").value = PromptState()
        chat.ws.transcriptOf("c2").update {
            it.steered(4).then(5, WsEventType.PromptComplete, """"turnId":"t1","stopReason":"end_turn"""")
        }
        runCurrent()
        assertEquals(listOf("Fix the login"), chat.rows.filterIsInstance<TranscriptRow.User>().filter { it.retryOffered }.map { it.text })

        chat.on(ComposerEvent.RetryTurn)
        assertEquals(listOf("Fix the login"), chat.ws.submitted.map { it.third })
    }

    @Test
    fun aSteerBeforeTheFirstAnswerLeavesTheAgentThinking() = runTest(main.dispatcher) {
        val chat = Chat(this)
        chat.ws.transcriptOf("c2").value = TranscriptModel(SessionId("c2"), hasOlder = false)
            .then(1, WsEventType.UserPrompt, """"turnId":"t1","content":[{"type":"text","text":"Fix the login"}]""")
            .steered(2)
        runCurrent()
        assertEquals(listOf("Fix the login", "Keep the old API"), chat.rows.map { (it as TranscriptRow.User).text })
        assertEquals(ThinkingStep.Replying, chat.vm.transcript.value.thinking?.step)
    }

    @Test
    fun theStripCountsFromThePromptAndNotFromTheSteer() = runTest(main.dispatcher) {
        val chat = Chat(this)
        chat.ws.transcriptOf("c2").value = TranscriptModel(SessionId("c2"), hasOlder = false)
            .then(1, WsEventType.UserPrompt, """"turnId":"t1","content":[{"type":"text","text":"Fix the login"}]""")
            .then(2, WsEventType.MessageChunk, """"role":"agent","messageId":"m1","content":{"type":"text","text":"On it."}""")
            .steered(5)
            .then(6, WsEventType.MessageChunk, """"role":"agent","messageId":"m1","content":{"type":"text","text":"Keeping it."}""")
        runCurrent()
        assertEquals(StripStatus.Working("Working", sinceMs = 1_000), chat.vm.work.value.status)
    }

    @Test
    fun theWorkBeforeASteerStillBelongsToTheRunningTurn() {
        val rows = WorkMapping.rows(runningTurn().steered(4))
        val parts = rows.filterIsInstance<TranscriptRow.AgentWork>().map { (it.work as WorkTranscriptItem).parentTurn }
        assertEquals(listOf(ParentTurn.Active, ParentTurn.Active), parts)
    }

    @Test
    fun theWorkingLineSaysWhatRunsAndSinceWhen() = runTest(main.dispatcher) {
        val chat = Chat(this)
        val line = WorkingLine(text = "Running command", sinceMs = 1_000)
        assertEquals(line, chat.vm.work.value.working)
        assertEquals(8_000L, chat.vm.work.value.working?.elapsedMs(chat.vm.work.value.nowMs))

        // A steer changes neither what runs nor since when.
        chat.ws.transcriptOf("c2").update { it.steered(4) }
        runCurrent()
        assertEquals(line, chat.vm.work.value.working)

        chat.ws.transcriptOf("c2").update {
            it.then(
                5,
                WsEventType.PlanUpdate,
                """"plan":{"entries":[{"content":"Read","priority":"high","status":"completed"},{"content":"Fix","priority":"high","status":"in_progress"},{"content":"Test","priority":"low","status":"pending"}]}""",
            )
        }
        runCurrent()
        assertEquals("Step 2 of 3", chat.vm.work.value.working?.text)
        assertEquals(3, chat.vm.work.value.plan.size)

        chat.ws.transcriptOf("c2").update {
            it.then(6, WsEventType.PromptComplete, """"turnId":"t1","stopReason":"end_turn"""")
        }
        runCurrent()
        assertNull(chat.vm.work.value.working)
        assertEquals("a plan left half done runs no more", emptyList<PlanItem>(), chat.vm.work.value.plan)
    }

    @Test
    fun theNextTurnStartsItsOwnLine() {
        val model = runningTurn()
            .then(4, WsEventType.PlanUpdate, """"plan":{"entries":[{"content":"Fix","priority":"high","status":"in_progress"}]}""")
            .then(5, WsEventType.PromptComplete, """"turnId":"t1","stopReason":"end_turn"""")
            .then(6, WsEventType.UserPrompt, """"turnId":"t2","content":[{"type":"text","text":"And the tests"}]""")
        val work = WorkMapping.work(model, chat = null, agentLive = true, canControl = true, nowMs = 9_000)
        assertEquals("an old plan says nothing about this turn", WorkingLine("Working", sinceMs = 6_000), work.working)
        assertEquals("the files are those of the chat, as in the Work sheet", listOf(1, 1), listOf(work.workLine()?.files, work.changes.files.size))
        assertEquals(emptyList<PlanItem>(), work.plan)
    }

    @Test
    fun theMeterShowsTheAgentsLastReportAndCompactsWithItsCommand() = runTest(main.dispatcher) {
        val chat = Chat(this)
        assertNull(chat.composer.context)
        chat.ws.transcriptOf("c2").update {
            it.then(4, WsEventType.UsageUpdate, """"used":164000,"size":200000,"cost":{"amount":1.25,"currency":"USD"}""")
        }
        runCurrent()
        val meter = ContextMeter(used = 164_000, size = 200_000, cost = ReportedCost(1.25, "USD"), canCompact = false)
        assertEquals(meter, chat.composer.context)
        assertEquals(82, meter.percent)
        assertEquals(36_000L, meter.left)
        assertTrue(meter.warning)

        chat.ws.transcriptOf("c2").update {
            it.then(5, WsEventType.CommandsUpdate, """"availableCommands":[{"name":"compact","description":"Shorten the chat"}]""")
                .then(6, WsEventType.PromptComplete, """"turnId":"t1","stopReason":"end_turn"""")
        }
        chat.ws.promptFlow("c2").value = PromptState()
        runCurrent()
        assertEquals(true, chat.composer.context?.canCompact)
        assertEquals(listOf("compact"), chat.composer.assist.commands.map { it.name })

        chat.ws.switchFlow("c2").value = SwitchState.Armed(SwitchTarget("codex", "Codex"))
        runCurrent()
        assertNull("the next message goes to an agent with a window of its own", chat.composer.context)
        assertEquals("and with its own commands", emptyList<String>(), chat.composer.assist.commands.map { it.name })
        chat.ws.switchFlow("c2").value = SwitchState.Idle
        runCurrent()
        assertEquals(true, chat.composer.context?.canCompact)

        chat.type("half a thought")
        chat.on(ComposerEvent.Compact)
        assertEquals(listOf("/compact"), chat.ws.submitted.map { it.third })
        assertEquals("what is being typed stays", "half a thought", chat.composer.draft.text)
    }
}

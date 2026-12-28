package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.data.domain.QuestionResult
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.StopResult
import dev.usetroupe.android.core.data.domain.TranscriptError
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.QuestionOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.feature.chat.composer.ChangesRequest
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.DecisionTool
import dev.usetroupe.android.feature.chat.composer.QuestionEvent
import dev.usetroupe.android.feature.chat.composer.SendMode
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard
import dev.usetroupe.android.feature.chat.composer.decisionLayout
import dev.usetroupe.android.feature.hosts.ChangesRefusal
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** U04: the decision card, the queue, Stop while typing and the view-only gate, through [ChatViewModel]. */
@OptIn(ExperimentalCoroutinesApi::class)
class DecisionsComposerViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private fun card(vararg options: Pair<String, String>) = PermissionCard(
        requestId = "req-1",
        sessionId = SessionId("c1"),
        agentId = AgentId("agent-1"),
        title = "npm test -- auth",
        kind = ToolKind.Execute,
        toolCallId = "tool-1",
        options = options.map { (kind, name) -> PermissionOption(optionId = kind.replace('_', '-'), name = name, kind = PermissionOptionKind(kind)) },
    )

    private fun FakeWorkspace.waiting(card: PermissionCard) {
        val model = transcriptOf("c1").value
        transcript("c1", model.copy(items = model.items + TranscriptItem.Permission(key = "perm:${card.requestId}", seq = 99, card = card)))
    }

    private fun TestScope.open(ws: FakeWorkspace, link: LinkState = LinkState.Connected(write = true)): ChatViewModel =
        open(FakeSessions(ws, link))

    private fun TestScope.open(sessions: FakeSessions): ChatViewModel {
        val vm = ChatViewModel(sessions, InMemoryLastPlaceStore(), compute = main.dispatcher)
        backgroundScope.launch { vm.composer.collect {} }
        backgroundScope.launch { vm.status.collect {} }
        vm.show("c1")
        runCurrent()
        return vm
    }

    @Test
    fun aWaitingPermissionRanksAllowOnceFirstAndTheHeaderWaitsForYou() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        // The fake agent's order (`fake-longrun-agent.ts`): reject, always, once.
        ws.waiting(card("reject_once" to "Reject", "allow_always" to "Always allow", "allow_once" to "Allow once"))
        val vm = open(ws)

        val request = checkNotNull(vm.composer.value.permission)
        assertEquals(DecisionTool.Command, request.tool)
        val layout = decisionLayout(request.options)
        assertEquals("allow-once", layout.primary?.optionId)
        assertEquals("reject-once", layout.reject.optionId)
        assertEquals("allow-always", layout.always?.optionId)
        assertTrue(layout.quiet.isEmpty())
        assertEquals(ChatHeaderStatus.NeedsYou, vm.status.value)

        vm.onComposer(ComposerEvent.RespondPermission("req-1", layout.primary!!.optionId))
        runCurrent()
        assertEquals(listOf("req-1" to "allow-once"), ws.answers)
    }

    @Test
    fun alwaysAllowAsksFirstAndOnlyTheConfirmAnswers() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        ws.waiting(card("allow_once" to "Allow once", "allow_always" to "Always allow", "reject_once" to "Reject"))
        val vm = open(ws)

        vm.onComposer(ComposerEvent.AskAlways("req-1", "allow-always", "Always allow", "npm test -- auth"))
        runCurrent()
        assertNotNull(vm.composer.value.sheet)
        assertTrue(ws.answers.isEmpty())

        vm.onComposer(ComposerEvent.RespondPermission("req-1", "allow-always"))
        runCurrent()
        assertNull(vm.composer.value.sheet)
        assertEquals(listOf("req-1" to "allow-always"), ws.answers)
    }

    @Test
    fun typingDuringATurnQueuesAndStopStaysBesideIt() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = open(ws)
        val prompt = ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>
        prompt.value = PromptState(running = true)
        runCurrent()
        assertEquals(SendMode.Stop, vm.composer.value.sendMode)

        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Also run the linter")))
        runCurrent()
        assertEquals(SendMode.Queue, vm.composer.value.sendMode)
        assertEquals("Queue a message", vm.composer.value.placeholder)

        // Stop while typing: the turn stops and the draft survives.
        vm.onComposer(ComposerEvent.Stop)
        runCurrent()
        assertEquals(listOf("c1"), ws.stops)
        assertEquals("Also run the linter", vm.composer.value.draft.text)

        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals("Also run the linter", ws.submitted.single().third)
        assertTrue(vm.composer.value.draft.isBlank)
    }

    private fun FakeWorkspace.busy(id: String, busy: Boolean) {
        chats.value = chats.value.map { if (it.id.value == id) it.copy(busy = busy) else it }
    }

    @Test
    fun aTurnThatDidNotStopSaysWhyUntilItEnds() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = open(ws)
        val prompt = ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>
        prompt.value = PromptState(running = true, turnId = TurnId("t2"))
        ws.stopResult = StopResult.Failed(null, "The computer did not answer.")

        vm.onComposer(ComposerEvent.Stop)
        runCurrent()

        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals("The agent was not stopped." to "The computer did not answer.", notice.title to notice.message)
        // Retry would send the draft or the last message again.
        assertFalse(notice.canRetry)

        prompt.value = PromptState(running = true, turnId = TurnId("t3"))
        runCurrent()
        assertNull("the queue's next message started a turn of its own", vm.composer.value.notice)

        prompt.value = PromptState()
        ws.busy("c1", false)
        runCurrent()
        ws.busy("c1", true)
        runCurrent()
        assertNull("nobody tried to stop the turn the computer started", vm.composer.value.notice)
    }

    @Test
    fun aStopOfATurnFromTheComputerSaysWhyItFailedUntilItIsPutAwayOrWorks() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = open(ws)
        fun title() = (vm.composer.value.notice as? ComposerNotice.TurnError)?.title
        ws.stopResult = StopResult.Failed(null, null)

        vm.onComposer(ComposerEvent.Stop)
        runCurrent()
        assertEquals("The agent was not stopped.", title())
        vm.onComposer(ComposerEvent.DismissError)
        runCurrent()
        assertNull(title())

        vm.onComposer(ComposerEvent.Stop)
        runCurrent()
        vm.show("c2")
        runCurrent()
        assertNull("another chat", title())
        vm.show("c1")
        runCurrent()
        assertEquals("The agent was not stopped.", title())

        ws.stopResult = StopResult.Stopped
        vm.onComposer(ComposerEvent.Stop)
        runCurrent()
        assertNull(title())
    }

    @Test
    fun aTurnThatFailsAfterAStopThatFailedIsSentAgain() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = open(ws)
        ws.stopResult = StopResult.Failed(null, "The computer did not answer.")
        vm.onComposer(ComposerEvent.Stop)
        runCurrent()

        ws.transcriptOf("c1").update { it.copy(runState = RunState.Failed, lastError = TranscriptError("The agent ended.")) }
        ws.busy("c1", false)
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Half a")))
        runCurrent()
        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals("The agent ended." to true, notice.message to notice.canRetry)

        vm.onComposer(ComposerEvent.RetryTurn)
        runCurrent()
        assertEquals("The login test fails one run in five. Can you find out why?", ws.submitted.single().third)
        assertEquals("Half a", vm.composer.value.draft.text)
    }

    @Test
    fun theQueueRemovesAndEditsBackIntoTheDraft() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val vm = open(ws)
        val prompt = ws.prompt(SessionId("c1")) as MutableStateFlow<PromptState>
        prompt.value = PromptState(running = true, queued = listOf(QueuedPrompt("q1", "first", 1), QueuedPrompt("q2", "second", 2)))
        runCurrent()
        assertEquals(listOf("q1", "q2"), vm.composer.value.queue.map { it.id })

        vm.onComposer(ComposerEvent.RemoveQueued("q1"))
        runCurrent()
        assertEquals(listOf("q2"), vm.composer.value.queue.map { it.id })

        vm.onComposer(ComposerEvent.EditQueued("q2"))
        runCurrent()
        assertTrue(vm.composer.value.queue.isEmpty())
        assertEquals("second", vm.composer.value.draft.text)
    }

    @Test
    fun aViewOnlyPhoneGetsTheAskCardAndNoDecisions() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        ws.waiting(card("allow_once" to "Allow once", "reject_once" to "Reject"))
        val vm = open(ws, LinkState.Connected(write = false))

        val composer = vm.composer.value
        assertNotNull(composer.viewOnly)
        assertEquals(SendMode.SendDisabled, composer.sendMode)
        // A viewer cannot answer, so the header does not ask it to.
        assertNull(vm.status.value)
    }

    @Test
    fun aQuestionKeepsItsPickAndSendsItOnce() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val question = QuestionCard(
            questionId = "q-1",
            sessionId = SessionId("c1"),
            agentId = AgentId("agent-1"),
            question = "Which test suite should run?",
            options = listOf(QuestionOption("unit", "Unit tests", "Fast, no network"), QuestionOption("e2e", "End-to-end tests")),
        )
        ws.transcript("c1", ws.transcriptOf("c1").value.copy(pendingQuestions = listOf(question)))
        val vm = open(ws)
        assertEquals("q-1", vm.composer.value.question?.requestId)
        assertEquals(ChatHeaderStatus.NeedsYou, vm.status.value)

        assertEquals("one tap answers", setOf("unit"), vm.composer.value.question?.steps?.single()?.selected)
        assertTrue("and nothing went out on its own", ws.questionAnswers.isEmpty())

        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("e2e")))
        runCurrent()
        // The pick survives the next rebuild from the wire.
        assertEquals(setOf("e2e"), vm.composer.value.question?.steps?.single()?.selected)

        vm.onComposer(ComposerEvent.Question(QuestionEvent.Submit))
        runCurrent()
        assertEquals(listOf("q-1" to listOf("e2e")), ws.questionAnswers)
        assertTrue(vm.composer.value.question?.submitting == true)
    }

    @Test
    fun anAnswerThatFailsLateLeavesThePicksOfTheNextQuestion() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        fun question(id: String) = QuestionCard(id, SessionId("c1"), AgentId("agent-1"), "Which one, $id?", listOf(QuestionOption("a", "A"), QuestionOption("b", "B")))
        ws.transcript("c1", ws.transcriptOf("c1").value.copy(pendingQuestions = listOf(question("q-1"))))
        val vm = open(ws)
        val late = CompletableDeferred<Unit>()
        ws.replies = late
        ws.questionResult = QuestionResult.Failed("internal", "It broke")
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Submit))
        runCurrent()

        ws.transcript("c1", ws.transcriptOf("c1").value.copy(pendingQuestions = listOf(question("q-2"))))
        runCurrent()
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("b")))
        runCurrent()
        late.complete(Unit)
        runCurrent()
        assertEquals("q-2", vm.composer.value.question?.requestId)
        assertEquals(setOf("b"), vm.composer.value.question?.steps?.single()?.selected)
        assertEquals(false, vm.composer.value.question?.submitting)
    }

    @Test
    fun skippingTheOnlyQuestionCancelsIt() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val question = QuestionCard("q-2", SessionId("c1"), AgentId("agent-1"), "Ship it?", listOf(QuestionOption("yes", "Yes")))
        ws.transcript("c1", ws.transcriptOf("c1").value.copy(pendingQuestions = listOf(question)))
        val vm = open(ws)

        vm.onComposer(ComposerEvent.Question(QuestionEvent.Cancel))
        runCurrent()
        assertEquals(listOf<Pair<String, List<String>?>>("q-2" to null), ws.questionAnswers)
    }

    @Test
    fun aViewOnlyPhoneAsksOnceAndShowsTheCode() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        val sessions = FakeSessions(ws, LinkState.Connected(write = false))
        sessions.setDeviceChanges(DeviceChangesBannerUi(status = ChangesRequestStatus.Available, hostName = "Studio"))
        val vm = open(sessions)
        assertEquals(ViewOnlyCard("Studio", ChangesRequest.Available), vm.composer.value.viewOnly)

        vm.onComposer(ComposerEvent.AskToMakeChanges)
        runCurrent()
        assertEquals(listOf(ws.hostId), sessions.asks)

        sessions.setDeviceChanges(DeviceChangesBannerUi(status = ChangesRequestStatus.Requested, code = "482913", hostName = "Studio"))
        runCurrent()
        assertEquals(ChangesRequest.Requested("482913"), vm.composer.value.viewOnly?.request)

        sessions.setDeviceChanges(DeviceChangesBannerUi(status = ChangesRequestStatus.Refused, hostName = "Studio", refusal = ChangesRefusal.HostViewOnly))
        runCurrent()
        val refused = vm.composer.value.viewOnly?.request as ChangesRequest.Refused
        assertFalse(refused.canAskAgain)
    }
}

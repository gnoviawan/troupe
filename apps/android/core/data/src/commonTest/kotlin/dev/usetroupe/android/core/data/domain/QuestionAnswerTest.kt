package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AnswerQuestionPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * Answering an agent question through the host domain: the `answer_question` frame it sends, and
 * the question leaving the open transcript once the host takes the answer or no longer holds it.
 * The host's pending lists from a resubscribe and a snapshot replace what the replay left.
 */
class QuestionAnswerTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)

    private class Opened(val link: FakeHostLink, val domain: HostDomain, val model: StateFlow<TranscriptModel>)

    private suspend fun TestScope.openWithQuestion(): Opened {
        val link = FakeHostLink()
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        val model = domain.transcript.open(chat)
        runCurrent()
        link.stream(chat.value).event(31, question(QUESTION_ID))
        runCurrent()
        assertEquals(listOf(QUESTION_ID), model.value.pendingQuestions.map { it.questionId })
        return Opened(link, domain, model)
    }

    private fun sent(link: FakeHostLink): FakeHostLink.Call = link.callsOf(WsRequestType.AnswerQuestion).single()

    @Test
    fun `an answer sends the picked values once and takes the question down`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithQuestion()
        opened.link.respond(WsRequestType.AnswerQuestion, Empty)

        val result = opened.domain.actions.answerQuestion(QUESTION_ID, agent, listOf("unit"))
        runCurrent()

        assertEquals(QuestionResult.Answered, result)
        val call = sent(opened.link)
        assertEquals(AnswerQuestionPayload(agent, QUESTION_ID, listOf("unit")), call.payload)
        assertNotNull(call.commandId, "answer_question is ledgered")
        assertTrue(opened.model.value.pendingQuestions.isEmpty())
        assertEquals(RunState.Idle, opened.model.value.runState)
    }

    @Test
    fun `a cancel omits the values and an empty pick is a cancel`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.AnswerQuestion, Empty)
        val domain = HostDomain(link, backgroundScope, "host-fixture")

        assertEquals(QuestionResult.Answered, domain.actions.answerQuestion("q-1", agent, null))
        assertEquals(QuestionResult.Answered, domain.actions.answerQuestion("q-2", null, emptyList()))

        val payloads = link.callsOf(WsRequestType.AnswerQuestion).map { it.payload as AnswerQuestionPayload }
        assertEquals(listOf<List<String>?>(null, null), payloads.map { it.values })
        assertNull(payloads[1].agentId)
    }

    @Test
    fun `a question the host no longer holds goes away without an error`() = runTest(UnconfinedTestDispatcher()) {
        for (code in listOf("already_resolved", "stale", "duplicate")) {
            val opened = openWithQuestion()
            opened.link.refuse(WsRequestType.AnswerQuestion, code)

            assertEquals(QuestionResult.AlreadyResolved, opened.domain.actions.answerQuestion(QUESTION_ID, agent, listOf("e2e")), code)
            runCurrent()

            assertTrue(opened.model.value.pendingQuestions.isEmpty(), "$code takes the question down")
        }
    }

    @Test
    fun `a refused or unsent answer keeps the question to try again`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithQuestion()
        opened.link.refuse(WsRequestType.AnswerQuestion, "permission_denied", "a value is not among the original question options")

        val refused = opened.domain.actions.answerQuestion(QUESTION_ID, agent, listOf("integration"))
        assertEquals(QuestionResult.Failed("permission_denied", "a value is not among the original question options"), refused)

        opened.link.failWith(WsRequestType.AnswerQuestion, RequestFailure.Closed)
        val unsent = opened.domain.actions.answerQuestion(QUESTION_ID, agent, listOf("unit"))
        assertTrue(unsent is QuestionResult.Failed)
        runCurrent()

        assertEquals(listOf(QUESTION_ID), opened.model.value.pendingQuestions.map { it.questionId })
    }

    @Test
    fun `a resubscribe's pending list drops a question answered on another device`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithQuestion()

        opened.link.stream(chat.value).push(SessionUpdate.PendingQuestions(emptyList(), headSeq = 31))
        runCurrent()

        assertTrue(opened.model.value.pendingQuestions.isEmpty())
    }

    @Test
    fun `a snapshot's pending list is the questions after a reset`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithQuestion()
        val snapshot = Fixtures.snapshot(
            """{"id":"req-41","ok":true,"payload":{"sessionId":"${Fixtures.CHAT}","watermark":40,"headSeq":40,"logEpoch":"e2","events":[],""" +
                """"pendingPermissions":[],"pendingQuestions":[${questionPayload("q-after-reset")}],"pendingElicitations":[],"pendingMcpInstalls":[]}}""",
        )

        opened.link.stream(chat.value).push(SessionUpdate.Reset(snapshot, emptyList()))
        runCurrent()

        assertEquals(listOf("q-after-reset"), opened.model.value.pendingQuestions.map { it.questionId })
        assertEquals(RunState.NeedsInput, opened.model.value.runState)
    }

    private fun question(id: String): SessionEvent =
        Fixtures.typed(WsEventType.QuestionRequest, questionPayload(id)).also { assertTrue(it is SessionEvent.QuestionRequested) }

    private companion object {
        const val QUESTION_ID = "q-fcb73ba4-6296-4998-b80e-4691d48d5994"

        /** `ws-event.json` `question_request` payload. */
        fun questionPayload(id: String) =
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","questionId":"$id","question":"Which test suite should run?",""" +
                """"options":[{"value":"unit","label":"Unit tests","description":"Fast, no network"},{"value":"e2e","label":"End-to-end tests"}]}"""
    }
}

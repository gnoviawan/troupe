package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.QuestionOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionSnapshot
import dev.usetroupe.android.core.model.WsEventType
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * Agent questions in the transcript: a `question_request` adds one, and it leaves when its agent
 * withdraws it, when that agent's turn ends, or when the host's pending list no longer holds it.
 */
class QuestionFoldTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)

    private fun empty() = TranscriptModel(chatId = chat)

    private fun fold(vararg frames: String): TranscriptModel = TranscriptFold.applyAll(empty(), frames.map(Fixtures::at))

    private fun ids(model: TranscriptModel) = model.pendingQuestions.map { it.questionId }

    @Test
    fun `a question request waits for an answer with its options`() {
        val model = fold(Fixtures.USER_PROMPT, QUESTION_REQUEST)

        val card = model.pendingQuestions.single()
        assertEquals(QUESTION_ID, card.questionId)
        assertEquals(AgentId(Fixtures.AGENT), card.agentId)
        assertEquals("Which test suite should run?", card.question)
        assertEquals(
            listOf(QuestionOption("unit", "Unit tests", "Fast, no network"), QuestionOption("e2e", "End-to-end tests")),
            card.options,
        )
        assertEquals(false, card.allowFreeText)
        assertEquals(false, card.multiSelect)
        assertEquals(31L, card.seq)
    }

    @Test
    fun `a replayed question stays one question`() {
        assertEquals(listOf(QUESTION_ID), ids(fold(QUESTION_REQUEST, QUESTION_REQUEST)))
    }

    @Test
    fun `a withdrawn question leaves`() {
        val model = fold(Fixtures.USER_PROMPT, QUESTION_REQUEST, QUESTION_CANCELLED, Fixtures.PROMPT_COMPLETE)
        assertTrue(model.pendingQuestions.isEmpty())
        assertEquals(RunState.Idle, model.runState)
    }

    @Test
    fun `a turn end drops only the questions of the agent whose turn it was`() {
        val model = fold(Fixtures.USER_PROMPT, QUESTION_REQUEST, OTHER_AGENT_QUESTION, Fixtures.PROMPT_COMPLETE)
        assertEquals(listOf("q-subagent"), ids(model))
        assertEquals(RunState.NeedsInput, model.runState, "the subagent's question still waits after the turn ends")
    }

    @Test
    fun `the pending list drops a question answered elsewhere and keeps one asked after it`() {
        val folded = fold(QUESTION_REQUEST, OTHER_AGENT_QUESTION, LATE_QUESTION)

        // The host's list as of seq 33 holds only the subagent's question: the first was answered on another device.
        val restored = TranscriptFold.restoreQuestions(folded, listOf(question("q-subagent", agent = "agent-sub")), throughSeq = 33)

        assertEquals(listOf("q-subagent", "q-late"), ids(restored))
        assertEquals(RunState.NeedsInput, restored.runState)
    }

    @Test
    fun `the pending list brings back a question the replay did not carry`() {
        val restored = TranscriptFold.restoreQuestions(empty(), listOf(question(QUESTION_ID)), throughSeq = 31)
        assertEquals(listOf(QUESTION_ID), ids(restored))
        assertEquals(RunState.NeedsInput, restored.runState)
    }

    @Test
    fun `an empty pending list clears the questions it covers`() {
        val restored = TranscriptFold.restoreQuestions(fold(QUESTION_REQUEST), emptyList(), throughSeq = 31)
        assertTrue(restored.pendingQuestions.isEmpty())
        assertEquals(RunState.Idle, restored.runState)
    }

    @Test
    fun `settling a question takes it off the model`() {
        val settled = TranscriptFold.settleQuestion(fold(QUESTION_REQUEST, OTHER_AGENT_QUESTION), QUESTION_ID)
        assertEquals(listOf("q-subagent"), ids(settled))
    }

    @Test
    fun `an ask_user question with free text and several picks keeps both flags`() {
        val asked = Fixtures.typed(
            WsEventType.QuestionRequest,
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","questionId":"q-ask","question":"Which areas?",""" +
                """"options":[{"value":"login","label":"Login"},{"value":"logout","label":"Logout"}],"allowFreeText":true,"multiSelect":true}""",
        )
        val card = TranscriptFold.apply(empty(), 40, asked).pendingQuestions.single()
        assertEquals(true, card.allowFreeText)
        assertEquals(true, card.multiSelect)
    }

    @Test
    fun `a snapshot reply's list is the questions after a reset`() {
        val snapshot: SessionSnapshot = Fixtures.snapshot(
            """{"id":"req-41","ok":true,"payload":{"sessionId":"${Fixtures.CHAT}","watermark":31,"headSeq":31,"logEpoch":"e1","events":[$QUESTION_REQUEST],""" +
                """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[]}}""",
        )
        val rebuilt = TranscriptFold.fromSnapshot(empty(), snapshot.logEpoch, snapshot.watermark, snapshot.events.map { it.seq to it.decode() })
        assertEquals(listOf(QUESTION_ID), ids(rebuilt), "the replayed request alone would bring the question back")

        val restored = TranscriptFold.restoreQuestions(rebuilt, snapshot.pendingQuestions.orEmpty(), snapshot.headSeq)
        assertTrue(restored.pendingQuestions.isEmpty())
    }

    private fun question(id: String, agent: String = Fixtures.AGENT): SessionEvent.QuestionRequested =
        Fixtures.typed(WsEventType.QuestionRequest, questionPayload(id, agent)) as SessionEvent.QuestionRequested

    private companion object {
        const val QUESTION_ID = "q-fcb73ba4-6296-4998-b80e-4691d48d5994"

        fun questionPayload(id: String, agent: String = Fixtures.AGENT) =
            """{"agentId":"$agent","sessionId":"${Fixtures.CHAT}","questionId":"$id","question":"Which test suite should run?",""" +
                """"options":[{"value":"unit","label":"Unit tests","description":"Fast, no network"},{"value":"e2e","label":"End-to-end tests"}]}"""

        /** `ws-event.json` `question_request`, seq 31 (the fake agent's `[ASK:question]`). */
        val QUESTION_REQUEST = """{"sid":"${Fixtures.CHAT}","seq":31,"type":"question_request","payload":${questionPayload(QUESTION_ID)}}"""

        /** The same shape raised by a subagent under the chat. */
        val OTHER_AGENT_QUESTION =
            """{"sid":"${Fixtures.CHAT}","seq":32,"type":"question_request","payload":${questionPayload("q-subagent", "agent-sub")}}"""

        /** A question raised after the pending list was taken. */
        val LATE_QUESTION = """{"sid":"${Fixtures.CHAT}","seq":34,"type":"question_request","payload":${questionPayload("q-late")}}"""

        /** `handwritten.json` `question_cancelled`, with this chat's ids. */
        val QUESTION_CANCELLED =
            """{"sid":"${Fixtures.CHAT}","seq":32,"type":"question_cancelled","payload":{"agentId":"${Fixtures.AGENT}",""" +
                """"sessionId":"${Fixtures.CHAT}","questionId":"$QUESTION_ID"}}"""
    }
}

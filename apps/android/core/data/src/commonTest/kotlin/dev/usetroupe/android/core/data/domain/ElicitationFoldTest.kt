package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ElicitationOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsEventType
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * MCP elicitations in the transcript: an `elicitation_request` adds one, and it leaves when that
 * agent's turn ends, when this device's answer lands, or when the host's pending list no longer
 * holds it.
 */
class ElicitationFoldTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)

    private fun empty() = TranscriptModel(chatId = chat)

    private fun fold(vararg frames: String): TranscriptModel = TranscriptFold.applyAll(empty(), frames.map(Fixtures::at))

    private fun ids(model: TranscriptModel) = model.pendingElicitations.map { it.requestId }

    @Test
    fun `a form request waits for an answer with its typed fields`() {
        val model = fold(Fixtures.USER_PROMPT, ELICITATION_REQUEST)

        val card = model.pendingElicitations.single()
        assertEquals(REQUEST_ID, card.requestId)
        assertEquals(AgentId(Fixtures.AGENT), card.agentId)
        assertEquals(chat, card.sessionId)
        assertEquals("Name the branch to test", card.message)
        assertEquals(48L, card.seq)
        assertEquals(
            ElicitationAsk.Form(
                fields = listOf(
                    FormField("branch", FormFieldKind.Text, required = true),
                    FormField(
                        "env",
                        FormFieldKind.Choice,
                        required = false,
                        options = listOf(ElicitationOption("staging", "staging"), ElicitationOption("production", "production")),
                    ),
                    FormField("verbose", FormFieldKind.Bool, required = false),
                ),
                allowOther = false,
            ),
            card.ask,
        )
        assertEquals(RunState.Running, model.runState, "the open turn outranks the waiting form")
    }

    @Test
    fun `a url request is a link to open`() {
        val asked = elicitation(
            "elicit-url",
            """"mode":"url","message":"Sign in to continue","url":"https://example.com/auth","fields":[],"allowOther":false""",
        )
        val card = TranscriptFold.apply(empty(), 50, asked).pendingElicitations.single()
        assertEquals(ElicitationAsk.Url("https://example.com/auth"), card.ask)
    }

    @Test
    fun `field titles and the other answer and every kind reach the card`() {
        val asked = elicitation(
            "elicit-kinds",
            """"mode":"form","message":"Tune the run","allowOther":true,"fields":[""" +
                """{"name":"count","kind":"integer","required":true,"title":"Count","description":"How many runs","options":[]},""" +
                """{"name":"ratio","kind":"number","required":false,"options":[]},""" +
                """{"name":"tags","kind":"multi-enum","required":false,"options":[{"value":"fast","label":"Fast","description":"Skips e2e"}]},""" +
                """{"name":"when","kind":"date","required":false,"options":[]}]""",
        )
        val ask = TranscriptFold.apply(empty(), 51, asked).pendingElicitations.single().ask as ElicitationAsk.Form

        assertEquals(true, ask.allowOther)
        assertEquals(
            listOf(FormFieldKind.Integer, FormFieldKind.Number, FormFieldKind.MultiChoice, FormFieldKind.Unknown),
            ask.fields.map { it.kind },
        )
        assertEquals("Count", ask.fields[0].label)
        assertEquals("How many runs", ask.fields[0].description)
        assertEquals("ratio", ask.fields[1].label, "an untitled field is labelled by its name")
        assertEquals(listOf(ElicitationOption("fast", "Fast", "Skips e2e")), ask.fields[2].options)
    }

    @Test
    fun `a replayed request stays one request`() {
        assertEquals(listOf(REQUEST_ID), ids(fold(ELICITATION_REQUEST, ELICITATION_REQUEST)))
    }

    @Test
    fun `a waiting elicitation asks for input once the turn is idle`() {
        val model = TranscriptFold.apply(empty(), 48, Fixtures.at(ELICITATION_REQUEST).second)
        assertEquals(RunState.NeedsInput, model.runState)
    }

    @Test
    fun `a turn end drops only the elicitations of the agent whose turn it was`() {
        val model = fold(Fixtures.USER_PROMPT, ELICITATION_REQUEST, OTHER_AGENT_ELICITATION, Fixtures.PROMPT_COMPLETE)
        assertEquals(listOf("elicit-subagent"), ids(model))
        assertEquals(RunState.NeedsInput, model.runState, "the subagent's elicitation still waits after the turn ends")
    }

    @Test
    fun `the pending list drops an elicitation answered elsewhere and keeps one asked after it`() {
        val folded = fold(ELICITATION_REQUEST, OTHER_AGENT_ELICITATION, LATE_ELICITATION)

        val restored = TranscriptFold.restoreElicitations(
            folded,
            listOf(elicitation("elicit-subagent", agent = "agent-sub")),
            throughSeq = 49,
        )

        assertEquals(listOf("elicit-subagent", "elicit-late"), ids(restored))
        assertEquals(RunState.NeedsInput, restored.runState)
    }

    @Test
    fun `the pending list brings back an elicitation the replay did not carry`() {
        val restored = TranscriptFold.restoreElicitations(empty(), listOf(elicitation(REQUEST_ID)), throughSeq = 48)
        assertEquals(listOf(REQUEST_ID), ids(restored))
        assertEquals(0L, restored.pendingElicitations.single().seq)
        assertEquals(RunState.NeedsInput, restored.runState)
    }

    @Test
    fun `restoring the same list twice converges`() {
        val listed = listOf(elicitation(REQUEST_ID))
        val once = TranscriptFold.restoreElicitations(fold(ELICITATION_REQUEST), listed, throughSeq = 48)
        assertEquals(once, TranscriptFold.restoreElicitations(once, listed, throughSeq = 48))
    }

    @Test
    fun `an empty pending list clears the elicitations it covers`() {
        val restored = TranscriptFold.restoreElicitations(fold(ELICITATION_REQUEST), emptyList(), throughSeq = 48)
        assertTrue(restored.pendingElicitations.isEmpty())
        assertEquals(RunState.Idle, restored.runState)
    }

    @Test
    fun `settling an elicitation takes it off the model`() {
        val settled = TranscriptFold.settleElicitation(fold(ELICITATION_REQUEST, OTHER_AGENT_ELICITATION), REQUEST_ID)
        assertEquals(listOf("elicit-subagent"), ids(settled))
    }

    @Test
    fun `a snapshot reply's list is the elicitations after a reset`() {
        val snapshot = Fixtures.snapshot(
            """{"id":"req-41","ok":true,"payload":{"sessionId":"${Fixtures.CHAT}","watermark":48,"headSeq":48,"logEpoch":"e1",""" +
                """"events":[$ELICITATION_REQUEST],"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[]}}""",
        )
        val rebuilt = TranscriptFold.fromSnapshot(empty(), snapshot.logEpoch, snapshot.watermark, snapshot.events.map { it.seq to it.decode() })
        assertEquals(listOf(REQUEST_ID), ids(rebuilt), "the replayed request alone would bring the elicitation back")

        val restored = TranscriptFold.restoreElicitations(rebuilt, snapshot.pendingElicitations.orEmpty(), snapshot.headSeq)
        assertTrue(restored.pendingElicitations.isEmpty())
    }

    private fun elicitation(id: String, body: String = FORM_BODY, agent: String = Fixtures.AGENT): SessionEvent.ElicitationRequested =
        Fixtures.typed(WsEventType.ElicitationRequest, payload(id, body, agent)) as SessionEvent.ElicitationRequested

    private companion object {
        const val REQUEST_ID = "elicit-38d95c49-639d-445a-8aa0-1b756e10eec1"

        /** `ws-event.json` `elicitation_request` payload after its ids. */
        val FORM_BODY =
            """"mode":"form","message":"Name the branch to test","fields":[""" +
                """{"name":"branch","kind":"string","required":true,"options":[]},""" +
                """{"name":"env","kind":"enum","required":false,"options":[{"value":"staging","label":"staging"},{"value":"production","label":"production"}]},""" +
                """{"name":"verbose","kind":"boolean","required":false,"options":[]}],"allowOther":false"""

        fun payload(id: String, body: String = FORM_BODY, agent: String = Fixtures.AGENT) =
            """{"agentId":"$agent","sessionId":"${Fixtures.CHAT}","requestId":"$id",$body}"""

        /** `ws-event.json` `elicitation_request`, seq 48. */
        val ELICITATION_REQUEST = """{"sid":"${Fixtures.CHAT}","seq":48,"type":"elicitation_request","payload":${payload(REQUEST_ID)}}"""

        /** The same shape raised by a subagent under the chat. */
        val OTHER_AGENT_ELICITATION =
            """{"sid":"${Fixtures.CHAT}","seq":49,"type":"elicitation_request","payload":${payload("elicit-subagent", agent = "agent-sub")}}"""

        /** An elicitation raised after the pending list was taken. */
        val LATE_ELICITATION = """{"sid":"${Fixtures.CHAT}","seq":50,"type":"elicitation_request","payload":${payload("elicit-late")}}"""
    }
}

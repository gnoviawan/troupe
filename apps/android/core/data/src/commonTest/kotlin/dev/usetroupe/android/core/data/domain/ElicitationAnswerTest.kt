package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ElicitationAction
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.RespondElicitationPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Answering an MCP elicitation through the host domain: the `respond_elicitation` frame it sends,
 * and the card leaving the open transcript once the host takes the answer. The host's pending
 * lists from a resubscribe and a snapshot replace what the replay left.
 */
class ElicitationAnswerTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)

    private class Opened(val link: FakeHostLink, val domain: HostDomain, val model: StateFlow<TranscriptModel>)

    private suspend fun TestScope.openWithElicitation(): Opened {
        val link = FakeHostLink()
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        val model = domain.transcript.open(chat)
        runCurrent()
        link.stream(chat.value).event(48, elicitation(REQUEST_ID))
        runCurrent()
        assertEquals(listOf(REQUEST_ID), model.value.pendingElicitations.map { it.requestId })
        return Opened(link, domain, model)
    }

    private fun sent(link: FakeHostLink): List<RespondElicitationPayload> =
        link.callsOf(WsRequestType.RespondElicitation).map { it.payload as RespondElicitationPayload }

    @Test
    fun `an accept sends the content once and takes the card down`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithElicitation()
        opened.link.respond(WsRequestType.RespondElicitation, Empty)
        val content = buildJsonObject {
            put("branch", "main")
            put("verbose", true)
        }

        val result = opened.domain.actions.respondElicitation(REQUEST_ID, agent, ElicitationReply.Accept(content))
        runCurrent()

        assertEquals(ElicitationResult.Answered, result)
        assertEquals(listOf(RespondElicitationPayload(agent, REQUEST_ID, ElicitationAction.Accept, content)), sent(opened.link))
        assertNotNull(opened.link.callsOf(WsRequestType.RespondElicitation).single().commandId, "respond_elicitation is ledgered")
        assertTrue(opened.model.value.pendingElicitations.isEmpty())
        assertEquals(RunState.Idle, opened.model.value.runState)
    }

    @Test
    fun `a decline and a cancel carry no content and a url accept sends an empty object`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        link.respond(WsRequestType.RespondElicitation, Empty)
        val domain = HostDomain(link, backgroundScope, "host-fixture")

        domain.actions.respondElicitation("e-1", agent, ElicitationReply.Decline)
        domain.actions.respondElicitation("e-2", agent, ElicitationReply.Cancel)
        domain.actions.respondElicitation("e-3", agent, ElicitationReply.Accept())

        val payloads = sent(link)
        assertEquals(listOf(ElicitationAction.Decline, ElicitationAction.Cancel, ElicitationAction.Accept), payloads.map { it.action })
        assertEquals(listOf(null, null, JsonObject(emptyMap())), payloads.map { it.content })
    }

    @Test
    fun `a refused or unsent answer keeps the card to try again`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithElicitation()
        opened.link.refuse(WsRequestType.RespondElicitation, "ELICITATION_FAILED", "agent rejected the response")

        val refused = opened.domain.actions.respondElicitation(REQUEST_ID, agent, ElicitationReply.Decline)
        assertEquals(ElicitationResult.Failed("ELICITATION_FAILED", "agent rejected the response"), refused)

        opened.link.failWith(WsRequestType.RespondElicitation, RequestFailure.Closed)
        val unsent = opened.domain.actions.respondElicitation(REQUEST_ID, agent, ElicitationReply.Cancel)
        assertTrue(unsent is ElicitationResult.Failed)
        runCurrent()

        assertEquals(listOf(REQUEST_ID), opened.model.value.pendingElicitations.map { it.requestId })
        assertEquals(RunState.NeedsInput, opened.model.value.runState)
    }

    @Test
    fun `a resubscribe's pending list drops an elicitation answered on another device`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithElicitation()

        opened.link.stream(chat.value).push(SessionUpdate.PendingElicitations(emptyList(), headSeq = 48))
        runCurrent()

        assertTrue(opened.model.value.pendingElicitations.isEmpty())
    }

    @Test
    fun `a snapshot's pending list is the elicitations after a reset`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWithElicitation()
        val snapshot = Fixtures.snapshot(
            """{"id":"req-41","ok":true,"payload":{"sessionId":"${Fixtures.CHAT}","watermark":60,"headSeq":60,"logEpoch":"e2","events":[],""" +
                """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[${payload("elicit-after-reset")}],"pendingMcpInstalls":[]}}""",
        )

        opened.link.stream(chat.value).push(SessionUpdate.Reset(snapshot, emptyList()))
        runCurrent()

        assertEquals(listOf("elicit-after-reset"), opened.model.value.pendingElicitations.map { it.requestId })
        assertEquals(RunState.NeedsInput, opened.model.value.runState)
    }

    private fun elicitation(id: String): SessionEvent =
        Fixtures.typed(WsEventType.ElicitationRequest, payload(id)).also { assertTrue(it is SessionEvent.ElicitationRequested) }

    private companion object {
        const val REQUEST_ID = "elicit-38d95c49-639d-445a-8aa0-1b756e10eec1"

        /** `ws-event.json` `elicitation_request` payload, trimmed to one field. */
        fun payload(id: String) =
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","requestId":"$id","mode":"form",""" +
                """"message":"Name the branch to test","fields":[{"name":"branch","kind":"string","required":true,"options":[]}],"allowOther":false}"""
    }
}

package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.FakeTranscriptCache
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AnswerInstallPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.InstallDecision
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.installRequests
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject

/** An agent asks to install a connector: the card in the open chat, and the answers to it. */
@OptIn(ExperimentalCoroutinesApi::class)
class AgentInstallsTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val cache = FakeTranscriptCache()

    private class Opened(val link: FakeHostLink, val domain: HostDomain, val model: StateFlow<TranscriptModel>) {
        val card: InstallCard get() = model.value.pendingInstalls.single()

        fun sent(): List<AnswerInstallPayload> = link.callsOf(WsRequestType.AnswerMcpInstall).map { it.payload as AnswerInstallPayload }
    }

    private suspend fun TestScope.open(payload: String = request()): Opened {
        val link = FakeHostLink()
        link.respond(WsRequestType.AnswerMcpInstall, Empty)
        val domain = HostDomain(link, backgroundScope, "host-fixture", cache = cache)
        val model = domain.transcript.open(chat)
        runCurrent()
        link.stream(chat.value).event(48, Fixtures.typed(WsEventType.McpInstallRequest, payload))
        runCurrent()
        return Opened(link, domain, model)
    }

    private suspend fun TestScope.resolved(opened: Opened, outcome: String) {
        opened.link.stream(chat.value).event(
            49,
            Fixtures.typed(
                WsEventType.McpInstallResolved,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","requestId":"$ID","outcome":"$outcome","name":"weather","serverId":"mcp-1","nextSteps":[],"oauth":true}""",
            ),
        )
        runCurrent()
    }

    @Test
    fun `a request shows as a card that waits for the reader and is not kept on this phone`() = runTest(UnconfinedTestDispatcher()) {
        val opened = open()
        assertEquals("Weather", opened.card.title)
        assertNull(opened.card.review)
        assertEquals(RunState.NeedsInput, opened.model.value.runState)
        assertTrue(cache.events.values.flatten().none { it.seq == 48L })
    }

    @Test
    fun `a review sends what is no secret and an approval names the review it is for`() = runTest(UnconfinedTestDispatcher()) {
        val opened = open()
        val installs = opened.domain.connectors.requests
        val blank = InstallValues.of(opened.card.fields)
        val filled = blank.with("env:KEY", "sk-1").with("env:REGION", "eu")

        assertEquals(InstallAnswerResult.Missing(setOf("env:KEY")), installs.answer(opened.card, InstallAnswer.Approve(blank)))
        assertEquals(InstallAnswerResult.NotReviewed, installs.answer(opened.card, InstallAnswer.Approve(filled)))
        assertEquals(InstallAnswerResult.Sent, installs.answer(opened.card, InstallAnswer.Review(filled)))
        assertEquals(listOf(AnswerInstallPayload(ID, chat, InstallDecision.Preview, inputs = mapOf("env:REGION" to "eu"))), opened.sent())

        opened.link.stream(chat.value).event(49, Fixtures.typed(WsEventType.McpInstallRequest, request(consent = """{"transport":"stdio","command":"npx","argv":["-y","weather"]}""")))
        runCurrent()
        assertEquals("plan-1", opened.card.review?.planId)
        assertEquals(InstallAnswerResult.Sent, installs.answer(opened.card, InstallAnswer.Approve(filled)))

        val approval = opened.sent().last()
        assertEquals(
            Fixtures.json(
                """{"requestId":"$ID","sessionId":"${Fixtures.CHAT}","decision":"approve","inputs":{"env:REGION":"eu"},"secretValues":{"env:KEY":"sk-1"},"planId":"plan-1","launchDigest":"digest-1"}""",
            ),
            WsMethods.AnswerMcpInstall.request("r", approval).payload,
        )
        assertTrue(opened.link.callsOf(WsRequestType.AnswerMcpInstall).all { it.commandId == null }, "an approval holds secrets, so it is never journaled")
    }

    @Test
    fun `a decline carries nothing else`() = runTest(UnconfinedTestDispatcher()) {
        val opened = open()
        opened.domain.connectors.requests.answer(opened.card, InstallAnswer.Decline)
        assertEquals(setOf("requestId", "sessionId", "decision"), WsMethods.AnswerMcpInstall.request("r", opened.sent().single()).payload.jsonObject.keys)

        resolved(opened, "declined")
        assertTrue(opened.model.value.pendingInstalls.isEmpty())
        assertNull(opened.model.value.installEnded)
    }

    @Test
    fun `an install says how it ended`() = runTest(UnconfinedTestDispatcher()) {
        val opened = open()
        resolved(opened, "installed")
        val ended = assertNotNull(opened.model.value.installEnded)
        assertEquals("mcp-1" to true, ended.connectorId to ended.signInNeeded)
        assertTrue(opened.model.value.pendingInstalls.isEmpty())

        resolved(opened, "declined")
        assertNull(opened.model.value.installEnded, "the newest request was refused")
    }

    /** The codes of `handle_answer_mcp_install` in `src-tauri/src/web/ws/subscribe.rs`. */
    @Test
    fun `each refusal says what the reader can do`() = runTest(UnconfinedTestDispatcher()) {
        val opened = open()
        suspend fun refusedWith(code: String): InstallAnswerResult {
            opened.link.refuse(WsRequestType.AnswerMcpInstall, code, "why")
            return opened.domain.connectors.requests.answer(opened.card, InstallAnswer.Decline)
        }
        assertEquals(InstallAnswerResult.TooEarly, refusedWith("rate_limited"))
        assertEquals(InstallAnswerResult.NotAllowed("why"), refusedWith("APPROVE_NOT_ALLOWED"))
        assertEquals(InstallAnswerResult.Failed("unsupported", "why"), refusedWith("unsupported"))
        assertEquals(1, opened.model.value.pendingInstalls.size, "the card stays while the request is open")
        assertEquals(InstallAnswerResult.AlreadyAnswered, refusedWith("already_resolved"))
        runCurrent()
        assertTrue(opened.model.value.pendingInstalls.isEmpty())
    }

    @Test
    fun `the host's list after a reconnect replaces the cards`() = runTest(UnconfinedTestDispatcher()) {
        val opened = open()
        val stream = opened.link.stream(chat.value)

        stream.push(SessionUpdate.PendingInstalls(listOf(Fixtures.json(request("later"))).installRequests()))
        runCurrent()
        assertEquals(listOf("later"), opened.model.value.pendingInstalls.map { it.requestId })
        assertEquals(ID to "unseen", opened.model.value.installEnded?.let { it.requestId to it.outcome })

        val snapshot = Fixtures.snapshot(
            """{"id":"req-41","ok":true,"payload":{"sessionId":"${Fixtures.CHAT}","watermark":60,"headSeq":60,"logEpoch":"e2","events":[],""" +
                """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[${request("after-reset")}]}}""",
        )
        stream.push(SessionUpdate.Reset(snapshot, emptyList()))
        runCurrent()
        assertEquals(listOf("after-reset"), opened.model.value.pendingInstalls.map { it.requestId })
        assertEquals("later" to "unseen", opened.model.value.installEnded?.let { it.requestId to it.outcome })

        stream.push(SessionUpdate.PendingInstalls(listOf(Fixtures.json(request("after-reset"))).installRequests()))
        runCurrent()
        assertEquals("later", opened.model.value.installEnded?.requestId, "a request that is still open did not end")
    }

    private companion object {
        const val ID = "mcp-install-fixture"

        /** `crates/troupe-protocol/fixtures/handwritten.json` `mcp_install_request`, with two fields of `mcp-install.types.ts`. */
        fun request(id: String = ID, consent: String = "null"): String =
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","requestId":"$id","name":"weather","title":"Weather","transport":"stdio",""" +
                """"form":{"source":{"kind":"catalog","name":"io.example/weather"},"choice":null,"title":"Weather","fields":[""" +
                """{"id":"env:KEY","label":"Key","isRequired":true,"isSecret":true,"format":"string","choices":null,"default":null},""" +
                """{"id":"env:REGION","label":"Region","isRequired":false,"isSecret":false,"format":"string","choices":null,"default":null}]},""" +
                """"consent":$consent,"planId":"plan-1","launchDigest":"digest-1"}"""
    }
}

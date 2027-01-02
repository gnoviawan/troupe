package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.API
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.EVENTS
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.FILES
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.list
import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.domain.HostDomain
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.CONNECTORS_STORE_KEY
import dev.usetroupe.android.core.model.ConnectorTransport
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.NewSessionOutcome
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWatchState
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** The connectors of a whole host domain, wired the way the app wires it. */
@OptIn(ExperimentalCoroutinesApi::class)
class HostConnectorsTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val link = FakeHostLink()
    private var stored = list(FILES, API, EVENTS)

    private suspend fun TestScope.domain(live: List<WsAgentSummary> = emptyList()): HostDomain {
        link.respond(WsRequestType.ListAgents, live)
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(Fixtures.LIST_SESSIONS))
        link.on(WsRequestType.StoreRead) { payload ->
            when ((payload as StoreReadPayload).key) {
                CONNECTORS_STORE_KEY -> WsResult.Ok(StoreReadReply(Fixtures.json(stored), revision = 1))
                "shared/lww/acp/agents" -> WsResult.Ok(StoreReadReply(Fixtures.json(AGENTS), revision = 1))
                else -> WsResult.Err(WsError(WsErrorCode.NotFound, "absent"))
            }
        }
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        link.respond(WsRequestType.CreateSession, NewSessionOutcome(sessionId = SessionId("sess-next")))
        link.respond(WsRequestType.RecordAgentSwitch, Empty)
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        runCurrent()
        link.watchFlow(WsWatchName.Store, CONNECTORS_STORE_KEY).emit(WatchUpdate.Store(StoreWatchState(true, Fixtures.json(stored))))
        return domain
    }

    /** Switches [chat] to the second agent and gives what the switch came to. */
    private fun TestScope.switched(domain: HostDomain): SwitchOutcome.Switched {
        val outcomes = mutableListOf<SwitchOutcome>()
        backgroundScope.launch { domain.switches.outcomes.collect { outcomes += it } }
        domain.switches.arm(chat, SwitchTarget("fake-second", "Fake Second"), SwitchGateInputs())
        domain.switches.send(chat, OutgoingPrompt("go on"), SwitchGateInputs())
        runCurrent()
        return assertIs<SwitchOutcome.Switched>(outcomes.single())
    }

    private fun started() = (link.callsOf(WsRequestType.CreateSession).single().payload as CreateSessionPayload).mcpServers

    @Test
    fun `a chat that is switched to a new agent gets the connectors that are on`() = runTest(UnconfinedTestDispatcher()) {
        val outcome = switched(domain())

        assertEquals(listOf(Fixtures.json(FILES_WIRE)), started())
        assertEquals(listOf("stdio"), outcome.connectors.ids)
        assertEquals(listOf(SkippedConnector("http", "HTTP API", ConnectorTransport.Http)), outcome.connectors.skipped)
    }

    @Test
    fun `a chat that is switched to a running agent gets what that agent can use`() = runTest(UnconfinedTestDispatcher()) {
        val second = Fixtures.LIST_AGENTS.replace("fake-longrun", "fake-second").replace("\"http\":false", "\"http\":true")

        val outcome = switched(domain(Fixtures.agents(second)))

        assertEquals(
            listOf(Fixtures.json(FILES_WIRE), Fixtures.json("""{"type":"http","name":"HTTP API","url":"https://example.com/mcp","headers":[]}""")),
            started(),
        )
        assertEquals(emptyList(), link.callsOf(WsRequestType.SpawnAgent))
        assertEquals(emptyList(), outcome.connectors.skipped)
    }

    @Test
    fun `an agent's install shows in the list as soon as the computer says so`() = runTest(UnconfinedTestDispatcher()) {
        stored = list(FILES)
        val domain = domain()
        domain.transcript.open(chat)
        runCurrent()
        stored = list(FILES, API)

        link.stream(chat.value).event(
            48,
            Fixtures.typed(
                WsEventType.McpRegistryChanged,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","serverId":"http","name":"HTTP API"}""",
            ),
        )
        runCurrent()

        assertEquals(listOf("Files", "HTTP API"), assertIs<ConnectorsState.Ready>(domain.connectors.list.state.value).connectors.map { it.name })
    }

    private companion object {
        const val FILES_WIRE = """{"type":"stdio","name":"Files","command":"npx","args":["-y","files"],"env":[{"name":"KEY","value":"sk-1"}]}"""

        const val AGENTS =
            """{"_version":1,"data":[{"id":"fake-longrun","configId":"fake-longrun","name":"Fake Longrun","command":"bun","args":["fake.ts"]},""" +
                """{"id":"fake-second","configId":"fake-second","name":"Fake Second","command":"bun","args":["fake.ts"]}]}"""
    }
}

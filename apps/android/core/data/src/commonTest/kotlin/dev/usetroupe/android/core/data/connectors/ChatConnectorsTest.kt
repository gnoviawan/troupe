package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.API
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.FILES
import dev.usetroupe.android.core.data.connectors.StoreScript.Companion.list
import dev.usetroupe.android.core.data.domain.AgentsRepository
import dev.usetroupe.android.core.data.domain.ChatActions
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.PickerRepository
import dev.usetroupe.android.core.data.domain.PromptRoute
import dev.usetroupe.android.core.data.domain.ReopenResult
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentBackgroundCommands
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.core.model.ChatConnectorsReply
import dev.usetroupe.android.core.model.ConnectorTransport
import dev.usetroupe.android.core.model.CreateSessionPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionMode
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SessionReopenPayload
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** Chats that start, reopen and restart with connectors, on a fake host with one configured agent. */
@OptIn(ExperimentalCoroutinesApi::class)
class ChatConnectorsTest : PlatformTest() {
    private val chatId = SessionId(Fixtures.CHAT)
    private val link = FakeHostLink()
    private val idle = SwitchGateInputs()

    /** The connectors the computer has. */
    private var stored = list(FILES, API)

    /** What the computer says the chat is doing (`chat_activity.busy`). */
    private var hostBusy = false

    private val chat = ChatSummary(
        id = chatId,
        projectId = null,
        title = "Chat",
        createdAt = 1,
        updatedAt = 1,
        cwd = "/fixture/work/proj-a",
        status = PersistedSessionStatus.Active,
        stableAgentNamespace = "config:fake-longrun",
    )

    private inner class Host(val chats: ChatConnectors, val actions: ChatActions, val agents: AgentsRepository, val entry: ComposerAgentEntry)

    private fun owning(vararg chats: String): List<WsAgentSummary> =
        Fixtures.agents(Fixtures.LIST_AGENTS).map { it.copy(ownsSession = chats.map(::SessionId)) }

    private fun TestScope.host(live: List<WsAgentSummary>, spawn: String = Fixtures.SPAWN_REPLY_RESUME): Host {
        link.respond(WsRequestType.ListAgents, live)
        link.on(WsRequestType.StoreRead) { payload ->
            val key = (payload as StoreReadPayload).key
            WsResult.Ok(StoreReadReply(Fixtures.json(if (key == "shared/lww/acp/agents") Fixtures.STORE_AGENTS else stored), revision = 1))
        }
        link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(spawn))
        link.respond(WsRequestType.CreateSession, Fixtures.create(Fixtures.CREATE_REPLY))
        link.respond(WsRequestType.ResumeSession, SessionReopenOutcome())
        link.respond(WsRequestType.KillAgent, Empty)
        link.respond(WsRequestType.CloseSession, Empty)
        val agents = AgentsRepository(link, backgroundScope)
        val picker = PickerRepository(link, backgroundScope)
        val list = ConnectorsRepository(link, backgroundScope)
        val actions = ChatActions(link, agents, picker, backgroundScope, connectors = list, hostBusy = { hostBusy })
        runCurrent()
        val entry = checkNotNull(picker.entryForConfig("fake-longrun"))
        return Host(ChatConnectors(link, list, agents, picker, actions, backgroundScope), actions, agents, entry)
    }

    private fun resumed() = link.callsOf(WsRequestType.ResumeSession).map { it.payload as SessionReopenPayload }

    @Test
    fun `a new chat gets the connectors that are on and names the one its agent cannot use`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = emptyList())

        val started = assertIs<NewChatResult.Started>(host.actions.newChat(project = null, entry = host.entry))

        val create = link.callsOf(WsRequestType.CreateSession).single().payload as CreateSessionPayload
        assertEquals(
            listOf(Fixtures.json("""{"type":"stdio","name":"Files","command":"npx","args":["-y","files"],"env":[{"name":"KEY","value":"sk-1"}]}""")),
            create.mcpServers,
        )
        assertEquals(listOf("stdio"), started.connectors.ids)
        assertEquals(listOf(SkippedConnector("http", "HTTP API", ConnectorTransport.Http)), started.connectors.skipped)
    }

    @Test
    fun `a chat still starts when the list cannot be read and says so`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = emptyList())
        link.failWith(WsRequestType.StoreRead, RequestFailure.Timeout)

        val started = assertIs<NewChatResult.Started>(host.actions.newChat(project = null, entry = host.entry))

        assertTrue((link.callsOf(WsRequestType.CreateSession).single().payload as CreateSessionPayload).mcpServers.isEmpty())
        assertTrue(started.connectors.listUnread)
    }

    @Test
    fun `a reopened chat gets the connectors of now`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = emptyList())
        assertEquals(listOf("stdio"), assertIs<ReopenResult.Reopened>(host.actions.openChat(chat)).connectors.ids)
        assertEquals(1, resumed().single().mcpServers?.size)
    }

    @Test
    fun `a reopened chat keeps its own connectors when the list was never read`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = emptyList())
        link.failWith(WsRequestType.StoreRead, RequestFailure.Timeout)

        assertTrue(assertIs<ReopenResult.Reopened>(host.actions.openChat(chat)).connectors.listUnread)
        assertNull(resumed().single().mcpServers)
    }

    @Test
    fun `a chat runs with the previous connectors only when the host names other ones`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        suspend fun held(ids: List<String>?): ChatConnectorList {
            link.respond(WsRequestType.GetChatMcpServers, ChatConnectorsReply(chatId, ids, 64))
            return host.chats.listOf(chatId)
        }
        assertEquals(ChatConnectorList.Current, held(listOf("stdio")))
        assertEquals(ChatConnectorList.Previous, held(emptyList()))
        assertEquals(ChatConnectorList.Previous, held(listOf("stdio", "removed")))
        assertEquals(ChatConnectorList.Unknown, held(null))
        link.refuse(WsRequestType.GetChatMcpServers, "unsupported")
        assertEquals(ChatConnectorList.Unknown, host.chats.listOf(chatId), "an older computer cannot say")
        assertEquals(ChatConnectorList.Unknown, host.chats.listOf(SessionId("closed")))
    }

    /** v0.7.0 has no `get_chat_mcp_servers`, but this phone knows what it gave the chat. */
    @Test
    fun `an older computer's chat says what it runs with when this phone started it`() = runTest(UnconfinedTestDispatcher()) {
        stored = list(API)
        val host = host(live = emptyList())
        link.refuse(WsRequestType.GetChatMcpServers, "not_implemented")
        val started = assertIs<NewChatResult.Started>(host.actions.newChat(project = null, entry = host.entry)).chatId
        link.respond(WsRequestType.ListAgents, owning(started.value))
        host.agents.refresh()
        assertEquals(ChatConnectorList.Current, host.chats.listOf(started), "it has none, and none is on for it")

        stored = list(FILES, API)
        assertEquals(ChatConnectorList.Previous, host.chats.listOf(started))

        assertIs<RestartResult.Restarted>(host.chats.restart(chat.copy(id = started), idle))
        assertEquals(ChatConnectorList.Current, host.chats.listOf(started))

        link.respond(WsRequestType.ListAgents, owning(started.value).map { it.copy(id = AgentId("agent-other")) })
        host.agents.refresh()
        assertEquals(ChatConnectorList.Unknown, host.chats.listOf(started), "somebody else opened it on another agent")
    }

    @Test
    fun `a restart ends the agent and opens the chat on a fresh one with the connectors of now`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        assertEquals(RestartCheck.Ready(stopsBackgroundWork = false), host.chats.check(chat, idle))

        val restarted = assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))

        assertEquals(listOf("stdio"), restarted.connectors.ids)
        assertEquals(listOf("kill_agent", "spawn_agent", "resume_session"), link.calls.map { it.type }.filter { it in RESTART_FRAMES })
        assertEquals(1, resumed().single().mcpServers?.size)
        assertTrue(host.chats.restarting.value.isEmpty())
    }

    @Test
    fun `a restart whose agent refuses the mode of the chat says so and holds what waits`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        fun modes(current: String) = SessionModeState(current, listOf(SessionMode("default", "Default"), SessionMode("plan", "Plan")))
        link.respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(Fixtures.HISTORY_TAIL).copy(modes = modes("plan")))
        link.respond(WsRequestType.ResumeSession, SessionReopenOutcome(modes = modes("default")))
        link.refuse(WsRequestType.SetMode, "acp_error", "Plan mode is off.")

        val restarted = assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))

        assertEquals("Fake Longrun did not switch to the mode shown. Plan mode is off.", restarted.notice)
        assertEquals(PromptRoute.Paused, host.actions.prompt(chatId).value.route)
    }

    @Test
    fun `a restart leaves an agent alone that holds other chats`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT, "another"))
        link.refuse(WsRequestType.CloseSession, "unsupported")

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))

        assertEquals(listOf("close_session", "spawn_agent", "resume_session"), link.calls.map { it.type }.filter { it in RESTART_FRAMES })
    }

    @Test
    fun `a restart does not end an agent that another chat joined a moment ago`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        link.respond(WsRequestType.ListAgents, owning(Fixtures.CHAT, "joined"))

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))

        assertEquals(listOf("close_session", "spawn_agent", "resume_session"), link.calls.map { it.type }.filter { it in RESTART_FRAMES })
    }

    /** The host lists a chat on its agent only after it was made, so nothing but this phone knows of it. */
    @Test
    fun `a restart does not end an agent that a new chat is being made on`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        val created = link.hold(WsRequestType.CreateSession)
        val making = async { host.actions.newChat(project = null, entry = host.entry) }
        runCurrent()

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))
        assertEquals(listOf("close_session", "spawn_agent", "resume_session"), link.calls.map { it.type }.filter { it in RESTART_FRAMES })

        created.complete(Unit)
        assertEquals(AgentId(Fixtures.AGENT), assertIs<NewChatResult.Started>(making.await()).agentId)
    }

    @Test
    fun `no new chat joins an agent that a restart ends`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        assertEquals(Fixtures.AGENT, host.agents.agentForConfig("fake-longrun")?.id?.value)
        val ended = link.hold(WsRequestType.KillAgent)
        val restart = async { host.chats.restart(chat, idle) }
        runCurrent()
        assertNull(host.agents.agentForConfig("fake-longrun"))
        ended.complete(Unit)
        assertIs<RestartResult.Restarted>(restart.await())
    }

    @Test
    fun `work in the background is stopped only after a yes`() = runTest(UnconfinedTestDispatcher()) {
        val works = SwitchGateInputs(backgroundCommands = true)
        val host = host(live = owning(Fixtures.CHAT))
        assertEquals(RestartResult.StopsWork, host.chats.restart(chat, works))
        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
        assertEquals(PromptRoute.Open(), host.actions.prompt(chatId).value.route)

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, works, mayStopWork = true))
    }

    @Test
    fun `work that starts after the page was drawn is not stopped without a yes`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        val command = BackgroundCommand("call-1", "npm run dev", startedAtMs = 1, state = BackgroundCommandState.Running)
        link.respond(
            WsRequestType.ListAgents,
            owning(Fixtures.CHAT).map { it.copy(backgroundCommands = AgentBackgroundCommands(1, mapOf(Fixtures.CHAT to listOf(command)))) },
        )
        assertEquals(RestartResult.StopsWork, host.chats.restart(chat, idle))
        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
        assertEquals(PromptRoute.Open(), host.actions.prompt(chatId).value.route)
        assertTrue(host.chats.restarting.value.isEmpty())
    }

    @Test
    fun `a restart waits for a move and for another agent`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        assertEquals(RestartResult.Blocked(RestartBlock.Moving), host.chats.restart(chat, SwitchGateInputs(moving = true)))
        assertEquals(RestartResult.Blocked(RestartBlock.Switching), host.chats.restart(chat, SwitchGateInputs(switching = true)))
        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
    }

    @Test
    fun `a restart touches nothing when the computer does not say who runs on the agent`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        link.failWith(WsRequestType.ListAgents, RequestFailure.Timeout)

        assertEquals(false, assertIs<RestartResult.Failed>(host.chats.restart(chat, idle)).closed)

        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
        assertEquals(PromptRoute.Open(), host.actions.prompt(chatId).value.route)
    }

    /** The agent list can take as long as a lost connection, and a desktop or an automation can start a turn meanwhile. */
    @Test
    fun `a chat that starts to work while the restart asks for the agents is left alone`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        val list = link.hold(WsRequestType.ListAgents)
        val restart = async { host.chats.restart(chat, idle) }
        runCurrent()
        hostBusy = true
        list.complete(Unit)

        assertEquals(RestartResult.Blocked(RestartBlock.Busy), restart.await())
        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
        assertEquals(PromptRoute.Open(), host.actions.prompt(chatId).value.route)
    }

    @Test
    fun `an agent that works in the chat on its own is left alone`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        link.respond(WsRequestType.ListAgents, owning(Fixtures.CHAT).map { it.copy(workingSessions = listOf(chatId)) })

        assertEquals(RestartResult.Blocked(RestartBlock.Busy), host.chats.restart(chat, idle))
        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
    }

    @Test
    fun `a message typed during a restart goes to the fresh agent and not to the one that ends`() = runTest(UnconfinedTestDispatcher()) {
        val old = owning(Fixtures.CHAT).single()
        val host = host(live = listOf(old), spawn = Fixtures.SPAWN_REPLY_RESUME.replace(Fixtures.AGENT, "agent-fresh"))
        link.on(WsRequestType.KillAgent) {
            assertIs<SubmitResult.Queued>(host.actions.submit(chatId, old.id, "and now"))
            link.respond(WsRequestType.ListAgents, listOf(old.copy(id = AgentId("agent-fresh"))))
            WsResult.Ok(Empty)
        }

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))
        runCurrent()

        assertEquals(listOf(AgentId("agent-fresh") to "and now"), link.sentPrompts.map { it.agentId to it.text })
        assertTrue(host.actions.prompt(chatId).value.queued.isEmpty())
    }

    @Test
    fun `a restart that cannot end the agent leaves the chat open`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        link.failWith(WsRequestType.KillAgent, RequestFailure.NotConnected)

        assertEquals(false, assertIs<RestartResult.Failed>(host.chats.restart(chat, idle)).closed)
        assertTrue(link.callsOf(WsRequestType.SpawnAgent).isEmpty())
    }

    @Test
    fun `a restart without an answer goes on when the agent did end`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        link.on(WsRequestType.KillAgent) {
            link.respond(WsRequestType.ListAgents, emptyList<WsAgentSummary>())
            WsResult.Failed(RequestFailure.Timeout)
        }

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))
        assertEquals(chatId, resumed().single().sessionId)
    }

    /** The host lists both owners when the old agent has no `session/close` (`acp/manager/handover.rs` `start_idle_close`). */
    @Test
    fun `a restarted chat belongs to its new agent although the old one keeps a copy`() = runTest(UnconfinedTestDispatcher()) {
        val old = owning(Fixtures.CHAT, "another").single()
        val host = host(live = listOf(old), spawn = Fixtures.SPAWN_REPLY_RESUME.replace(Fixtures.AGENT, "agent-fresh"))
        link.refuse(WsRequestType.CloseSession, "unsupported")

        assertIs<RestartResult.Restarted>(host.chats.restart(chat, idle))
        link.respond(WsRequestType.ListAgents, listOf(old, old.copy(id = AgentId("agent-fresh"), ownsSession = listOf(chatId))))
        host.agents.refresh()

        assertEquals(AgentId("agent-fresh"), host.agents.agentFor(chatId)?.id)
        assertEquals(old.id, host.agents.agentFor(SessionId("another"))?.id)
    }

    @Test
    fun `the list of a chat shows as soon as its agent is known`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = emptyList())
        link.respond(WsRequestType.GetChatMcpServers, ChatConnectorsReply(chatId, emptyList(), 64))
        val seen = mutableListOf<ChatConnectorList>()
        backgroundScope.launch { host.chats.follow(chatId).collect { seen += it } }
        runCurrent()

        link.respond(WsRequestType.ListAgents, owning(Fixtures.CHAT))
        host.agents.refresh()
        runCurrent()

        assertEquals(listOf(ChatConnectorList.Unknown, ChatConnectorList.Previous), seen)
    }

    @Test
    fun `a chat that is busy or gone says why it cannot restart and nothing is touched`() = runTest(UnconfinedTestDispatcher()) {
        val host = host(live = owning(Fixtures.CHAT))
        assertEquals(RestartResult.Blocked(RestartBlock.Busy), host.chats.restart(chat, SwitchGateInputs(turnRunning = true)))
        assertEquals(RestartResult.Blocked(RestartBlock.BackgroundAgents), host.chats.restart(chat, SwitchGateInputs(turnRunning = true, backgroundSubagents = true)))
        assertEquals(RestartResult.Blocked(RestartBlock.NotOpen), host.chats.restart(chat.copy(id = SessionId("closed")), idle))
        assertEquals(RestartResult.Blocked(RestartBlock.AgentMissing), host.chats.restart(chat.copy(stableAgentNamespace = "config:gone"), idle))
        assertEquals(RestartCheck.Ready(stopsBackgroundWork = true), host.chats.check(chat, SwitchGateInputs(backgroundCommands = true)))
        assertTrue(link.calls.none { it.type in RESTART_FRAMES })
    }

    private companion object {
        val RESTART_FRAMES = setOf("kill_agent", "close_session", "spawn_agent", "resume_session", "load_session")
    }
}

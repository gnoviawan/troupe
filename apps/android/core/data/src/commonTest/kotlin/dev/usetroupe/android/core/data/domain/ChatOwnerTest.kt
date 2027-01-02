package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSessionPayload
import dev.usetroupe.android.core.model.ChatActivityDelta
import dev.usetroupe.android.core.model.ChatActivityState
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.async
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * Which agent has a chat. The host tells of agents that start and end, and says nothing when one of
 * them gets a chat, so this phone's list is behind when that happens on the computer.
 */
class ChatOwnerTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)
    private val other = AgentId("agent-other")

    private fun owned(by: AgentId) = Fixtures.agents(
        Fixtures.LIST_AGENTS.replace(Fixtures.AGENT, by.value).replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]"),
    )

    private class Phone(val link: FakeHostLink, val domain: HostDomain) {
        val stops: List<Any?> get() = link.callsOf(WsRequestType.CancelPrompt).map { it.payload }

        fun owner(chat: SessionId): AgentId? = domain.agents.agentFor(chat)?.id

        suspend fun busy(chat: SessionId, busy: Boolean = true) = link.watchFlow(WsWatchName.ChatActivity)
            .emit(WatchUpdate.ChatActivityChanged(ChatActivityDelta(chat, busy = busy, needsYou = false, unread = false)))
    }

    /** A phone that read the agents when nobody had the chat. */
    private suspend fun TestScope.phone(): Phone {
        val link = FakeHostLink()
        link.respond(WsRequestType.ListAgents, Fixtures.agents(Fixtures.LIST_AGENTS))
        link.respond(WsRequestType.ListPersistedSessions, Fixtures.sessions(Fixtures.LIST_SESSIONS))
        link.respond(WsRequestType.CancelPrompt, Empty)
        val phone = Phone(link, HostDomain(link, backgroundScope, "host-fixture"))
        runCurrent()
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(ChatActivityState(emptyMap())))
        runCurrent()
        assertNull(phone.owner(chat))
        return phone
    }

    @Test
    fun `a chat that starts to work brings its agent`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(agent))

        phone.busy(chat)
        runCurrent()

        assertEquals(agent, phone.owner(chat))
    }

    @Test
    fun `a chat that works again on another agent is found there`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(agent))
        phone.busy(chat)
        phone.busy(chat, busy = false)
        runCurrent()

        phone.link.respond(WsRequestType.ListAgents, owned(other))
        phone.busy(chat)
        runCurrent()

        assertEquals(other, phone.owner(chat))
    }

    @Test
    fun `a chat that ends and starts again at once brings its agent`() = runTest {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(agent))
        phone.busy(chat)
        runCurrent()

        phone.link.respond(WsRequestType.ListAgents, owned(other))
        phone.busy(chat, busy = false)
        phone.busy(chat)
        runCurrent()

        assertEquals(other, phone.owner(chat))
    }

    @Test
    fun `an agent keeps its chat while a new connection tells of the agents again`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(agent))
        phone.busy(chat)
        runCurrent()

        // The watch's list names no chats.
        val answer = phone.link.hold(WsRequestType.ListAgents)
        phone.link.watchFlow(WsWatchName.Agents).emit(WatchUpdate.AgentsState(Fixtures.agents(Fixtures.LIST_AGENTS)))
        runCurrent()
        assertEquals(agent, phone.owner(chat))

        phone.link.respond(WsRequestType.ListAgents, owned(other))
        answer.complete(Unit)
        runCurrent()
        assertEquals(other, phone.owner(chat))
    }

    @Test
    fun `an agent that starts while the phone was away is found with its chats`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(other))

        phone.link.watchFlow(WsWatchName.Agents).emit(WatchUpdate.AgentsState(emptyList()))
        runCurrent()

        assertEquals(other, phone.owner(chat))
    }

    @Test
    fun `an old agent with a copy of a moved chat does not get what is for the new one`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.domain.agents.opened(chat, agent)
        phone.link.respond(WsRequestType.ListAgents, owned(agent) + owned(other))
        phone.domain.transcript.open(chat)
        phone.busy(chat)
        runCurrent()

        phone.link.stream(chat.value).event(
            40,
            Fixtures.typed(
                WsEventType.UserPrompt,
                """{"agentId":"${other.value}","sessionId":"${Fixtures.CHAT}","turnId":"turn-elsewhere","content":[{"type":"text","text":"Go on"}]}""",
            ),
        )
        runCurrent()

        assertEquals(other, phone.owner(chat))
    }

    @Test
    fun `stop reaches the chat on every agent that lists it`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.domain.agents.opened(chat, agent)
        phone.link.respond(WsRequestType.ListAgents, owned(agent) + owned(other))
        phone.busy(chat)
        runCurrent()

        assertEquals(StopResult.Stopped, phone.domain.actions.stop(chat))

        assertEquals(listOf<Any?>(AgentSessionPayload(agent, chat), AgentSessionPayload(other, chat)), phone.stops)
    }

    @Test
    fun `every agent hears of a stop before the first one answers`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(agent) + owned(other))
        phone.busy(chat)
        runCurrent()
        val answers = phone.link.hold(WsRequestType.CancelPrompt)

        val stopped = async { phone.domain.actions.stop(chat) }
        runCurrent()
        assertEquals(2, phone.stops.size)

        answers.complete(Unit)
        assertEquals(StopResult.Stopped, stopped.await())
    }

    @Test
    fun `stop says why when one of two agents refuses it`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.domain.agents.opened(chat, agent)
        phone.link.respond(WsRequestType.ListAgents, owned(agent) + owned(other))
        phone.link.on(WsRequestType.CancelPrompt) {
            if ((it as AgentSessionPayload).agentId == other) WsResult.Err(WsError(WsErrorCode("acp_error"), "The agent hangs.")) else WsResult.Ok(Empty)
        }
        phone.busy(chat)
        runCurrent()

        assertEquals(StopResult.Failed("acp_error", "The agent hangs."), phone.domain.actions.stop(chat))

        assertEquals(listOf<Any?>(AgentSessionPayload(agent, chat), AgentSessionPayload(other, chat)), phone.stops)
    }

    @Test
    fun `stop of a turn this phone started goes to its agent only`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.promptReply = { PromptGate().await() }
        phone.domain.agents.opened(chat, other)
        phone.link.respond(WsRequestType.ListAgents, owned(agent) + owned(other))
        phone.domain.agents.refresh()
        phone.domain.actions.submit(chat, agent, "mine")
        runCurrent()

        assertEquals(StopResult.Stopped, phone.domain.actions.stop(chat))

        assertEquals(listOf<Any?>(AgentSessionPayload(agent, chat)), phone.stops)
    }

    @Test
    fun `the agents are not read again when a chat rests`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.busy(chat)
        runCurrent()
        val reads = phone.link.callsOf(WsRequestType.ListAgents).size

        phone.busy(chat, busy = false)
        runCurrent()

        assertEquals(reads, phone.link.callsOf(WsRequestType.ListAgents).size)
    }

    @Test
    fun `stop looks for the agent when the list shows none`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.ListAgents, owned(agent))

        assertEquals(StopResult.Stopped, phone.domain.actions.stop(chat))

        assertEquals(listOf<Any?>(AgentSessionPayload(agent, chat)), phone.stops)
    }

    @Test
    fun `stop goes to the agent that has the chat now and not to the one this phone last wrote to`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.domain.actions.submit(chat, agent, "an earlier message")
        runCurrent()
        phone.link.respond(WsRequestType.ListAgents, owned(other))
        phone.busy(chat)
        runCurrent()

        assertEquals(StopResult.Stopped, phone.domain.actions.stop(chat))

        assertEquals(listOf<Any?>(AgentSessionPayload(other, chat)), phone.stops)
    }

    @Test
    fun `stop has nothing to do in a chat that rests without an agent`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()

        assertEquals(StopResult.Idle, phone.domain.actions.stop(chat))
        assertTrue(phone.stops.isEmpty())
    }

    @Test
    fun `stop says why a chat goes on that nobody has`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.busy(chat)
        runCurrent()

        assertEquals(StopResult.Failed(null, "No agent on the computer has this chat."), phone.domain.actions.stop(chat))

        phone.link.failWith(WsRequestType.ListAgents, RequestFailure.Timeout)
        assertEquals(StopResult.Failed(null, "The computer did not answer."), phone.domain.actions.stop(chat))
    }

    @Test
    fun `a question that went down with the old connection is asked again`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.on(WsRequestType.ListAgents) {
            phone.link.respond(WsRequestType.ListAgents, owned(other))
            WsResult.Failed(RequestFailure.Closed)
        }
        val row = phone.domain.chats.chats.value.single { it.id == chat }

        assertEquals(ReopenResult.AlreadyLive(other), phone.domain.actions.openChat(row))
    }

    @Test
    fun `a chat the computer opened gets no second agent`() = runTest(UnconfinedTestDispatcher()) {
        val phone = phone()
        phone.link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY))
        phone.link.respond(WsRequestType.ListAgents, owned(other))
        val row = phone.domain.chats.chats.value.single { it.id == chat }

        assertEquals(ReopenResult.AlreadyLive(other), phone.domain.actions.openChat(row))

        assertTrue(phone.link.callsOf(WsRequestType.SpawnAgent).isEmpty())
    }
}

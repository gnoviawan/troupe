package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SteerOutcome
import dev.usetroupe.android.core.model.SteerPromptPayload
import dev.usetroupe.android.core.model.SteerPromptReply
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** What happens to a chat while a message for the running turn waits for a pick of a model or a mode. */
@OptIn(ExperimentalCoroutinesApi::class)
class PromptQueueTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)
    private val other = AgentId("agent-other")
    private val link = FakeHostLink()
    private val turn = PromptGate()

    /** The agent's answer to the pick: null when it took it, or why not. */
    private val pick = CompletableDeferred<String?>()
    private var hostBusy = false
    private lateinit var agents: AgentsRepository

    private fun owned(by: AgentId) = Fixtures.agents(
        Fixtures.LIST_AGENTS.replace(Fixtures.AGENT, by.value).replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]"),
    )

    /** A chat whose first turn runs until [turn] is released, with a pick on its way. */
    private suspend fun TestScope.picking(): PromptQueue {
        link.respond(WsRequestType.ListAgents, owned(agent))
        link.respond(WsRequestType.CancelPrompt, Empty)
        link.promptReply = { if (it.text == "one") turn.await() else PromptGate().await() }
        agents = AgentsRepository(link, backgroundScope)
        agents.refresh()
        var ids = 0
        val queue = PromptQueue(
            link = link,
            agents = agents,
            scope = backgroundScope,
            clock = { 0 },
            idFactory = { "id-${ids++}" },
            turnEnds = null,
            hostBusy = { hostBusy },
            steerLanded = { _, _ -> null },
            picksPending = { !pick.isCompleted },
            pickRefusal = { pick.await() },
        )
        queue.submit(chat, agent, "one")
        runCurrent()
        return queue
    }

    private fun TestScope.endTurn() {
        turn.release(WsResult.Ok(SendPromptReply.Completed(StopReason.EndTurn)))
        runCurrent()
    }

    private fun TestScope.answerPick(refusal: String? = null) {
        pick.complete(refusal)
        runCurrent()
    }

    private val steers get() = link.callsOf(WsRequestType.SteerPrompt).map { it.payload as SteerPromptPayload }

    @Test
    fun `a message whose turn ends meanwhile goes out once as a turn of its own`() = runTest(UnconfinedTestDispatcher()) {
        val queue = picking()
        link.respond(WsRequestType.SteerPrompt, SteerPromptReply(outcome = SteerOutcome.PromptRequired))
        queue.steer(chat, agent, "two")
        endTurn()
        assertEquals(listOf<String?>("one"), link.sentPrompts.map { it.text })

        answerPick()

        assertEquals(listOf<String?>("one", "two"), link.sentPrompts.map { it.text })
        assertEquals(emptyList(), queue.state(chat).value.queued)
    }

    @Test
    fun `an agent that cannot steer is not stopped in the turn its message has just started`() = runTest(UnconfinedTestDispatcher()) {
        val queue = picking()
        link.refuse(WsRequestType.SteerPrompt, "unsupported")
        queue.steer(chat, agent, "two")
        endTurn()

        answerPick()

        assertEquals(listOf<String?>("one", "two"), link.sentPrompts.map { it.text })
        assertTrue(link.callsOf(WsRequestType.CancelPrompt).isEmpty())
        assertTrue(queue.state(chat).value.running)
    }

    @Test
    fun `a message goes to the agent the chat moved to meanwhile`() = runTest(UnconfinedTestDispatcher()) {
        val queue = picking()
        link.respond(WsRequestType.SteerPrompt, SteerPromptReply(outcome = SteerOutcome.Injected))
        queue.steer(chat, agent, "two")
        hostBusy = true
        endTurn()
        link.respond(WsRequestType.ListAgents, owned(other))
        agents.refresh()

        answerPick()

        assertEquals(listOf(other to "two"), steers.map { it.agentId to it.text })
    }

    @Test
    fun `a message waits when the chat is on its way to another agent`() = runTest(UnconfinedTestDispatcher()) {
        val queue = picking()
        queue.steer(chat, agent, "two")
        queue.hold(chat)
        answerPick()
        assertTrue(steers.isEmpty())

        endTurn()
        assertEquals(listOf<String?>("one"), link.sentPrompts.map { it.text })
        queue.release(chat)
        runCurrent()
        assertEquals(listOf<String?>("one", "two"), link.sentPrompts.map { it.text })
    }

    @Test
    fun `messages refused by the same pick keep their order`() = runTest(UnconfinedTestDispatcher()) {
        val queue = picking()
        queue.submit(chat, agent, "last")
        queue.steer(chat, agent, "first")
        queue.steer(chat, agent, "second")

        answerPick("Not on this plan.")

        val state = queue.state(chat).value
        assertEquals(listOf("first", "second", "last"), state.queued.map { it.text })
        assertEquals(PromptError(null, "Not on this plan.", queued = true), state.lastError)
        assertTrue(steers.isEmpty())
    }
}

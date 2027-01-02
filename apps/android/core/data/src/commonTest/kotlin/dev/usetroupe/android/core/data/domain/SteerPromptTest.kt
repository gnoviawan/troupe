package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SteerPromptPayload
import dev.usetroupe.android.core.model.SteerPromptReply
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** A message into the running turn, and every answer the host can give to it (`src-tauri/src/web/ws/steer.rs`). */
class SteerPromptTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val agent = AgentId(Fixtures.AGENT)
    private val ends = MutableSharedFlow<TurnEnded>(extraBufferCapacity = 8)
    private val recorded = mutableSetOf<String>()

    /** False while the chat cannot be read. */
    private var readable = true

    /** False when the host says that it cannot read the chat. */
    private var known = true
    private val turn = PromptGate()
    private var hostBusy = false

    private fun answer(link: FakeHostLink, json: String) =
        link.respond(WsRequestType.SteerPrompt, TroupeJson.decodeFromString(SteerPromptReply.serializer(), json))

    /** A chat whose first prompt runs until [endTurn]. */
    private suspend fun TestScope.running(link: FakeHostLink, listed: String = Fixtures.LIST_AGENTS): ChatActions {
        link.respond(WsRequestType.ListAgents, Fixtures.agents(listed))
        link.respond(WsRequestType.CancelPrompt, Empty)
        link.promptReply = { turn.await() }
        val agents = AgentsRepository(link, backgroundScope)
        agents.refresh()
        val actions = ChatActions(
            link = link,
            agents = agents,
            picker = PickerRepository(link, backgroundScope),
            scope = backgroundScope,
            turnEnds = ends,
            hostBusy = { hostBusy },
            steerLanded = { _, id -> Recorded(setOf(id).filter { it in recorded }.mapTo(HashSet(), TranscriptFold::steerKey), known = known).takeIf { readable } },
        )
        runCurrent()
        actions.submit(chat, agent, "long turn", turnId = TurnId("t1"))
        runCurrent()
        return actions
    }

    private suspend fun TestScope.endTurn() {
        ends.emit(TurnEnded(chat, TurnId("t1")))
        runCurrent()
    }

    private fun ChatActions.steers() = prompt(chat).value.steering.map { it.prompt.text to it.stage }

    private fun ChatActions.queue() = prompt(chat).value.queued.map { it.text }

    private fun FakeHostLink.sent() = sentPrompts.map { it.text }

    @Test
    fun `a steer carries the text and its id and shows at once`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        val gate = link.hold(WsRequestType.SteerPrompt)
        answer(link, """{"outcome":"injected"}""")

        val result = actions.steer(chat, agent, "  use the old API  ")
        runCurrent()

        val id = (result as SubmitResult.Steering).id
        assertEquals(listOf("use the old API" to SteerStage.Sending), actions.steers())
        val call = link.callsOf(WsRequestType.SteerPrompt).single()
        assertEquals(SteerPromptPayload(agent, chat, text = "use the old API", steerId = id), call.payload)
        assertNotNull(call.commandId)

        gate.complete(Unit)
        runCurrent()
        assertEquals(listOf("use the old API" to SteerStage.Taken), actions.steers())

        endTurn()
        assertEquals(emptyList(), actions.steers())
        assertEquals(listOf<String?>("long turn"), link.sent())
    }

    @Test
    fun `a steer with files carries the blocks a send would`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        answer(link, """{"outcome":"injected"}""")
        val wire = listOf(ContentBlock.Text("wire text"), ContentBlock.Text("file text"))

        actions.steer(chat, agent, "typed", PromptBlocks(wire, display = listOf(ContentBlock.Text("typed"))))
        runCurrent()

        val payload = link.callsOf(WsRequestType.SteerPrompt).single().payload as SteerPromptPayload
        assertEquals(wire, payload.content)
        assertNull(payload.text)
    }

    @Test
    fun `nothing runs so there is nothing to steer`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        endTurn()

        assertNull(actions.steer(chat, agent, "hello"))
        assertTrue(link.callsOf(WsRequestType.SteerPrompt).isEmpty())
    }

    @Test
    fun `a waiting message is steered out of the queue`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        answer(link, """{"outcome":"injected"}""")
        actions.submit(chat, agent, "one")
        val two = actions.submit(chat, agent, "two") as SubmitResult.Queued

        actions.steerQueued(chat, two.id)
        runCurrent()

        assertEquals(listOf("one"), actions.queue())
        assertEquals(two.id, (link.callsOf(WsRequestType.SteerPrompt).single().payload as SteerPromptPayload).steerId)
    }

    @Test
    fun `no turn runs any more so the message goes out as a prompt before the queue`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        val gate = link.hold(WsRequestType.SteerPrompt)
        answer(link, """{"outcome":"promptRequired","reason":"noRunningTurn"}""")
        actions.submit(chat, agent, "waits")
        actions.steer(chat, agent, "first")
        actions.steer(chat, agent, "second")
        runCurrent()

        // The turn ends while the answers are out: the queue does not overtake them.
        endTurn()
        assertEquals(listOf<String?>("long turn"), link.sent())

        gate.complete(Unit)
        runCurrent()
        assertEquals(listOf<String?>("long turn", "first"), link.sent())
        assertEquals(listOf("second", "waits"), actions.queue())
        assertEquals(emptyList(), actions.steers())
    }

    @Test
    fun `an agent that cannot steer is stopped and gets the message next`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.refuse(WsRequestType.SteerPrompt, "unsupported")
        actions.submit(chat, agent, "waits")
        actions.steer(chat, agent, "now")
        runCurrent()

        assertEquals(1, link.callsOf(WsRequestType.CancelPrompt).size)
        assertEquals(listOf<String?>("long turn"), link.sent())

        endTurn()
        assertEquals(listOf<String?>("long turn", "now"), link.sent())
        assertNull(actions.prompt(chat).value.lastError)
    }

    @Test
    fun `an agent that neither steers nor stops says so and the message goes out later`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.refuse(WsRequestType.SteerPrompt, "unsupported")
        link.refuse(WsRequestType.CancelPrompt, "acp_error", "The agent hangs.")
        actions.steer(chat, agent, "now")
        runCurrent()

        assertEquals(
            "This agent takes no message while it works, and it could not be stopped. The message goes out when the agent is done. The agent hangs.",
            actions.prompt(chat).value.lastError?.message,
        )
        assertEquals(listOf<String?>("long turn"), link.sent())

        endTurn()
        assertEquals(listOf<String?>("long turn", "now"), link.sent())
        assertNull(actions.prompt(chat).value.lastError)
    }

    @Test
    fun `a lost answer shows no failure and the message goes out when the turn ends`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.failWith(WsRequestType.SteerPrompt, RequestFailure.Expired)
        actions.submit(chat, agent, "waits")
        actions.steer(chat, agent, "maybe")
        runCurrent()

        assertEquals(listOf("maybe" to SteerStage.Unconfirmed), actions.steers())
        assertNull(actions.prompt(chat).value.lastError)

        endTurn()
        assertEquals(listOf<String?>("long turn", "maybe"), link.sent())
        assertEquals(listOf("waits"), actions.queue())
    }

    @Test
    fun `a lost answer to a steer the host recorded sends nothing twice`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.refuse(WsRequestType.SteerPrompt, "outcome_unknown")
        val steer = actions.steer(chat, agent, "landed") as SubmitResult.Steering
        runCurrent()
        recorded += steer.id

        endTurn()
        assertEquals(listOf<String?>("long turn"), link.sent())
        assertEquals(emptyList(), actions.steers())
        assertFalse(actions.prompt(chat).value.running)
    }

    @Test
    fun `a lost answer waits until the chat can be read so a steer that landed is not sent again`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.failWith(WsRequestType.SteerPrompt, RequestFailure.Closed)
        val landed = actions.steer(chat, agent, "landed") as SubmitResult.Steering
        actions.steer(chat, agent, "lost")
        runCurrent()
        actions.submit(chat, agent, "waits")
        recorded += landed.id
        readable = false

        endTurn()
        advanceTimeBy(60_000)
        assertEquals(listOf<String?>("long turn"), link.sent())
        assertEquals(listOf("landed" to SteerStage.Unconfirmed, "lost" to SteerStage.Unconfirmed), actions.steers())

        readable = true
        advanceTimeBy(5_000)
        assertEquals(listOf<String?>("long turn", "lost"), link.sent())
        assertEquals(listOf("waits"), actions.queue())
        assertEquals(emptyList(), actions.steers())
    }

    @Test
    fun `a lost answer in a chat the host cannot read stays in doubt and the queue goes on`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.failWith(WsRequestType.SteerPrompt, RequestFailure.Closed)
        val steer = actions.steer(chat, agent, "maybe") as SubmitResult.Steering
        actions.submit(chat, agent, "waits")
        runCurrent()
        known = false

        endTurn()
        assertEquals(listOf<String?>("long turn", "waits"), link.sent())
        assertEquals(listOf("maybe" to SteerStage.Doubt), actions.steers())

        actions.cancelQueued(chat, steer.id)
        assertEquals(emptyList(), actions.steers())
    }

    @Test
    fun `a refused steer waits first in the queue with its reason`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        link.refuse(WsRequestType.SteerPrompt, "not_found", "That chat has no live agent.")
        actions.submit(chat, agent, "waits")
        actions.steer(chat, agent, "refused")
        runCurrent()

        assertEquals(listOf("refused", "waits"), actions.queue())
        assertEquals(PromptError("not_found", "That chat has no live agent.", queued = true), actions.prompt(chat).value.lastError)
        assertEquals(emptyList(), actions.steers())
    }

    @Test
    fun `another device's turn can be steered`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        endTurn()
        hostBusy = true
        answer(link, """{"outcome":"promptRequired","reason":"noRunningTurn"}""")

        actions.steer(chat, agent, "hello")
        runCurrent()

        assertEquals(1, link.callsOf(WsRequestType.SteerPrompt).size)
        assertEquals(listOf<String?>("long turn", "hello"), link.sent())
    }

    @Test
    fun `a closed chat sends nothing for a steer that comes back`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        val actions = running(link)
        val gate = link.hold(WsRequestType.SteerPrompt)
        answer(link, """{"outcome":"promptRequired","reason":"noRunningTurn"}""")
        actions.steer(chat, agent, "too late")
        runCurrent()

        actions.close(chat)
        gate.complete(Unit)
        runCurrent()

        assertEquals(listOf<String?>("long turn"), link.sent())
    }

    @Test
    fun `nothing leaves a held chat until it is released and a steer that comes back goes first`() = runTest(UnconfinedTestDispatcher()) {
        val link = FakeHostLink()
        // A released queue goes to the agent the host lists for the chat.
        val actions = running(link, Fixtures.LIST_AGENTS.replace("\"ownsSession\":[]", "\"ownsSession\":[\"${Fixtures.CHAT}\"]"))
        endTurn()
        hostBusy = true
        val gate = link.hold(WsRequestType.SteerPrompt)
        answer(link, """{"outcome":"promptRequired","reason":"noRunningTurn"}""")
        actions.steer(chat, agent, "on its way")
        actions.submit(chat, agent, "before")

        actions.hold(chat)
        gate.complete(Unit)
        runCurrent()
        val during = actions.submit(chat, agent, "during") as SubmitResult.Queued
        assertNull(actions.steer(chat, agent, "steered"))
        actions.steerQueued(chat, during.id)
        runCurrent()
        assertEquals(1, link.callsOf(WsRequestType.SteerPrompt).size)

        hostBusy = false
        endTurn()
        assertEquals(listOf<String?>("long turn"), link.sent())
        assertEquals(listOf("on its way", "before", "during"), actions.queue())

        actions.release(chat)
        runCurrent()
        assertEquals(listOf<String?>("long turn", "on its way"), link.sent())
        assertEquals(listOf("before", "during"), actions.queue())
    }
}

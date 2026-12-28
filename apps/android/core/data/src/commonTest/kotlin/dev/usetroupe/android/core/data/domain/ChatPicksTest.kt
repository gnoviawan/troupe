package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.SendPromptReply
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SteerOutcome
import dev.usetroupe.android.core.model.SteerPromptReply
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive

/** A model, a mode or an option the reader picks: when the chip shows it, when the agent gets it, and what waits for that. */
@OptIn(ExperimentalCoroutinesApi::class)
class ChatPicksTest : PlatformTest() {
    private val sonnet = ControlPick.Model("sonnet-5-5")
    private val plan = ControlPick.Mode("plan")
    private val low = ControlPick.Option("thought_level", JsonPrimitive("low"))

    @Test
    fun `a pick in a resting chat shows at once and reaches the agent before the message`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())

        listOf(low, plan, sonnet).forEach { assertEquals(ControlResult.Ok, host.actions.pick(host.chat, it)) }

        assertEquals(Running("sonnet-5-5", effort = "", "plan"), host.shown, "nobody knows yet what this model can be set to")
        assertEquals(emptyList(), host.told)

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model sonnet-5-5", "mode plan", "thought_level low", "say go on"), host.told)
        assertEquals(host.now, host.shown)
        assertFalse(host.picker.hasPending(host.chat))
    }

    @Test
    fun `the last of two picks of the same is the one that counts`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.actions.pick(host.chat, sonnet)
        host.actions.pick(host.chat, ControlPick.Model("haiku-5-5"))

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model haiku-5-5", "say go on"), host.told)
    }

    @Test
    fun `a pick goes on top of what another device changed`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running(mode = "acceptEdits"))
        host.actions.pick(host.chat, low)
        host.recorded(Running("haiku-5-5", "medium", "plan"))

        host.type("go on")
        runCurrent()

        assertEquals(Running("haiku-5-5", "low", "plan"), host.now)
        assertEquals(host.now, host.shown)
    }

    @Test
    fun `a pick made while the agent starts is set before the message`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        val started = host.link.hold(WsRequestType.SpawnAgent)
        val opened = async { host.type("go on") }
        val picked = async { host.actions.pick(host.chat, sonnet) }
        assertEquals("sonnet-5-5", host.shown.model)

        started.complete(Unit)

        assertIs<ReopenResult.Reopened>(opened.await())
        assertEquals(ControlResult.Ok, picked.await())
        runCurrent()
        assertEquals(listOf("model sonnet-5-5", "say go on"), host.told)
    }

    @Test
    fun `a pick made while the others are being set is set before the message too`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.actions.pick(host.chat, low)
        val answered = host.link.hold(WsRequestType.SetConfigOption)
        val opened = async { host.type("go on") }
        val picked = async { host.actions.pick(host.chat, plan) }
        assertEquals("plan", host.shown.mode)

        answered.complete(Unit)

        assertIs<ReopenResult.Reopened>(opened.await())
        assertEquals(ControlResult.Ok, picked.await())
        runCurrent()
        assertEquals(listOf("thought_level low", "mode plan", "say go on"), host.told)
    }

    @Test
    fun `a pick in a running chat goes out at once and only once`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()

        assertEquals(ControlResult.Ok, host.actions.pick(host.chat, sonnet))
        assertEquals(ControlResult.Ok, host.actions.pick(host.chat, sonnet))

        assertEquals(listOf("model sonnet-5-5"), host.told)
        assertEquals("sonnet-5-5", host.shown.model)
    }

    @Test
    fun `a pick the running agent refuses says why and the chip goes back`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        host.link.refuse(WsRequestType.SetModel, "acp_error", "Not on this plan.")

        val refused = assertIs<ControlResult.Failed>(host.actions.pick(host.chat, sonnet))

        assertEquals("Fake Longrun did not switch to the model you picked. Not on this plan.", refused.message)
        assertEquals(Running(), host.shown)
        assertEquals(host.agent, host.actions.readyAgent(host.chat))
    }

    @Test
    fun `the second of two quick picks says so when it is refused along with the first`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        host.link.refuse(WsRequestType.SetConfigOption, "acp_error", "Not with this model.")
        val answered = host.link.hold(WsRequestType.SetModel)
        val first = async { host.actions.pick(host.chat, sonnet) }
        val second = async { host.actions.pick(host.chat, low) }

        answered.complete(Unit)

        assertEquals(ControlResult.Ok, first.await())
        assertEquals("Fake Longrun did not switch to the setting you picked. Not with this model.", assertIs<ControlResult.Failed>(second.await()).message)
        assertEquals("high", host.shown.effort)
    }

    @Test
    fun `a model another device picked shows and a tap on the one before is sent`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        host.now = Running("haiku-5-5")
        host.picker.apply(SessionEvent.ConfigOptionsUpdated(host.agent, host.chat, host.options(host.now)), seq = 70)
        assertEquals("haiku-5-5", host.shown.model)

        assertEquals(ControlResult.Ok, host.actions.pick(host.chat, ControlPick.Model("opus-5-5")))

        assertEquals(listOf("model opus-5-5"), host.told)
        assertEquals("opus-5-5", host.shown.model)
    }

    @Test
    fun `a mode the reader picks while the agent starts is no news to them`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.modes = listOf("plan", "default", "bypassPermissions")
        host.showed(Running(mode = "plan"))
        val started = host.link.hold(WsRequestType.SpawnAgent)
        val opened = async { host.type("go on") }
        val picked = async { host.actions.pick(host.chat, ControlPick.Mode("bypassPermissions")) }

        started.complete(Unit)

        assertIs<ReopenResult.Reopened>(opened.await())
        assertEquals(ControlResult.Ok, picked.await())
        runCurrent()
        assertEquals(listOf("mode bypassPermissions", "say go on"), host.told)
    }

    @Test
    fun `a message does not go to an agent that still has a pick to answer`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        val answered = host.link.hold(WsRequestType.SetMode)
        val picked = async { host.actions.pick(host.chat, plan) }
        assertNull(host.actions.readyAgent(host.chat))
        val opened = async { host.type("go on") }
        runCurrent()
        assertEquals(listOf("mode plan"), host.told)

        answered.complete(Unit)

        assertIs<ReopenResult.AlreadyLive>(opened.await())
        assertEquals(ControlResult.Ok, picked.await())
        runCurrent()
        assertEquals(listOf("mode plan", "say go on"), host.told)
    }

    @Test
    fun `a message that waits for a pick the agent refuses comes back with the reason`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        host.link.refuse(WsRequestType.SetMode, "acp_error", "Plan mode is off.")
        val answered = host.link.hold(WsRequestType.SetMode)
        val picked = async { host.actions.pick(host.chat, plan) }
        val opened = async { host.type("go on") }

        answered.complete(Unit)

        assertEquals("Fake Longrun did not switch to the mode you picked. Plan mode is off.", assertIs<ReopenResult.Failed>(opened.await()).message)
        assertIs<ControlResult.Failed>(picked.await())
        runCurrent()
        assertTrue(host.link.sentPrompts.isEmpty())
    }

    @Test
    fun `two messages sent while the agent starts both hear that a pick was refused`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.actions.pick(host.chat, plan)
        host.link.refuse(WsRequestType.SetMode, "acp_error", "Plan mode is off.")
        val started = host.link.hold(WsRequestType.SpawnAgent)
        val first = async { host.type("one") }
        val second = async { host.type("two") }

        started.complete(Unit)

        val refused = assertIs<ReopenResult.Failed>(first.await())
        assertEquals(ChatActions.PICK_REFUSED, refused.code)
        assertEquals(host.agent, refused.reopened?.agentId)
        assertEquals(refused.message, assertIs<ReopenResult.Failed>(second.await()).message)
        runCurrent()
        assertTrue(host.link.sentPrompts.isEmpty())
        assertEquals("default", host.shown.mode)
    }

    @Test
    fun `a pick the agent does not offer any more says so`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.actions.pick(host.chat, sonnet)
        host.models = listOf("opus-5-5")

        assertEquals("Fake Longrun does not offer the model you picked any more.", assertIs<ReopenResult.Failed>(host.type("go on")).message)
        runCurrent()

        assertEquals(emptyList(), host.told)
        assertEquals(Running(), host.shown)
    }

    @Test
    fun `an option without an answer list counts as set`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        host.link.failWith(WsRequestType.SetConfigOption, RequestFailure.Malformed)

        assertEquals(ControlResult.Ok, host.actions.pick(host.chat, low))

        assertEquals("low", host.shown.effort)
    }

    @Test
    fun `a pick outlives a start that failed`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running())
        host.actions.pick(host.chat, sonnet)
        host.link.refuse(WsRequestType.SpawnAgent, "acp_error", "no free slot")

        assertEquals("no free slot", assertIs<ReopenResult.Failed>(host.type("go on")).message)
        assertEquals("sonnet-5-5", host.shown.model)

        host.link.respond(WsRequestType.SpawnAgent, Fixtures.spawn(Fixtures.SPAWN_REPLY_RESUME))
        host.type("go on")
        runCurrent()
        assertEquals(listOf("model sonnet-5-5", "say go on"), host.told)
    }

    /** The first turn runs until the gate is released, and a second message waits for it. */
    private suspend fun TestScope.queued(host: PicksHost): PromptGate {
        host.showed(Running())
        host.runs()
        host.agents.refresh()
        val turn = PromptGate()
        val answer = host.link.promptReply
        host.link.promptReply = { if (it.text == "one") turn.await() else answer(it) }
        host.actions.submit(host.chat, host.agent, "one", turnId = TurnId("turn-one"))
        host.actions.submit(host.chat, host.agent, "two")
        runCurrent()
        return turn
    }

    private val ended = WsResult.Ok(SendPromptReply.Completed(StopReason.EndTurn))

    @Test
    fun `the queue waits for a pick`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        val turn = queued(host)
        val answered = host.link.hold(WsRequestType.SetModel)
        val picked = async { host.actions.pick(host.chat, sonnet) }

        turn.release(ended)
        runCurrent()
        assertEquals(listOf("say one", "model sonnet-5-5"), host.told)

        answered.complete(Unit)
        assertEquals(ControlResult.Ok, picked.await())
        runCurrent()
        assertEquals(listOf("say one", "model sonnet-5-5", "say two"), host.told)
    }

    @Test
    fun `a waiting message that is sent into the turn waits for a pick`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        queued(host)
        host.link.respond(WsRequestType.SteerPrompt, SteerPromptReply(outcome = SteerOutcome.Injected))
        val answered = host.link.hold(WsRequestType.SetModel)
        val picked = async { host.actions.pick(host.chat, sonnet) }

        host.actions.steerQueued(host.chat, host.actions.prompt(host.chat).value.queued.single().id)
        runCurrent()
        assertEquals(listOf("say one", "model sonnet-5-5"), host.told)

        answered.complete(Unit)
        assertEquals(ControlResult.Ok, picked.await())
        runCurrent()
        assertEquals(listOf("say one", "model sonnet-5-5", "steer two"), host.told)
    }

    @Test
    fun `a waiting message stays in the queue when the pick before it was refused`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        queued(host)
        host.link.refuse(WsRequestType.SetModel, "acp_error", "Not on this plan.")
        val answered = host.link.hold(WsRequestType.SetModel)
        val picked = async { host.actions.pick(host.chat, sonnet) }
        host.actions.steerQueued(host.chat, host.actions.prompt(host.chat).value.queued.single().id)

        answered.complete(Unit)
        assertIs<ControlResult.Failed>(picked.await())
        runCurrent()

        val state = host.actions.prompt(host.chat).value
        assertEquals(listOf("two"), state.queued.map { it.text })
        assertEquals("Fake Longrun did not switch to the model you picked. Not on this plan.", state.lastError?.message)
        assertEquals(listOf("say one", "model sonnet-5-5"), host.told)
    }

    @Test
    fun `the queue stops with the reason when the pick was refused`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        val turn = queued(host)
        host.link.refuse(WsRequestType.SetModel, "acp_error", "Not on this plan.")
        val answered = host.link.hold(WsRequestType.SetModel)
        val picked = async { host.actions.pick(host.chat, sonnet) }
        turn.release(ended)
        runCurrent()

        answered.complete(Unit)
        assertIs<ControlResult.Failed>(picked.await())
        runCurrent()

        val state = host.actions.prompt(host.chat).value
        assertEquals(listOf("two"), state.queued.map { it.text })
        assertEquals("Fake Longrun did not switch to the model you picked. Not on this plan.", state.lastError?.message)
        assertEquals(listOf("say one", "model sonnet-5-5"), host.told)
    }

    @Test
    fun `a page with a newer change wins over what the phone holds`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.picker.apply(Fixtures.at(Fixtures.CONFIG_OPTIONS_UPDATE).second, seq = 3)
        val chat = SessionId("sess-da8ce08a")

        host.picker.seedFromHistory(chat, host.agent, host.page(Running(model = "haiku-5-5"), seq = 3))
        assertEquals("opus-5-5", host.picker.controlsFor(chat).value.currentModelId)

        host.picker.seedFromHistory(chat, host.agent, host.page(Running(model = "haiku-5-5"), seq = 9))
        assertEquals("haiku-5-5", host.picker.controlsFor(chat).value.currentModelId)
    }
}

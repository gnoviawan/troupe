package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/** A chat whose agent starts again runs on what it ran on before, and says so when it does not. */
@OptIn(ExperimentalCoroutinesApi::class)
class ReopenControlsTest : PlatformTest() {
    private val before = Running("sonnet-5-5", "low", "plan")

    @Test
    fun `a resumed chat gets its model and mode and effort back before the message`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model sonnet-5-5", "mode plan", "thought_level low", "say go on"), host.told)
        assertEquals(before, host.now)
        assertEquals(before, host.shown)
    }

    @Test
    fun `a loaded chat gets them back too`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope, spawn = Fixtures.SPAWN_REPLY)
        host.showed(before)

        host.type("go on")
        runCurrent()

        assertEquals(1, host.link.callsOf(WsRequestType.LoadSession).size)
        assertEquals(listOf("model sonnet-5-5", "mode plan", "thought_level low", "say go on"), host.told)
        assertEquals(before, host.shown)
    }

    @Test
    fun `an agent that starts on the same is told nothing`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.startsOn = before

        host.type("go on")
        runCurrent()

        assertEquals(listOf("say go on"), host.told)
    }

    @Test
    fun `a model that is gone is left out and the chip shows what runs`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.models = listOf("opus-5-5")

        assertIs<ReopenResult.Reopened>(host.type("go on"))
        runCurrent()

        assertEquals(listOf("mode plan", "say go on"), host.told)
        assertEquals(Running("opus-5-5", "high", "plan"), host.shown)
    }

    @Test
    fun `an agent that refuses the mode gets no message and the reason comes back`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.link.refuse(WsRequestType.SetMode, "acp_error", "Plan mode is off.")

        val opened = assertIs<ReopenResult.Failed>(host.type("go on"))
        runCurrent()

        assertTrue(opened.message.orEmpty().endsWith("Plan mode is off."), opened.message)
        assertTrue(host.link.sentPrompts.isEmpty())
        assertEquals("default", host.shown.mode)
        assertEquals(1, host.link.callsOf(WsRequestType.SpawnAgent).size)

        // The reader knows now, so the same message goes out on what the chip shows.
        assertIs<ReopenResult.AlreadyLive>(host.type("go on"))
        runCurrent()
        assertEquals("say go on", host.told.last())
        assertEquals(1, host.link.callsOf(WsRequestType.SpawnAgent).size)
    }

    @Test
    fun `what another device changed before the reopen is what comes back`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(Running("sonnet-5-5", "low", "acceptEdits"))
        host.recorded(Running("haiku-5-5", "medium", "plan"))

        assertIs<ReopenResult.Reopened>(host.type("go on"))
        runCurrent()

        assertEquals(Running("haiku-5-5", "medium", "plan"), host.now)
        assertEquals(host.now, host.shown)
    }

    @Test
    fun `an older computer that sends no page gets what the phone showed`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.link.failWith(WsRequestType.GetSessionPayloadTail, RequestFailure.Timeout)

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model sonnet-5-5", "mode plan", "thought_level low", "say go on"), host.told)
    }

    /** The chip says Plan and the computer says bypass. The reader sends. */
    private suspend fun TestScope.sendsWhilePlanIsShown(host: PicksHost) {
        assertEquals("plan", host.shown.mode)

        val held = assertIs<ReopenResult.Failed>(host.type("go on"))
        runCurrent()

        assertTrue(host.link.sentPrompts.isEmpty(), "nothing goes out in a mode nobody saw")
        assertEquals("This chat's mode has changed. Check it, then try again.", held.message)
        assertEquals("bypassPermissions", host.shown.mode)

        assertIs<ReopenResult.AlreadyLive>(host.type("go on"))
        runCurrent()
        assertEquals("say go on", host.told.last())
    }

    private val words = Fixtures.wire(
        """{"sid":"${Fixtures.CHAT}","seq":5,"type":"message_chunk","payload":{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"text","text":"done"}}}""",
    )

    private fun bypassHost(scope: CoroutineScope) =
        PicksHost(scope).apply { modes = listOf("default", "plan", "acceptEdits", "bypassPermissions") }

    @Test
    fun `a message does not go out in a mode that never asks while the chip says plan`() = runTest(UnconfinedTestDispatcher()) {
        val host = bypassHost(backgroundScope)
        host.showed(before)
        host.recorded(before.copy(mode = "bypassPermissions"))

        sendsWhilePlanIsShown(host)
    }

    @Test
    fun `nor when the computer started its log over without a word on the mode`() = runTest(UnconfinedTestDispatcher()) {
        val host = bypassHost(backgroundScope)
        host.showed(before)
        host.domain.transcript.open(host.chat)
        host.sendsPages = false
        host.startsItsLogOver(before.copy(mode = "bypassPermissions"), words)
        runCurrent()
        host.sendsPages = true

        sendsWhilePlanIsShown(host)
    }

    @Test
    fun `a log that starts over without a word on the mode has the phone ask for it`() = runTest(UnconfinedTestDispatcher()) {
        val now = Running("sonnet-5-5", "medium", "bypassPermissions")
        for (namesTheEffort in listOf(false, true)) {
            val host = bypassHost(backgroundScope)
            host.showed(before)
            host.domain.transcript.open(host.chat)
            val effort = host.changed(SessionEvent.ConfigOptionsUpdated(host.agent, host.chat, host.options(now)))

            host.startsItsLogOver(now, *listOfNotNull(effort.takeIf { namesTheEffort }, words).toTypedArray())
            runCurrent()

            assertEquals(now, host.shown, "the log names the effort: $namesTheEffort")
        }
    }

    @Test
    fun `the reason comes along when the agent does not open the chat`() = runTest(UnconfinedTestDispatcher()) {
        val host = bypassHost(backgroundScope)
        host.showed(before)
        host.recorded(before.copy(mode = "bypassPermissions"))
        host.link.refuse(WsRequestType.ResumeSession, "acp_error", "Session not found.")

        assertEquals("Session not found. This chat's mode has changed.", assertIs<ReopenResult.Failed>(host.type("go on")).message)
        assertEquals("bypassPermissions", host.shown.mode)
    }

    @Test
    fun `a page read later shows the mode of another device in the chip`() = runTest(UnconfinedTestDispatcher()) {
        val host = bypassHost(backgroundScope)
        host.showed(before)
        host.recorded(before.copy(mode = "bypassPermissions"))

        host.phoneReadsAPage()

        assertEquals("bypassPermissions", host.shown.mode)
        assertIs<ReopenResult.Reopened>(host.type("go on"))
        runCurrent()
        assertEquals("say go on", host.told.last())
    }

    @Test
    fun `a log that starts over shows its mode in the chip`() = runTest(UnconfinedTestDispatcher()) {
        val host = bypassHost(backgroundScope)
        host.showed(before)
        host.domain.transcript.open(host.chat)

        host.sendsPages = false
        host.startsItsLogOver(
            before.copy(mode = "bypassPermissions"),
            host.changed(SessionEvent.ModeUpdated(host.agent, host.chat, "bypassPermissions")),
        )
        runCurrent()

        assertEquals("bypassPermissions", host.shown.mode)
    }

    @Test
    fun `an agent that takes the mode and stays in its own gets no message`() = runTest(UnconfinedTestDispatcher()) {
        for (says in Says.entries) {
            val host = PicksHost(backgroundScope)
            host.showed(before)
            host.staysInItsMode = true
            host.says = says

            assertEquals("Fake Longrun did not switch to the mode shown.", assertIs<ReopenResult.Failed>(host.type("go on"), "$says").message)
            runCurrent()

            assertTrue(host.link.sentPrompts.isEmpty())
            assertEquals("default", host.shown.mode, "$says")
        }
    }

    @Test
    fun `the effort is judged by what the model of the chat offers`() = runTest(UnconfinedTestDispatcher()) {
        for (says in Says.entries) {
            val host = PicksHost(backgroundScope)
            host.efforts = mapOf("opus-5-5" to listOf("high"), "sonnet-5-5" to listOf("low", "medium"))
            host.showed(before)
            host.says = says

            assertIs<ReopenResult.Reopened>(host.type("go on"), "$says")
            runCurrent()

            assertEquals(listOf("model sonnet-5-5", "mode plan", "thought_level low", "say go on"), host.told, "$says")
            assertEquals(before, host.shown)
        }
    }

    @Test
    fun `an agent that does not answer is asked once`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.link.failWith(WsRequestType.SetModel, RequestFailure.Timeout)

        val opened = assertIs<ReopenResult.Failed>(host.type("go on"))
        runCurrent()

        assertEquals("Fake Longrun did not switch to the model shown. The computer did not answer in time.", opened.message)
        assertEquals(listOf("model sonnet-5-5"), host.told)
        assertEquals(Running(), host.shown)
    }

    @Test
    fun `an agent that says nothing about itself is told everything`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.saysNothing = true

        host.type("go on")
        runCurrent()

        assertEquals(listOf("model sonnet-5-5", "mode plan", "thought_level low", "say go on"), host.told)
    }

    @Test
    fun `a chat whose agent is there is told nothing`() = runTest(UnconfinedTestDispatcher()) {
        val host = PicksHost(backgroundScope)
        host.showed(before)
        host.runs()

        assertIs<ReopenResult.AlreadyLive>(host.type("go on"))
        runCurrent()

        assertEquals(listOf("say go on"), host.told)
        assertTrue(host.link.callsOf(WsRequestType.SpawnAgent).isEmpty())
    }
}

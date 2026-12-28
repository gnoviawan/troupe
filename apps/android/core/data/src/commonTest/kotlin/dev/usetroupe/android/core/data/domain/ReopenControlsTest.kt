package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.WsRequestType
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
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
        host.showed(before)
        host.recorded(Running("haiku-5-5", "medium", "acceptEdits"))

        host.type("go on")
        runCurrent()

        assertEquals(Running("haiku-5-5", "medium", "acceptEdits"), host.now)
        assertEquals(host.now, host.shown)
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

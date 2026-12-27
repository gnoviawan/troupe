package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.ChatActivityDelta
import dev.usetroupe.android.core.model.ChatActivityState
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsWatchName
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * An agent that writes after its turn ended (a background command finished) works outside a turn.
 * The chat reads as working only while the host says so, also when the live `agent_working` that
 * ends it never reached this phone.
 */
class WorkAfterTurnTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)

    private class Opened(val link: FakeHostLink, val model: StateFlow<TranscriptModel>)

    private suspend fun TestScope.openAfterTurn(): Opened {
        val link = FakeHostLink()
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        runCurrent()
        link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(ChatActivityState(emptyMap())))
        val model = domain.transcript.open(chat)
        runCurrent()
        val stream = link.stream(chat.value)
        stream.event(Fixtures.at(Fixtures.USER_PROMPT))
        stream.event(Fixtures.at(Fixtures.PROMPT_COMPLETE))
        runCurrent()
        return Opened(link, model)
    }

    private suspend fun Opened.hostBusy(busy: Boolean) = link.watchFlow(WsWatchName.ChatActivity).emit(
        WatchUpdate.ChatActivityChanged(ChatActivityDelta(sessionId = chat, busy = busy, needsYou = false, unread = false)),
    )

    private suspend fun Opened.writesLate(seq: Long) = link.stream(chat.value).event(
        seq,
        Fixtures.typed(
            WsEventType.MessageChunk,
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","role":"agent","content":{"type":"text","text":"The build is done."}}""",
        ),
    )

    private fun working(value: Boolean): SessionEvent = Fixtures.typed(
        WsEventType.AgentWorking,
        """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","working":$value}""",
    )

    @Test
    fun `text after the turn is work until the host says it ended`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openAfterTurn()
        assertFalse(opened.model.value.busy)

        opened.link.stream(chat.value).event(0, working(true))
        opened.hostBusy(true)
        opened.writesLate(30)
        runCurrent()
        assertTrue(opened.model.value.busy)

        opened.link.stream(chat.value).event(0, working(false))
        opened.hostBusy(false)
        runCurrent()
        assertFalse(opened.model.value.busy)
        assertEquals(RunState.Idle, opened.model.value.runState)
    }

    @Test
    fun `the end of the work is not missed when the phone was away for it`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openAfterTurn()
        opened.link.stream(chat.value).event(0, working(true))
        opened.hostBusy(true)
        opened.writesLate(30)
        runCurrent()

        // Back online: the watch sends its whole state again, and no `agent_working` is replayed.
        opened.link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(ChatActivityState(emptyMap())))
        runCurrent()
        assertFalse(opened.model.value.busy)
    }

    @Test
    fun `text replayed into an idle chat does not make it work`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openAfterTurn()
        opened.writesLate(30)
        runCurrent()
        assertFalse(opened.model.value.busy)
    }

    @Test
    fun `an open turn stays open whatever the activity watch says`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openAfterTurn()
        opened.link.stream(chat.value).event(
            40,
            Fixtures.typed(
                WsEventType.UserPrompt,
                """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","turnId":"turn-next","content":[{"type":"text","text":"Again"}]}""",
            ),
        )
        runCurrent()
        opened.hostBusy(false)
        runCurrent()
        assertTrue(opened.model.value.busy)
    }
}

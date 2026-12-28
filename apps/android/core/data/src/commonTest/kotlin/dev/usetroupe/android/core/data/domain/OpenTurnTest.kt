package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.ChatActivityDelta
import dev.usetroupe.android.core.model.ChatActivityRecord
import dev.usetroupe.android.core.model.ChatActivityState
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * A turn this phone did not see start. Two words of the host say that it runs: `turnActive` in the history page, and
 * `busy` in the activity watch. Its end is `prompt_complete`, or the watch when that says idle.
 */
class OpenTurnTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)

    /** A page that ends inside the turn `t-open`. */
    private val inTheTurn = Fixtures.HISTORY_WHOLE.replace("user:seq-3", "turn:t-open").replace("\"turnActive\":false", "\"turnActive\":true")

    private inner class Phone(private val scope: TestScope, page: String) {
        val link = FakeHostLink().apply { respond(WsRequestType.GetSessionPayloadTail, Fixtures.history(page)) }
        private val domain = HostDomain(link, scope.backgroundScope, "host-fixture", compute = UnconfinedTestDispatcher(scope.testScheduler))

        suspend fun open(): StateFlow<TranscriptModel> = domain.transcript.open(chat).also { scope.runCurrent() }

        /** The watch sends its whole state, as it does after every connect. */
        suspend fun hostSays(busy: Boolean) {
            val records = if (busy) mapOf(chat.value to ChatActivityRecord(busy = true, needsYou = false, unread = false)) else emptyMap()
            link.watchFlow(WsWatchName.ChatActivity).emit(WatchUpdate.ChatActivity(ChatActivityState(records)))
            scope.runCurrent()
        }

        suspend fun hostChanges(busy: Boolean) {
            link.watchFlow(WsWatchName.ChatActivity).emit(
                WatchUpdate.ChatActivityChanged(ChatActivityDelta(sessionId = chat, busy = busy, needsYou = false, unread = false)),
            )
            scope.runCurrent()
        }

        suspend fun turnEnds(turn: String) {
            val end = """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","stopReason":"end_turn","turnId":"$turn"}"""
            link.stream(chat.value).event(63, Fixtures.typed(WsEventType.PromptComplete, end))
            scope.runCurrent()
        }

        fun agentAsks() {
            link.stream(chat.value).pending.value = listOf(Fixtures.at(Fixtures.PERMISSION_REQUEST).second as SessionEvent.PermissionRequested)
            scope.runCurrent()
        }
    }

    private fun phone(page: String, test: suspend Phone.() -> Unit) = runTest(UnconfinedTestDispatcher()) {
        Phone(this, page).apply { runCurrent() }.test()
    }

    @Test
    fun `a chat opened while it works has its last turn open until the end that comes`() = phone(inTheTurn) {
        hostSays(busy = true)
        val model = open()
        assertTrue(model.value.busy)
        assertEquals(TurnState.Running, model.value.lastTurn?.state)

        turnEnds("t-open")
        hostChanges(busy = false)
        assertFalse(model.value.busy)
        assertEquals(TurnState.Complete, model.value.lastTurn?.state)
    }

    @Test
    fun `the end is there when the activity watch says it first`() = phone(inTheTurn) {
        hostSays(busy = true)
        val model = open()
        hostChanges(busy = false)
        turnEnds("t-open")
        assertFalse(model.value.busy)
    }

    @Test
    fun `after the app was killed the page says that the turn runs before the watch does`() = phone(inTheTurn) {
        val model = open()
        assertEquals(TurnId("t-open"), model.value.openTurn)
        assertTrue(model.value.busy)

        hostSays(busy = true)
        assertTrue(model.value.busy)
    }

    @Test
    fun `a computer without the activity watch ends the turn with its event`() = phone(inTheTurn) {
        val model = open()
        turnEnds("t-open")
        assertFalse(model.value.busy)
        assertNull(model.value.openTurn)
    }

    @Test
    fun `a page read before the end does not open the turn again after the computer said idle`() = phone(inTheTurn) {
        hostSays(busy = false)
        assertFalse(open().value.busy)
    }

    @Test
    fun `a turn that a crash left open is over once the computer says that nothing works`() = phone(inTheTurn) {
        val model = open()
        assertTrue(model.value.busy)
        hostSays(busy = false)
        assertFalse(model.value.busy)
    }

    @Test
    fun `a turn that began while the phone was away is open after the reconnect`() = phone(Fixtures.HISTORY_WHOLE) {
        hostSays(busy = false)
        val model = open()
        assertFalse(model.value.busy)

        hostSays(busy = true)
        assertTrue(model.value.busy)
        hostSays(busy = false)
        assertFalse(model.value.busy)
        assertEquals(RunState.Idle, model.value.runState)
    }

    @Test
    fun `a chat that waits for an answer is open and says that it waits`() = phone(inTheTurn) {
        hostSays(busy = true)
        val model = open()
        assertFalse(model.value.waitsForAnswer)

        agentAsks()
        assertTrue(model.value.waitsForAnswer)
        assertTrue(model.value.busy)
    }

    @Test
    fun `a chat that asks although nothing works on it only waits`() = phone(Fixtures.HISTORY_WHOLE) {
        hostSays(busy = false)
        val model = open()
        agentAsks()
        assertEquals(RunState.NeedsInput, model.value.runState)
        assertFalse(model.value.busy)
    }
}

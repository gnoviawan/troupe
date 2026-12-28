package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.net.ws.SessionUpdate
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

/**
 * A permission the host still holds when the chat opens (the subscribe reply's
 * `pendingPermissions`) reaches the chat's card even though the log does not carry it, and leaves
 * when it is answered, when the turn ends, or when the host's list drops it.
 */
class RestoredPermissionTest : PlatformTest() {
    private val chat = SessionId(Fixtures.CHAT)
    private val asked = Fixtures.at(Fixtures.PERMISSION_REQUEST).second as SessionEvent.PermissionRequested

    private class Opened(val link: FakeHostLink, val domain: HostDomain, val model: StateFlow<TranscriptModel>)

    private suspend fun TestScope.openWaiting(): Opened {
        val link = FakeHostLink()
        val domain = HostDomain(link, backgroundScope, "host-fixture")
        val model = domain.transcript.open(chat)
        runCurrent()
        link.stream(chat.value).pending.value = listOf(asked)
        runCurrent()
        return Opened(link, domain, model)
    }

    @Test
    fun `a permission pending before the chat opened shows its card`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()

        val card = opened.model.value.pendingPermissions.single()
        assertEquals("perm-fixture", card.requestId)
        assertEquals("npm test -- auth", card.title)
        assertEquals(listOf("reject-once", "allow-always", "allow-once"), card.options.map { it.optionId })
        assertEquals(RunState.NeedsInput, opened.model.value.runState)
    }

    @Test
    fun `an answer takes the restored card down`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()

        val resolved = Fixtures.typed(
            WsEventType.PermissionResolved,
            """{"agentId":"${Fixtures.AGENT}","sessionId":"${Fixtures.CHAT}","requestId":"perm-fixture","answeredBy":"claude-code"}""",
        )
        opened.link.stream(chat.value).event(30, resolved)
        runCurrent()

        assertTrue(opened.model.value.pendingPermissions.isEmpty())
    }

    @Test
    fun `a cancelled turn takes the restored card down`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()

        opened.link.stream(chat.value).event(Fixtures.at(Fixtures.PROMPT_COMPLETE))
        runCurrent()

        assertTrue(opened.model.value.pendingPermissions.isEmpty())
    }

    @Test
    fun `the host's list dropping the request takes the card down`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()

        opened.link.stream(chat.value).pending.value = emptyList()
        runCurrent()

        assertTrue(opened.model.value.pendingPermissions.isEmpty())
    }

    @Test
    fun `an answer the host no longer waits for takes the card down`() = runTest(UnconfinedTestDispatcher()) {
        for (code in listOf("already_resolved", "stale", "duplicate")) {
            for (inLog in listOf(false, true)) {
                val opened = openWaiting()
                if (inLog) opened.link.stream(chat.value).event(Fixtures.at(Fixtures.PERMISSION_REQUEST))
                opened.link.refuse(WsRequestType.RespondPermission, code)

                val result = opened.domain.actions.answerPermission("perm-fixture", AgentId(Fixtures.AGENT), "allow-once")
                runCurrent()

                assertEquals(PermissionResult.AlreadyResolved, result, code)
                assertTrue(opened.model.value.pendingPermissions.isEmpty(), "$code, in the log: $inLog")
            }
        }
    }

    @Test
    fun `an answer that was refused keeps the card`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()
        opened.link.refuse(WsRequestType.RespondPermission, "forbidden", "This device can only look.")

        val result = opened.domain.actions.answerPermission("perm-fixture", AgentId(Fixtures.AGENT), "allow-once")
        runCurrent()

        assertEquals(PermissionResult.Failed("forbidden", "This device can only look."), result)
        assertEquals(listOf("perm-fixture"), opened.model.value.pendingPermissions.map { it.requestId })
    }

    @Test
    fun `a turn end in the replay does not take a request of the next turn along`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()

        opened.link.stream(chat.value).event(Fixtures.at(Fixtures.PROMPT_COMPLETE))
        opened.link.stream(chat.value).push(SessionUpdate.CaughtUp(listOf(asked)))
        runCurrent()

        assertEquals(listOf("perm-fixture"), opened.model.value.pendingPermissions.map { it.requestId })
    }

    @Test
    fun `a request the log also carries shows one card`() = runTest(UnconfinedTestDispatcher()) {
        val opened = openWaiting()

        opened.link.stream(chat.value).event(Fixtures.at(Fixtures.PERMISSION_REQUEST))
        runCurrent()

        assertEquals(listOf("perm-fixture"), opened.model.value.pendingPermissions.map { it.requestId })
    }
}

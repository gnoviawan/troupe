package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.SessionId
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** What waits in a chat that somebody is subscribed to. */
@OptIn(ExperimentalCoroutinesApi::class)
class WaitingPermissionsTest {
    private val sid = "sess-b9ac9edb"

    /** Fixture `ws-event.json` `permission_request` payload, cut to what is read here. */
    private val request =
        """{"agentId":"${FakeHost.AGENT}","sessionId":"$sid","requestId":"req-1","toolCall":{"toolCallId":"tool-1"},"options":[]}"""

    @Test
    fun an_empty_list_is_not_an_answer_before_the_host_replied() = runTest {
        val host = FakeHost()
        var reply: (() -> Unit)? = null
        host.handlers["subscribe"] = { c, r ->
            reply = {
                c.ok(
                    r.id,
                    """{"sessionId":"$sid","replayed":0,"logEpoch":"${host.logEpoch}","headSeq":0,""" +
                        """"pendingPermissions":[$request],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[]}""",
                )
            }
        }
        val h = Harness(this, host).start()
        assertEquals("nobody is subscribed", null, h.connection.waitingPermissions(SessionId(sid)))

        val subscription = async { h.connection.subscribe(SessionId(sid)) }
        h.settle()
        val waiting = async { h.connection.waitingPermissions(SessionId(sid)) }
        h.settle()
        assertFalse("the host has not said what waits", waiting.isCompleted)

        checkNotNull(reply)()
        h.settle()
        assertEquals(listOf("req-1"), waiting.await()?.map { it.requestId })
        subscription.await().close()
        h.finish()
    }

    @Test
    fun a_look_into_an_open_chat_leaves_its_subscription_alone() = runTest {
        val host = FakeHost()
        val h = Harness(this, host).start()
        val chat = async { h.connection.subscribe(SessionId(sid)) }
        h.settle()
        var ended = false
        backgroundScope.launch {
            chat.await().updates.collect {}
            ended = true
        }
        val look = async { h.connection.subscribeIfFree(SessionId(sid)) }
        h.settle()
        assertEquals(null, look.await())
        assertFalse("the chat still hears its computer", ended)

        chat.await().close()
        h.settle()
        val alone = async { h.connection.subscribeIfFree(SessionId(sid)) }
        h.settle()
        assertEquals(SessionId(sid), alone.await()?.sessionId)
        alone.await()?.close()
        h.finish()
    }
}

package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.SessionId
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The `subscribe` reply's open install requests reach the stream typed; no replay carries them. */
@OptIn(ExperimentalCoroutinesApi::class)
class PendingInstallsTest {
    private val sid = "sess-b9ac9edb"

    /** Fixture `handwritten.json` `mcp_install_request` payload. */
    private val install =
        """{"agentId":"${FakeHost.AGENT}","sessionId":"$sid","requestId":"mcp-install-fixture","name":"fixture-server","title":"Fixture server",""" +
            """"transport":"stdio","form":{"source":{"kind":"catalog","name":"io.example/fixture"},"choice":null,"title":"Fixture server","fields":[]},""" +
            """"consent":null,"planId":"plan-fixture","launchDigest":"sha256-fixture"}"""

    @Test
    fun the_open_requests_follow_the_replayed_events() = runTest {
        val host = FakeHost()
        host.append(sid, 1, FakeHost.userPrompt(sid, 1))
        host.handlers["subscribe"] = { c, r ->
            host.logs[sid].orEmpty().forEach { c.push(it.second) }
            c.ok(
                r.id,
                """{"sessionId":"$sid","replayed":1,"logEpoch":"${host.logEpoch}","headSeq":1,""" +
                    """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[$install]}""",
            )
        }
        val h = Harness(this, host).start()
        val subscription = async { h.connection.subscribe(SessionId(sid), SessionCursor(host.logEpoch, lastSeq = 0)) }
        h.settle()
        val updates = mutableListOf<SessionUpdate>()
        backgroundScope.launch { subscription.await().updates.collect { updates += it } }
        h.settle()

        val pending = updates.filterIsInstance<SessionUpdate.PendingInstalls>().single()
        assertEquals(listOf("mcp-install-fixture"), pending.installs.map { it.requestId })
        assertTrue("the list comes after the replay, got $updates", updates.indexOf(pending) > updates.indexOfLast { it is SessionUpdate.Event })
        h.finish()
    }
}

package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

/** The `subscribe` reply's open install requests reach the stream typed; no replay carries them. */
@OptIn(ExperimentalCoroutinesApi::class)
class PendingInstallsTest {
    private val sid = "sess-b9ac9edb"

    /** Fixture `handwritten.json` `mcp_install_request` payload. */
    private fun install(id: String) =
        """{"agentId":"${FakeHost.AGENT}","sessionId":"$sid","requestId":"$id","name":"fixture-server","title":"Fixture server",""" +
            """"transport":"stdio","form":{"source":{"kind":"catalog","name":"io.example/fixture"},"choice":null,"title":"Fixture server","fields":[]},""" +
            """"consent":null,"planId":"plan-fixture","launchDigest":"sha256-fixture"}"""

    @Test
    fun the_open_requests_come_before_one_that_overtook_the_reply() = runTest {
        val host = FakeHost()
        host.append(sid, 1, FakeHost.userPrompt(sid, 1))
        host.handlers["subscribe"] = { c, r ->
            host.logs[sid].orEmpty().forEach { c.push(it.second) }
            c.push("""{"sid":"$sid","seq":2,"type":"mcp_install_request","payload":${install("late")}}""")
            c.ok(
                r.id,
                """{"sessionId":"$sid","replayed":1,"logEpoch":"${host.logEpoch}","headSeq":1,""" +
                    """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[${install("open")}]}""",
            )
        }
        val h = Harness(this, host).start()
        val subscription = async { h.connection.subscribe(SessionId(sid), SessionCursor(host.logEpoch, lastSeq = 0)) }
        h.settle()
        val updates = mutableListOf<SessionUpdate>()
        backgroundScope.launch { subscription.await().updates.collect { updates += it } }
        h.settle()

        assertEquals(listOf(listOf("open"), "late"), updates.mapNotNull(::what))
        h.finish()
    }

    /** A turn that ends takes its requests along, so an old end must not come after the list. */
    @Test
    fun the_open_requests_come_after_the_replay() = runTest {
        val host = FakeHost()
        host.handlers["subscribe"] = { c, r ->
            c.push("""{"sid":"$sid","seq":1,"type":"prompt_complete","payload":{"agentId":"${FakeHost.AGENT}","sessionId":"$sid","turnId":"turn-1","stopReason":"end_turn"}}""")
            c.push("""{"sid":"$sid","seq":2,"type":"mcp_install_request","payload":${install("late")}}""")
            c.ok(r.id, """{"sessionId":"$sid","replayed":1,"logEpoch":"${host.logEpoch}","headSeq":1,"pendingMcpInstalls":[${install("open")}]}""")
        }
        val h = Harness(this, host).start()
        val subscription = async { h.connection.subscribe(SessionId(sid), SessionCursor(host.logEpoch, lastSeq = 0)) }
        h.settle()
        val updates = mutableListOf<SessionUpdate>()
        backgroundScope.launch { subscription.await().updates.collect { updates += it } }
        h.settle()

        assertEquals(listOf("turn end", listOf("open"), "late"), updates.mapNotNull(::what))
        h.finish()
    }

    private fun what(update: SessionUpdate): Any? = when (update) {
        is SessionUpdate.PendingInstalls -> update.installs.map { it.requestId }
        is SessionUpdate.Event -> when (val event = update.event) {
            is SessionEvent.InstallRequested -> event.requestId
            is SessionEvent.PromptCompleted -> "turn end"
            else -> null
        }
        else -> null
    }
}

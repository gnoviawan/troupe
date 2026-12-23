package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.ElicitationFieldKind
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.longOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The `subscribe` reply's unanswered elicitations reach the stream typed, after the replay they cover. */
@OptIn(ExperimentalCoroutinesApi::class)
class PendingElicitationsTest {
    private val sid = "sess-b9ac9edb"

    /** Fixture `ws-event.json` `elicitation_request` payload, trimmed to one field. */
    private fun elicitation(id: String) =
        """{"agentId":"${FakeHost.AGENT}","sessionId":"$sid","requestId":"$id","mode":"form","message":"Name the branch to test",""" +
            """"fields":[{"name":"branch","kind":"string","required":true,"options":[]}],"allowOther":false}"""

    @Test
    fun the_pending_list_follows_the_replayed_events() = runTest {
        val host = FakeHost()
        host.append(sid, 1, FakeHost.userPrompt(sid, 1))
        host.append(sid, 2, """{"sid":"$sid","seq":2,"type":"elicitation_request","payload":${elicitation("elicit-answered")}}""")
        host.append(sid, 3, """{"sid":"$sid","seq":3,"type":"elicitation_request","payload":${elicitation("elicit-open")}}""")
        host.handlers["subscribe"] = { c, r ->
            val lastSeq = (r.payload.jsonObject["lastSeq"] as? JsonPrimitive)?.longOrNull ?: 0
            host.logs[sid].orEmpty().filter { it.first > lastSeq }.forEach { c.push(it.second) }
            // Fixture `ws-reply.json` `subscribe`, with the one elicitation still waiting.
            c.ok(
                r.id,
                """{"sessionId":"$sid","replayed":2,"logEpoch":"${host.logEpoch}","headSeq":3,""" +
                    """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[${elicitation("elicit-open")}],"pendingMcpInstalls":[]}""",
            )
        }
        val h = Harness(this, host).start()
        val subscription = async { h.connection.subscribe(SessionId(sid), SessionCursor(host.logEpoch, lastSeq = 1)) }
        h.settle()
        val updates = mutableListOf<SessionUpdate>()
        backgroundScope.launch { subscription.await().updates.collect { updates += it } }
        h.settle()

        val replayed = updates.filterIsInstance<SessionUpdate.Event>().map { (it.event as SessionEvent.ElicitationRequested).requestId }
        assertEquals(listOf("elicit-answered", "elicit-open"), replayed)
        val pending = updates.filterIsInstance<SessionUpdate.PendingElicitations>().single()
        assertTrue("the list comes after the replay, got $updates", updates.indexOf(pending) > updates.indexOfLast { it is SessionUpdate.Event })
        assertEquals(listOf("elicit-open"), pending.elicitations.map { it.requestId })
        assertEquals(ElicitationFieldKind.Text, pending.elicitations.single().fields.single().kind)
        assertEquals(3L, pending.headSeq)
        h.finish()
    }
}

package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsRequest
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Cursor subscribe, dedupe, gap/stale recovery and priority resubscribe (protocol.md §4.1-4.5). */
@OptIn(ExperimentalCoroutinesApi::class)
class SessionsTest {
    private val s1 = "sess-b9ac9edb"

    private class Collected(val subscription: SessionSubscription) {
        val updates = mutableListOf<SessionUpdate>()
        val seqs: List<Long> get() = updates.filterIsInstance<SessionUpdate.Event>().map { it.seq }
    }

    private suspend fun TestScope.open(h: Harness, sid: String, cursor: SessionCursor?): Collected {
        val sub = async { h.connection.subscribe(SessionId(sid), cursor) }
        h.settle()
        val collected = Collected(sub.await())
        backgroundScope.launch { collected.subscription.updates.collect { collected.updates += it } }
        h.settle()
        return collected
    }

    private fun FakeHost.seed(sid: String, upTo: Long) {
        append(sid, 1, FakeHost.userPrompt(sid, 1))
        for (seq in 2..upTo) append(sid, seq, FakeHost.chunk(sid, seq))
    }

    private fun WsRequest.lastSeq(): Long? = (payload.jsonObject["lastSeq"] as? JsonPrimitive)?.longOrNull

    @Test
    fun subscribe_replays_after_the_cursor_then_streams_live_and_drops_duplicates() = runTest {
        val host = FakeHost().apply { seed(s1, 4) }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 2))

        val request = host.requests("subscribe").single()
        assertEquals(2L, request.lastSeq())
        assertEquals(host.logEpoch, request.payload.jsonObject["logEpoch"]!!.jsonPrimitive.content)
        assertEquals("replay arrives before the reply and is applied after it", listOf(3L, 4L), c.seqs)
        assertTrue("caught up comes after the replay, got ${c.updates}", c.updates.last() is SessionUpdate.CaughtUp)
        assertEquals(SessionCursor(host.logEpoch, lastSeq = 4, headSeq = 4), c.subscription.cursor.value)

        h.conn().push(FakeHost.chunk(s1, 4))
        h.conn().push(FakeHost.chunk(s1, 5))
        h.settle()
        assertEquals(listOf(3L, 4L, 5L), c.seqs)
        assertTrue((c.updates.last() as SessionUpdate.Event).event is SessionEvent.MessageChunk)
        h.finish()
    }

    @Test
    fun subscribe_without_a_cursor_is_live_only_and_the_next_reconnect_replays_from_the_head() = runTest {
        val host = FakeHost().apply { seed(s1, 3) }
        val h = Harness(this, host).start()
        val c = open(h, s1, null)
        assertNull(host.requests("subscribe").single().lastSeq())
        assertEquals(emptyList<Long>(), c.seqs)
        assertEquals(3L, c.subscription.cursor.value.lastSeq)

        h.conn().close(1001, "going away")
        host.append(s1, 4, FakeHost.chunk(s1, 4))
        h.settle(1_000)
        h.connected()
        assertEquals(3L, host.requests("subscribe").last().lastSeq())
        assertEquals(listOf(4L), c.seqs)
        h.finish()
    }

    @Test
    fun a_live_gap_runs_snapshot_recovery_and_replaces_the_transcript() = runTest {
        val host = FakeHost().apply { seed(s1, 3) }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 3))
        host.append(s1, 4, FakeHost.chunk(s1, 4))
        host.append(s1, 5, FakeHost.chunk(s1, 5))
        h.conn().push(FakeHost.chunk(s1, 5))
        h.settle()

        assertEquals(1, host.requests("recover_session_snapshot").size)
        val reset = c.updates.filterIsInstance<SessionUpdate.Reset>().single()
        assertEquals(5, reset.events.size)
        assertEquals(SessionCursor(host.logEpoch, lastSeq = 5, headSeq = 5), c.subscription.cursor.value)
        assertTrue("the held gap event is a duplicate after the snapshot", c.seqs.isEmpty())

        h.conn().push(FakeHost.chunk(s1, 6))
        h.settle()
        assertEquals(listOf(6L), c.seqs)
        h.finish()
    }

    @Test
    fun a_gap_frame_recovers_the_session() = runTest {
        val host = FakeHost().apply { seed(s1, 2) }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 2))
        h.conn().push("""{"type":"gap","sid":"$s1"}""")
        h.settle()
        assertEquals(1, host.requests("recover_session_snapshot").size)
        assertEquals(1, c.updates.filterIsInstance<SessionUpdate.Reset>().size)
        h.finish()
    }

    @Test
    fun stale_and_a_changed_epoch_both_recover() = runTest {
        val host = FakeHost().apply { seed(s1, 3) }
        host.handlers["subscribe"] = { c, r -> c.err(r.id, "stale") }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 9))
        assertEquals(1, host.requests("recover_session_snapshot").size)
        assertEquals(SessionCursor(host.logEpoch, 3, 3), c.subscription.cursor.value)
        h.finish()

        val host2 = FakeHost().apply { seed(s1, 3) }
        val h2 = Harness(this, host2).start()
        val c2 = open(h2, s1, SessionCursor("old-epoch", lastSeq = 2))
        assertEquals(1, host2.requests("recover_session_snapshot").size)
        assertEquals(SessionCursor(host2.logEpoch, 3, 3), c2.subscription.cursor.value)
        h2.finish()
    }

    @Test
    fun a_cursor_without_an_epoch_recovers_instead_of_subscribing() = runTest {
        val host = FakeHost().apply { seed(s1, 3) }
        val h = Harness(this, host).start()
        open(h, s1, SessionCursor(null, lastSeq = 2))
        assertTrue(host.requests("subscribe").isEmpty())
        assertEquals(1, host.requests("recover_session_snapshot").size)
        h.finish()
    }

    @Test
    fun not_found_ends_the_subscription() = runTest {
        val host = FakeHost()
        host.handlers["subscribe"] = { c, r -> c.err(r.id, "not_found") }
        val h = Harness(this, host).start()
        val c = open(h, s1, null)
        assertEquals(listOf<SessionUpdate>(SessionUpdate.Gone), c.updates)
        h.finish()
    }

    @Test
    fun prompt_complete_is_deduplicated_by_turn() = runTest {
        val host = FakeHost().apply { seed(s1, 2) }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 2))
        h.conn().push(FakeHost.promptComplete(s1, 3, "turn-a"))
        h.conn().push(FakeHost.promptComplete(s1, 4, "turn-a"))
        h.conn().push(FakeHost.chunk(s1, 5))
        h.settle()
        assertEquals("the duplicate is dropped but the cursor advances", listOf(3L, 5L), c.seqs)
        assertEquals(5L, c.subscription.cursor.value.lastSeq)
        h.finish()
    }

    @Test
    fun pending_permissions_come_from_the_subscribe_reply_and_resolve_live() = runTest {
        val host = FakeHost().apply { seed(s1, 2) }
        host.handlers["subscribe"] = { c, r ->
            host.subscribe(c, r, pendingPermissions = "[${FakeHost.permissionPayload(s1, "perm-1")}]")
        }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 2))
        assertEquals(listOf("perm-1"), c.subscription.pendingPermissions.value.map { it.requestId })

        // Permission cards are not in the durable log: seq 0 is delivered as it comes.
        h.conn().push("""{"sid":"$s1","seq":0,"type":"permission_request","payload":${FakeHost.permissionPayload(s1, "perm-2")}}""")
        h.settle()
        assertEquals(listOf("perm-1", "perm-2"), c.subscription.pendingPermissions.value.map { it.requestId })

        h.conn().push(FakeHost.permissionResolved(s1, 3, "perm-1"))
        h.settle()
        assertEquals(listOf("perm-2"), c.subscription.pendingPermissions.value.map { it.requestId })
        h.finish()
    }

    @Test
    fun a_turn_that_ends_takes_its_pending_permission_along_but_one_in_the_replay_does_not() = runTest {
        val host = FakeHost()
        host.append(s1, 1, FakeHost.userPrompt(s1, 1))
        host.append(s1, 2, FakeHost.promptComplete(s1, 2, turnId = "turn-old"))
        host.handlers["subscribe"] = { c, r ->
            host.subscribe(c, r, pendingPermissions = "[${FakeHost.permissionPayload(s1, "perm-1")}]")
        }
        val h = Harness(this, host).start()
        val c = open(h, s1, SessionCursor(host.logEpoch, lastSeq = 0))
        assertEquals(listOf("perm-1"), c.subscription.pendingPermissions.value.map { it.requestId })

        h.conn().push(FakeHost.promptComplete(s1, 3, turnId = "turn-new"))
        h.settle()
        assertTrue(c.subscription.pendingPermissions.value.isEmpty())
        h.finish()
    }

    @Test
    fun reconnect_resubscribes_priority_sessions_first_and_reports_connected_before_the_rest() = runTest {
        val host = FakeHost()
        val ids = listOf("sess-a", "sess-b", "sess-c", "sess-d")
        ids.forEach { host.seed(it, 2) }
        val h = Harness(this, host).start()
        val collected = ids.map { open(h, it, SessionCursor(host.logEpoch, lastSeq = 2)) }
        h.connection.setResubscribePriority(listOf(SessionId("sess-c"), SessionId("sess-a")))

        // The background pass waits on sess-b's reply until the test releases it.
        val held = mutableListOf<() -> Unit>()
        host.handlers["subscribe"] = { c, r ->
            val sid = r.payload.jsonObject["sessionId"]!!.jsonPrimitive.content
            if (sid == "sess-b") held += { host.subscribe(c, r) } else host.subscribe(c, r)
        }
        h.conn().close(1001, "going away")
        h.settle(1_000)

        val order = host.connections[1].requests.filter { it.type.value == "subscribe" }
            .map { it.payload.jsonObject["sessionId"]!!.jsonPrimitive.content }
        assertEquals(listOf("sess-c", "sess-a", "sess-b"), order)
        h.connected()

        held.single().invoke()
        h.settle()
        val after = host.connections[1].requests.filter { it.type.value == "subscribe" }
            .map { it.payload.jsonObject["sessionId"]!!.jsonPrimitive.content }
        assertEquals(listOf("sess-c", "sess-a", "sess-b", "sess-d"), after)
        assertEquals(4, collected.size)
        h.finish()
    }

    @Test
    fun a_stalled_background_subscribe_replaces_the_socket() = runTest {
        val host = FakeHost().apply { seed("sess-a", 2) }
        val h = Harness(this, host).start()
        open(h, "sess-a", SessionCursor(host.logEpoch, lastSeq = 2))
        host.handlers["subscribe"] = { _, _ -> }
        h.conn().close(1001, "going away")
        h.settle(1_000)
        // No priority set: sess-a is in the background pass, already Connected.
        h.connected()
        h.settle(15_000)
        assertEquals(DisconnectReason.ResubscribeStalled, (h.state as ConnectionState.Reconnecting).reason)
        h.finish()
    }
}

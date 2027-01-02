package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.WsMethods
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Keepalive, the silence judge, lifecycle frames and backoff (protocol.md §1.5-1.6, §4.5-4.6). */
@OptIn(ExperimentalCoroutinesApi::class)
class LivenessTest {
    @Test
    fun sends_an_application_ping_every_thirty_seconds_while_foreground() = runTest {
        val h = Harness(this).start()
        h.connected()
        backgroundScope.launch {
            while (true) {
                delay(10_000)
                h.conn().push(FakeHost.HEARTBEAT)
            }
        }
        h.settle(29_000)
        assertEquals(0, h.host.requests("ping").size)
        h.settle(2_000)
        assertEquals(1, h.host.requests("ping").size)
        h.settle(60_000)
        assertEquals(3, h.host.requests("ping").size)
        h.connected()
        h.finish()
    }

    @Test
    fun heartbeats_keep_a_quiet_socket_alive() = runTest {
        val host = FakeHost()
        host.handlers["ping"] = { _, _ -> }
        val h = Harness(this, host).start()
        repeat(12) {
            h.conn().push(FakeHost.HEARTBEAT)
            h.settle(10_000)
        }
        h.connected()
        assertEquals(1, host.connections.size)
        h.finish()
    }

    @Test
    fun host_silence_starts_a_probe_and_a_failed_probe_replaces_the_socket() = runTest {
        val host = FakeHost()
        host.handlers["ping"] = { _, _ -> }
        val h = Harness(this, host).start()
        h.settle(24_000)
        h.connected()
        assertEquals(0, host.requests("ping").size)
        h.settle(1_500)
        assertEquals("25 s of silence sends a probe", 1, host.requests("ping").size)
        h.settle(4_000)
        h.connected()
        h.settle(1_000)
        assertEquals(DisconnectReason.Silent, (h.state as ConnectionState.Reconnecting).reason)
        assertTrue(host.connections[0].closed)
        h.finish()
    }

    @Test
    fun any_frame_inside_the_probe_window_keeps_the_socket() = runTest {
        val host = FakeHost()
        host.handlers["ping"] = { c, _ -> c.push(FakeHost.HEARTBEAT) }
        val h = Harness(this, host).start()
        h.settle(40_000)
        h.connected()
        assertEquals(1, host.connections.size)
        h.finish()
    }

    @Test
    fun background_frame_pauses_the_silence_judge_and_follows_each_request() = runTest {
        val host = FakeHost()
        host.handlers["ping"] = { _, _ -> }
        val h = Harness(this, host).start()
        h.connection.background()
        h.settle()
        assertEquals(listOf("background"), h.conn().lifecycle)
        h.settle(120_000)
        h.connected()
        assertEquals("no keepalive ping and no probe while hidden", 0, host.requests("ping").size)

        // A request while hidden is followed by another `background` (`ws-transport.ts:4744-4750`).
        host.handlers["ping"] = { c, r -> c.ok(r.id, "{}") }
        backgroundScope.launch { h.connection.request(WsMethods.Ping, Empty) }
        h.settle()
        assertEquals(listOf("background", "background"), h.conn().lifecycle)
        h.finish()
    }

    @Test
    fun foreground_sends_the_frame_and_probes_and_a_dead_socket_is_replaced() = runTest {
        val host = FakeHost()
        host.handlers["ping"] = { _, _ -> }
        val h = Harness(this, host).start()
        h.connection.background()
        h.settle(200_000)
        h.connection.foreground()
        h.settle()
        assertEquals(listOf("background", "foreground"), h.conn().lifecycle)
        assertEquals(1, host.requests("ping").size)
        h.settle(4_800)
        h.connected()
        h.settle(300)
        assertEquals(DisconnectReason.Silent, (h.state as ConnectionState.Reconnecting).reason)
        h.finish()
    }

    @Test
    fun backoff_grows_with_jitter_and_caps_at_eight_seconds() = runTest {
        val h = Harness(this, seed = 3)
        h.sockets.refuseOpen = DisconnectReason.Transport("connection refused")
        h.start()
        val delays = mutableListOf<Long>()
        repeat(7) {
            val s = h.state as ConnectionState.Reconnecting
            assertEquals(it + 1, s.attempt)
            delays += s.retryInMs
            h.settle(s.retryInMs + 10)
        }
        val bases = listOf(500L, 1_000, 2_000, 4_000, 8_000, 8_000, 8_000)
        delays.zip(bases).forEach { (delay, base) ->
            assertTrue("delay $delay for base $base", delay in (base * 3 / 4)..(base * 5 / 4))
        }
        h.finish()
    }

    @Test
    fun backoff_resets_after_twenty_seconds_up_but_not_before() = runTest {
        val h = Harness(this)
        h.sockets.refuseOpen = DisconnectReason.Transport("down")
        h.start()
        repeat(3) { h.settle((h.state as ConnectionState.Reconnecting).retryInMs + 10) }
        val before = h.state as ConnectionState.Reconnecting
        assertEquals(4, before.attempt)
        h.sockets.refuseOpen = null
        h.settle(before.retryInMs + 10)
        h.connected()

        // Up 5 s, then dropped: the counter keeps growing.
        h.settle(5_000)
        h.conn().close(1001, "going away")
        h.settle()
        assertEquals(5, (h.state as ConnectionState.Reconnecting).attempt)
        h.settle(12_000)
        h.connected()

        // Up 25 s, then dropped: back to the base delay.
        h.settle(25_000)
        h.conn().close(1001, "going away")
        h.settle()
        val reset = h.state as ConnectionState.Reconnecting
        assertEquals(1, reset.attempt)
        assertTrue(reset.retryInMs <= 625)
        h.finish()
    }

    @Test
    fun expedite_cuts_the_backoff_short_at_most_once_a_second() = runTest {
        val h = Harness(this)
        h.sockets.refuseOpen = DisconnectReason.Transport("down")
        h.start()
        repeat(4) { h.settle((h.state as ConnectionState.Reconnecting).retryInMs + 10) }
        val waiting = h.state as ConnectionState.Reconnecting
        assertTrue(waiting.retryInMs > 3_000)
        val opensBefore = h.sockets.opened.size
        h.sockets.refuseOpen = null
        h.connection.expedite()
        h.settle()
        assertEquals(opensBefore + 1, h.sockets.opened.size)
        h.connected()
        h.finish()
    }

    @Test
    fun http_429_honours_retry_after() = runTest {
        val h = Harness(this)
        h.sockets.refuseOpen = DisconnectReason.HttpRefused(429, 30_000)
        h.start()
        val s = h.state as ConnectionState.Reconnecting
        assertEquals(DisconnectReason.HttpRefused(429, 30_000), s.reason)
        assertTrue(s.retryInMs >= 30_000)
        h.finish()
    }
}

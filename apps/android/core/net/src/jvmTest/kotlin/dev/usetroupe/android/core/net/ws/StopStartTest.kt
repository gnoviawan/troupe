package dev.usetroupe.android.core.net.ws

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

/** Stops and starts asked for faster than a socket can close: the last one asked for wins. */
@OptIn(ExperimentalCoroutinesApi::class)
class StopStartTest {
    private val openSockets: Harness.() -> Int = { host.connections.count { !it.closed } }

    @Test
    fun aRestartedConnectionCanBeStoppedAgain() = runTest {
        val h = Harness(this).start()
        try {
            h.connected()

            h.connection.stop()
            h.connection.start()
            h.settle()
            h.connected()
            assertEquals("the first socket is closed, the second one carries the session", 1, h.openSockets())

            h.connection.stop()
            h.settle(60_000)
            h.assertState(ConnectionState.Offline)
            assertEquals("a stop leaves no socket behind", 0, h.openSockets())
        } finally {
            h.finish()
        }
    }

    @Test
    fun theLastOfManyStopsAndStartsWins() = runTest {
        val start = HostConnection::start
        val stop = HostConnection::stop
        // Every order of four calls, asked for in one go, on a new connection and on a live one.
        for (live in listOf(false, true)) for (order in 0 until 16) {
            val calls = List(4) { if (order shr it and 1 == 1) start else stop }
            val h = Harness(this)
            try {
                if (live) h.start().connected()
                calls.forEach { it(h.connection) }
                h.settle(1_000)

                val name = "live=$live, " + calls.joinToString { it.name }
                val runs = calls.last() == start
                assertEquals(name, runs, h.state is ConnectionState.Connected)
                assertEquals(name, if (runs) 1 else 0, h.openSockets())
            } finally {
                h.finish()
            }
        }
    }
}

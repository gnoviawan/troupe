package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import java.util.Collections
import kotlin.random.Random
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import org.junit.Assert.assertEquals

/**
 * Sockets to a [FakeHost] in memory. Both directions are delivered through [scope] (the test
 * dispatcher), so ordering is FIFO and time is virtual. [refuseOpen] fails the next opens.
 */
internal class InMemorySockets(private val host: FakeHost, private val scope: CoroutineScope) : SocketFactory {
    val opened: MutableList<Pair<String, Map<String, String>>> = Collections.synchronizedList(mutableListOf())

    /** Fail an open with this reason instead of connecting. */
    @Volatile var refuseOpen: DisconnectReason? = null

    override fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket {
        opened += url to headers
        refuseOpen?.let { reason ->
            scope.launch { listener.onFailure(reason) }
            return object : FrameSocket {
                override fun send(text: String) = false

                override fun close(code: Int, reason: String) = Unit
            }
        }
        lateinit var conn: FakeHost.Conn
        var clientClosed = false
        conn = host.Conn(
            out = { text -> scope.launch { if (!clientClosed) listener.onText(text) } },
            closer = { code, reason -> scope.launch { if (!clientClosed) listener.onClosed(code, reason) } },
        )
        host.connections += conn
        scope.launch {
            listener.onOpen()
            conn.onOpen()
        }
        return object : FrameSocket {
            override fun send(text: String): Boolean {
                if (clientClosed || conn.closed) return false
                conn.onText(text)
                return true
            }

            override fun close(code: Int, reason: String) {
                clientClosed = true
                conn.closed = true
            }
        }
    }
}

/** One connection to a [FakeHost] in virtual time. */
@OptIn(ExperimentalCoroutinesApi::class)
internal class Harness(
    val test: TestScope,
    val host: FakeHost = FakeHost(),
    val store: RecordingCredentialStore = RecordingCredentialStore(),
    enrollment: EnrollmentSource = EnrollmentSource.None,
    timing: WsTiming = WsTiming(),
    seed: Int = 7,
    route: HostRoute = HostRoute.Direct("wss://host.example/ws"),
) {
    val signer = SoftwareDeviceSigner.generate()
    val sockets = InMemorySockets(host, test)
    val states: MutableList<ConnectionState> = Collections.synchronizedList(mutableListOf())

    val connection = HostConnection(
        pin = host.pin,
        route = route,
        identity = DeviceIdentity(signer, DeviceId("install-1"), "client-1", name = "Pixel 8"),
        credentials = store,
        enrollment = enrollment,
        sockets = sockets,
        timing = timing,
        dispatcher = kotlinx.coroutines.test.StandardTestDispatcher(test.testScheduler),
        clock = { test.testScheduler.currentTime },
        random = Random(seed),
    )

    init {
        test.backgroundScope.launch(kotlinx.coroutines.test.UnconfinedTestDispatcher(test.testScheduler)) {
            connection.state.collect { states += it }
        }
    }

    val state: ConnectionState get() = connection.state.value

    fun conn(index: Int = host.connections.size - 1): FakeHost.Conn = host.connections[index]

    /** Advances virtual time and runs what became due. Never `advanceUntilIdle`: keepalive loops forever. */
    fun settle(ms: Long = 50) {
        test.advanceTimeBy(ms)
        test.runCurrent()
    }

    fun start(): Harness {
        connection.start()
        settle()
        return this
    }

    fun connected(): ConnectionState.Connected {
        val s = state
        check(s is ConnectionState.Connected) { "expected Connected, got $s" }
        return s
    }

    fun finish() {
        connection.close()
        test.runCurrent()
    }

    fun assertState(expected: ConnectionState) = assertEquals(expected, state)
}

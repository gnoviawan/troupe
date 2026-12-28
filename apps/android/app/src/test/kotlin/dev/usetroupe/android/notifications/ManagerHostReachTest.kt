package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.session.HostSessionState
import dev.usetroupe.android.core.data.session.HostStatus
import dev.usetroupe.android.core.model.AuthHost
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceApproval
import dev.usetroupe.android.core.model.DeviceAuthCapabilities
import dev.usetroupe.android.core.model.AuthDevice
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.AuthenticatedSession
import dev.usetroupe.android.core.net.ws.ChangesRequestAuth
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Who opens a connection for an errand, and who closes it. */
@OptIn(ExperimentalCoroutinesApi::class)
class ManagerHostReachTest {
    private class Sockets : HostSockets {
        override val states = MutableStateFlow(emptyMap<String, HostSessionState>())
        val calls = mutableListOf<String>()

        /** Closing takes this long: the connections live on a thread of their own. */
        var closingMs = 0L

        fun become(hostId: String, status: HostStatus) =
            states.update { it + (hostId to HostSessionState(hostId, status, route = null, write = true, approvalCode = null)) }

        override fun start(hostId: String) {
            calls += "start $hostId"
        }

        override suspend fun release(hostId: String) {
            calls += "release $hostId"
            delay(closingMs)
            states.update { it - hostId }
        }

        override fun link(hostId: String): HostLink = FakeComputer()
    }

    private val sockets = Sockets()
    private val connected = HostStatus.Connected(
        AuthenticatedSession(
            host = AuthHost(STUDIO, "Studio", "spki", 1),
            device = AuthDevice(DeviceId("phone"), DeviceApproval.Approved, DeviceAccess.FullControl),
            capabilities = DeviceAuthCapabilities(write = true, hostLocal = false),
            historyMode = null,
            runtimePolicy = null,
            routes = emptyList(),
            changes = ChangesRequestAuth(requested = false, canRequest = false, code = null),
        ),
    )

    private fun TestScope.reach() = ManagerHostReach(sockets, paired = { it == STUDIO }, scope = backgroundScope)

    @Test
    fun aClosedComputerIsOpenedForTheErrandAndClosedAfterIt() = runTest {
        val reach = reach()
        val answer = async { reach.with(STUDIO) { "read" } }
        runCurrent()
        assertEquals(listOf("start studio"), sockets.calls)
        sockets.become(STUDIO, connected)
        assertEquals("read", answer.await())
        assertEquals(listOf("start studio", "release studio"), sockets.calls)
    }

    @Test
    fun aConnectionTheAppHadStaysOpen() = runTest {
        sockets.become(STUDIO, connected)
        assertEquals("read", reach().with(STUDIO) { "read" })
        assertEquals("nothing is closed under the app", emptyList<String>(), sockets.calls.filter { it.startsWith("release") })
    }

    /** With the app in the background the next try can be ten seconds away; the errand has eight. */
    @Test
    fun aConnectionBetweenTwoTriesIsWoken() = runTest {
        val reach = reach()
        sockets.become(STUDIO, HostStatus.Reconnecting(4, null))
        val answer = async { reach.with(STUDIO) { "read" } }
        runCurrent()
        assertEquals(listOf("start studio"), sockets.calls)
        sockets.become(STUDIO, connected)
        assertEquals("read", answer.await())
        assertEquals("it was the app's own", listOf("start studio"), sockets.calls)
    }

    @Test
    fun theLastOfTwoErrandsClosesTheConnection() = runTest {
        val reach = reach()
        val hold = CompletableDeferred<Unit>()
        val long = async { reach.with(STUDIO) { hold.await() } }
        val short = async { reach.with(STUDIO) { "read" } }
        runCurrent()
        sockets.become(STUDIO, connected)
        assertEquals("read", short.await())
        assertEquals(0, sockets.calls.count { it == "release studio" })
        hold.complete(Unit)
        long.await()
        assertEquals(1, sockets.calls.count { it == "release studio" })
    }

    @Test
    fun anErrandRightAfterAnotherGetsAConnectionOfItsOwn() = runTest {
        val reach = reach()
        sockets.closingMs = 100
        val first = async { reach.with(STUDIO) { "first" } }
        runCurrent()
        sockets.become(STUDIO, connected)
        runCurrent()
        val second = async { reach.with(STUDIO) { "second" } }
        advanceTimeBy(101)
        assertEquals("first", first.await())
        assertEquals("the closing one is no use", listOf("start studio", "release studio", "start studio"), sockets.calls)

        sockets.become(STUDIO, connected)
        assertEquals("second", second.await())
        assertEquals("nothing stays open", 2, sockets.calls.count { it == "release studio" })
    }

    @Test
    fun aComputerOutOfReachEndsTheErrandAndIsClosedAgain() = runTest {
        val reach = reach()
        val answer = async { reach.with(STUDIO) { "read" } }
        advanceTimeBy(8_001)
        assertNull(answer.await())
        assertEquals(listOf("start studio", "release studio"), sockets.calls)
        assertNull("not paired with this phone", reach.with("other") { "read" })
        assertEquals(listOf("start studio", "release studio"), sockets.calls)
    }

    private companion object {
        const val STUDIO = "studio"
    }
}

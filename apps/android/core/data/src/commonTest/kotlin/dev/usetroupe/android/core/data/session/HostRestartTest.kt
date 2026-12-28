package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.session.SessionWorld.Companion.LAN
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.socketUrl
import dev.usetroupe.android.core.net.ws.EnrollmentSecret
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** A host that is stopped and started again in one go, as a pairing does (`HostsController.restart`). */
@OptIn(ExperimentalCoroutinesApi::class)
class HostRestartTest {
    private val hostId = "host-a"

    private var code: EnrollmentSecret? = null

    /** A phone that holds no credential for the host. */
    private fun TestScope.unpaired() = SessionWorld(this).apply {
        saveHost(LAN)
        reach(LAN)
        credentials.stored = null
    }

    /** The code arrives and the host is started again with it. */
    private fun HostSessionManager.pair() {
        code = EnrollmentSecret.PairingCode("ABCD-1234")
        stop(hostId)
        start(hostId, LAN.url)
        selectHost(hostId)
    }

    private val SessionWorld.openSockets: Int get() = host.connections.count { !it.closed }

    @Test
    fun aHostOpenedJustBeforeItsPairingCodeCameStillConnects() = runTest {
        val world = unpaired()
        val manager = world.manager(enrollment = { code })
        try {
            // Opened with nothing to sign in with; its socket is still on its way.
            world.net.silent += socketUrl(LAN)
            manager.selectHost(hostId)
            world.settle()
            assertEquals(HostStatus.Connecting, world.state(manager).status)

            world.net.silent.clear()
            manager.pair()
            world.settle(500)

            assertIs<HostStatus.Connected>(world.state(manager).status)
            val sent = world.host.requests("authenticate").single().payload.jsonObject["pairingCode"]
            assertEquals("ABCD-1234", sent?.jsonPrimitive?.content)
        } finally {
            manager.close()
            world.settle()
        }
    }

    /** A status of before the restart would spend the new code (`HostsController` clears it on NeedsPairing). */
    @Test
    fun aHostPairedAgainDoesNotSayItNeedsPairingOnTheWay() = runTest {
        val world = unpaired()
        val manager = world.manager(enrollment = { code })
        try {
            val seen = world.record(manager)
            manager.selectHost(hostId)
            world.settle(500)
            assertIs<HostStatus.NeedsPairing>(seen.last())
            val before = seen.size

            manager.pair()
            world.settle(500)

            assertIs<HostStatus.Connected>(seen.last())
            assertFalse(seen.drop(before).any { it.needsUserAction }, "after the new code: ${seen.drop(before)}")
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun aStopEndsTheHostWhereverItsStartHasCome() = runTest {
        endsAnywhere(HostSessionManager::stop) { manager -> assertEquals(HostStatus.Offline, state(manager).status) }
    }

    @Test
    fun aForgottenHostLeavesNothingRunningWhereverItsStartHasCome() = runTest {
        endsAnywhere(HostSessionManager::forget) { manager -> assertNull(manager.states.value[hostId]) }
    }

    /** [end] at every moment of a slow start, with and without a credential. */
    private fun TestScope.endsAnywhere(end: HostSessionManager.(String) -> Unit, check: SessionWorld.(HostSessionManager) -> Unit) {
        for (paired in listOf(true, false)) for (afterMs in 0L..240L step 10) {
            val world = unpaired()
            if (paired) world.credentials.stored = MemoryCredentialStore().stored
            world.directory.readDelayMs = 40
            val manager = world.manager(
                enrollment = { EnrollmentSecret.PairingCode("ABCD-1234") },
                relayBearer = {
                    delay(40)
                    null
                },
            )
            try {
                manager.start(hostId)
                world.settle(afterMs)
                manager.end(hostId)
                world.settle(5_000)

                world.check(manager)
                assertEquals(0, world.openSockets, "paired=$paired, ended after $afterMs ms")
                val opened = world.net.opened.size
                world.settle(60_000)
                assertEquals(opened, world.net.opened.size, "paired=$paired, ended after $afterMs ms: still opening sockets")
            } finally {
                manager.close()
                world.settle(100)
            }
        }
    }

    @Test
    fun aHostForgottenAndPairedAgainIsShownAndConnects() = runTest {
        val world = unpaired()
        val manager = world.manager(enrollment = { code })
        try {
            manager.pair()
            world.settle(500)
            assertIs<HostStatus.Connected>(world.state(manager).status)

            manager.forget(hostId)
            manager.pair()
            world.settle(500)

            assertIs<HostStatus.Connected>(world.state(manager).status)
            assertEquals(hostId, manager.activeHostId.value)
            assertTrue(manager.connection(hostId) != null)
            assertEquals(1, world.openSockets)
        } finally {
            manager.close()
            world.settle()
        }
    }

    /** With `background` sent, the host and this phone stop checking whether the socket is still there. */
    @Test
    fun anAppThatCameBackWhileTheHostWasStoppedIsNotInTheBackgroundForIt() = runTest {
        val world = SessionWorld(this).apply {
            saveHost(LAN)
            reach(LAN)
        }
        val manager = world.manager()
        try {
            manager.start(hostId)
            world.settle(500)
            world.foreground.foreground.value = false
            world.settle(100)
            manager.stop(hostId)
            world.settle(100)
            world.foreground.foreground.value = true
            world.settle(100)
            val before = world.host.connections.size

            manager.start(hostId)
            world.settle(500)

            assertIs<HostStatus.Connected>(world.state(manager).status)
            assertEquals(emptyList(), world.host.connections.drop(before).flatMap { it.lifecycle })
        } finally {
            manager.close()
            world.settle()
        }
    }
}

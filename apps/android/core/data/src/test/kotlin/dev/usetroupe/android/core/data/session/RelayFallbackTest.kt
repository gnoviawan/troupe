package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.session.SessionWorld.Companion.CUSTOM
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.RELAY
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.TUNNEL
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.socketUrl
import dev.usetroupe.android.core.net.ws.EnrollmentSecret
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A fleet host the phone reaches only through Troupe Connect. Connect lists its managed tunnel
 * (`https://<managedHostname>`, advertised even when the host runs no tunnel) before the relay
 * (`infra/connect/src/app.ts` `/v1/fleet`), and the route plan puts `tunnel` < `custom` <
 * `relay`. Neither order may strand the phone on a dead tunnel while the relay works.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class RelayFallbackTest {
    private val hostId = "host-a"

    private val grant = EnrollmentSource { EnrollmentSecret.ConnectGrant("grant-1") }

    /** Settles in steps until [done] holds or [maxMs] of virtual time passed. */
    private fun SessionWorld.settleUntil(maxMs: Long, done: () -> Boolean) {
        var spent = 0L
        while (!done() && spent < maxMs) {
            settle(500)
            spent += 500
        }
    }

    @Test
    fun aConnectGrantGoesToTheRelayBeforeTheAdvertisedTunnel() = runTest {
        val world = SessionWorld(this)
        world.credentials.stored = null
        world.saveHost(TUNNEL, RELAY)
        val manager = world.manager(enrollment = grant)

        manager.start(hostId)
        world.settle(100)

        assertEquals(
            "the grant's first socket is the relay, not the tunnel the plan lists first",
            socketUrl(RELAY),
            world.net.opened.first(),
        )
        assertEquals(RELAY.url, world.state(manager).route?.url)
        manager.close()
        world.settle()
    }

    @Test
    fun aConnectGrantThatKeepsFailingMovesOnUntilARouteSignsIn() = runTest {
        val world = SessionWorld(this)
        world.credentials.stored = null
        world.saveHost(TUNNEL, CUSTOM, RELAY)
        world.reach(TUNNEL, target = null)
        world.reach(CUSTOM)
        val manager = world.manager(enrollment = grant)

        manager.start(hostId)
        world.settleUntil(180_000) { manager.states.value[hostId]?.status is HostStatus.Connected }

        val status = world.state(manager).status
        assertTrue("expected Connected, got $status", status is HostStatus.Connected)
        assertEquals(CUSTOM.url, world.state(manager).route?.url)
        val auth = world.host.requests("authenticate").first()
        assertEquals("grant-1", auth.payload.jsonObject["connectGrant"]?.jsonPrimitive?.content)
        assertTrue("the relay was tried", world.net.opened.contains(socketUrl(RELAY)))
        assertTrue("the tunnel was tried", world.net.opened.contains(socketUrl(TUNNEL)))
        manager.close()
        world.settle()
    }

    @Test
    fun aPairingCodeStaysOnItsOneRoute() = runTest {
        val world = SessionWorld(this)
        world.credentials.stored = null
        world.saveHost(TUNNEL, RELAY)
        val manager = world.manager(enrollment = EnrollmentSource { EnrollmentSecret.PairingCode("ABCD-1234") })

        manager.start(hostId)
        world.settle(60_000)

        assertTrue("never offered to the relay", world.net.opened.none { it == socketUrl(RELAY) })
        manager.close()
        world.settle()
    }

    @Test
    fun aRelaySlowerThanTheProbeDeadlineStillCarriesTheSession() = runTest {
        val world = SessionWorld(this)
        world.saveHost(TUNNEL, RELAY)
        world.reach(TUNNEL, target = null)
        world.net.silent += socketUrl(RELAY)
        val manager = world.manager()

        manager.start(hostId)
        world.settle(5_000)

        assertEquals(
            "a dead tunnel must not hold the session while the relay is only slow",
            RELAY.url,
            world.state(manager).route?.url,
        )
        manager.close()
        world.settle()
    }

    @Test
    fun reconnectingKeepsTheLastFailure() = runTest {
        val world = SessionWorld(this)
        world.saveHost(TUNNEL)
        world.reach(TUNNEL, target = null)
        val manager = world.manager()

        manager.start(hostId)
        world.settle(5_000)

        val status = world.state(manager).status
        assertTrue("expected Reconnecting, got $status", status is HostStatus.Reconnecting)
        assertNotNull((status as HostStatus.Reconnecting).reason)
        manager.close()
        world.settle()
    }
}

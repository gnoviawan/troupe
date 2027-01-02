package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.RELAY
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.TUNNEL
import dev.usetroupe.android.core.data.session.SessionWorld.Companion.socketUrl
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.ws.EnrollmentSecret
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * A fleet host this phone is not enrolled on, whose relay and managed tunnel are both down while
 * its direct routes still answer: the routes a field report listed for one host (a tailnet
 * address, fourteen Docker bridge addresses and one public address, all plain `http://`).
 */
@OptIn(ExperimentalCoroutinesApi::class)
class DirectFallbackTest {
    private val hostId = "host-a"

    private val tailnet = StoredRoute("http://100.100.118.254:8080", ConnectRouteKind.TAILNET)
    private val bridges = (17..30).map { StoredRoute("http://172.$it.0.1:8080", ConnectRouteKind.LAN) }
    private val publicLan = StoredRoute("http://45.8.133.206:8080", ConnectRouteKind.LAN)

    /** A Connect grant lives 5 minutes (`POST /v1/grants`); after that the phone holds nothing. */
    private fun TestScope.grantFor(ttlMs: Long) = EnrollmentSource {
        if (currentTime < ttlMs) EnrollmentSecret.ConnectGrant("grant-1") else null
    }

    private fun SessionWorld.settleUntil(maxMs: Long, done: () -> Boolean) {
        var spent = 0L
        while (!done() && spent < maxMs) {
            settle(500)
            spent += 500
        }
    }

    /** Relay and tunnel refuse; the tailnet is not on this phone's network; the bridges black-hole. */
    private fun SessionWorld.deadFallbacks() {
        saveHost(*(listOf(tailnet) + bridges + publicLan + TUNNEL + RELAY).toTypedArray())
        reach(TUNNEL, target = null)
        reach(RELAY, target = null)
        reach(tailnet, target = null)
        bridges.forEach { net.silent += socketUrl(it) }
        reach(publicLan)
    }

    @Test
    fun aConnectGrantReachesTheDirectRouteThatAnswersBeforeItExpires() = runTest {
        val world = SessionWorld(this)
        world.credentials.stored = null
        world.deadFallbacks()
        val manager = world.manager(enrollment = grantFor(GRANT_TTL_MS))
        try {
            manager.start(hostId)
            world.settleUntil(GRANT_TTL_MS) { manager.states.value[hostId]?.status is HostStatus.Connected }

            val status = world.state(manager).status
            assertTrue(status is HostStatus.Connected, "expected Connected within the grant's life, got $status")
            assertEquals(publicLan.url, world.state(manager).route?.url)
            val auth = world.host.requests("authenticate").first()
            assertEquals("grant-1", auth.payload.jsonObject["connectGrant"]?.jsonPrimitive?.content)
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun turningOnPlainHttpSendsAHeldGrantToTheDirectRoute() = runTest {
        val world = SessionWorld(this)
        world.credentials.stored = null
        world.deadFallbacks()
        val cleartext = MutableStateFlow(false)
        val manager = world.manager(enrollment = grantFor(GRANT_TTL_MS), allowCleartext = cleartext)
        try {
            manager.start(hostId)
            world.settle(30_000)
            assertFalse(world.net.opened.contains(socketUrl(publicLan)), "off: no socket to a plain http route")
            assertTrue(world.state(manager).status is HostStatus.Reconnecting, "off: still retrying, got ${world.state(manager).status}")

            cleartext.value = true
            world.settleUntil(60_000) { manager.states.value[hostId]?.status is HostStatus.Connected }

            val status = world.state(manager).status
            assertTrue(status is HostStatus.Connected, "on: expected Connected, got $status")
            assertEquals(publicLan.url, world.state(manager).route?.url)
            val auth = world.host.requests("authenticate").first()
            assertEquals("grant-1", auth.payload.jsonObject["connectGrant"]?.jsonPrimitive?.content)
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun withPlainHttpOffTheStateNamesTheSkippedRoutesWhileItRetriesTheRelay() = runTest {
        val world = SessionWorld(this)
        world.credentials.stored = null
        world.deadFallbacks()
        val manager = world.manager(enrollment = grantFor(GRANT_TTL_MS), allowCleartext = MutableStateFlow(false))
        val seen = world.record(manager)
        try {
            manager.start(hostId)
            world.settle(60_000)

            val state = world.state(manager)
            assertTrue(state.status is HostStatus.Reconnecting, "expected Reconnecting, got ${state.status}")
            assertEquals((listOf(tailnet) + bridges + publicLan).map { it.url }.toSet(), state.plainRoutesOff.map { it.url }.toSet())
            assertTrue(state.route?.url?.startsWith("https://") == true, "the session retries a route it may use, not ${state.route?.url}")
            assertFalse(seen.any { it.needsUserAction }, "nothing for the user to do but the setting: $seen")
            assertTrue(world.net.opened.none { it.startsWith("ws://") }, "no plain socket while the setting is off")
        } finally {
            manager.close()
            world.settle()
        }
    }

    @Test
    fun anEnrolledHostWhoseRelayAndTunnelAreDownKeepsRetryingThemInsteadOfAPlainRoute() = runTest {
        val world = SessionWorld(this)
        world.deadFallbacks()
        val manager = world.manager(allowCleartext = MutableStateFlow(false))
        val seen = world.record(manager)
        try {
            manager.start(hostId)
            world.settle(90_000)

            val state = world.state(manager)
            assertTrue(state.status is HostStatus.Reconnecting, "expected Reconnecting, got ${state.status}")
            assertTrue(state.route?.url?.startsWith("https://") == true, "the session retries a route it may use, not ${state.route?.url}")
            assertFalse(seen.any { it.needsUserAction }, "a dead relay is not a refusal: $seen")
            assertTrue(state.plainRoutesOff.isNotEmpty())
        } finally {
            manager.close()
            world.settle()
        }
    }

    private companion object {
        const val GRANT_TTL_MS = 299_000L
    }
}

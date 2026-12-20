package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Flap prevention: a port of `RouteSwitchPolicy` (`route-racer.ts:362-403`). */
class RouteSwitchPolicyTest {
    private val relay = StoredRoute("https://connect.usetroupe.dev", ConnectRouteKind.RELAY)
    private val tunnel = StoredRoute("https://studio.usetroupe.dev", ConnectRouteKind.TUNNEL)
    private val lan = StoredRoute("http://192.168.1.5:7681", ConnectRouteKind.LAN)
    private val tailnet = StoredRoute("http://studio.ts.net", ConnectRouteKind.TAILNET)

    @Test
    fun aFailedCurrentRouteIsReplacedAtOnce() {
        val policy = RouteSwitchPolicy()

        assertTrue(policy.shouldSwitch(current = lan, candidate = relay, currentFailed = true, now = 0))
    }

    @Test
    fun aDirectRouteReplacesAFallbackOnlyAfterTenHealthySeconds() {
        val policy = RouteSwitchPolicy()
        policy.noteHealthy(lan.url, now = 1_000)

        assertFalse(policy.shouldSwitch(relay, lan, currentFailed = false, now = 10_999))
        assertTrue(policy.shouldSwitch(relay, lan, currentFailed = false, now = 11_000))
        assertTrue(policy.shouldSwitch(tunnel, lan, currentFailed = false, now = 11_000))
    }

    @Test
    fun anUnhealthyNoteRestartsTheWindow() {
        val policy = RouteSwitchPolicy()
        policy.noteHealthy(lan.url, now = 0)
        policy.noteUnhealthy(lan.url)
        policy.noteHealthy(lan.url, now = 8_000)

        assertFalse(policy.shouldSwitch(relay, lan, currentFailed = false, now = 12_000))
        assertTrue(policy.shouldSwitch(relay, lan, currentFailed = false, now = 18_000))
    }

    @Test
    fun voluntarySwitchesAreThirtySecondsApart() {
        val policy = RouteSwitchPolicy()
        policy.noteHealthy(lan.url, now = 0)
        policy.noteVoluntarySwitch(now = 10_000)

        assertFalse(policy.shouldSwitch(relay, lan, currentFailed = false, now = 39_999))
        assertTrue(policy.shouldSwitch(relay, lan, currentFailed = false, now = 40_000))
    }

    @Test
    fun onlyDirectReplacesFallbackVoluntarily() {
        val policy = RouteSwitchPolicy()
        listOf(lan, tailnet, tunnel, relay).forEach { policy.noteHealthy(it.url, now = 0) }

        assertFalse("direct to direct", policy.shouldSwitch(lan, tailnet, currentFailed = false, now = 60_000))
        assertFalse("fallback to fallback", policy.shouldSwitch(relay, tunnel, currentFailed = false, now = 60_000))
        assertFalse("direct to fallback", policy.shouldSwitch(lan, relay, currentFailed = false, now = 60_000))
        assertFalse("same route", policy.shouldSwitch(lan.copy(kind = ConnectRouteKind.TUNNEL), lan, false, now = 60_000))
    }
}

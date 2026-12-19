package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.host.StoredRoute
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.ws.HostRoute
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Route ordering: a port of `planRouteRace` (`route-racer.ts:94-148`, connect-relay §3.2 steps 1-2). */
class RoutePlanTest {
    private val relay = StoredRoute("https://connect.usetroupe.dev", ConnectRouteKind.RELAY)
    private val tunnel = StoredRoute("https://studio.usetroupe.dev", ConnectRouteKind.TUNNEL)
    private val custom = StoredRoute("https://studio.example.com", ConnectRouteKind.CUSTOM)
    private val lan = StoredRoute("http://192.168.1.5:7681", ConnectRouteKind.LAN)
    private val tailnet = StoredRoute("http://studio.tail1234.ts.net:7681", ConnectRouteKind.TAILNET)

    private fun List<RouteCandidate>.urls() = map { it.route.url to it.delayed }

    @Test
    fun directRoutesGoFirstAndFallbacksWaitInTunnelCustomRelayOrder() {
        val plan = RoutePlanner.plan(listOf(relay, custom, lan, tunnel, tailnet))

        assertEquals(
            listOf(
                lan.url to false,
                tailnet.url to false,
                tunnel.url to true,
                custom.url to true,
                relay.url to true,
            ),
            plan.urls(),
        )
    }

    @Test
    fun theNetworkHintGoesFirstUndelayedEvenWhenItIsTheRelay() {
        val plan = RoutePlanner.plan(listOf(lan, tunnel, relay), lastSuccessfulUrl = "wss://connect.usetroupe.dev/v1/x")

        assertEquals(
            listOf(relay.url to false, lan.url to false, tunnel.url to true),
            plan.urls(),
        )
    }

    @Test
    fun aHintThatMatchesNoSavedRouteChangesNothing() {
        val plan = RoutePlanner.plan(listOf(tunnel, lan), lastSuccessfulUrl = "https://gone.example.com")

        assertEquals(listOf(lan.url to false, tunnel.url to true), plan.urls())
    }

    @Test
    fun invalidCredentialedUnknownAndDuplicateRoutesAreDropped() {
        val plan = RoutePlanner.plan(
            listOf(
                StoredRoute("not a url", ConnectRouteKind.LAN),
                StoredRoute("ftp://studio.example.com", ConnectRouteKind.CUSTOM),
                StoredRoute("https://user:pw@studio.example.com", ConnectRouteKind.CUSTOM),
                StoredRoute("https://cf.example.com", ConnectRouteKind.CLOUDFLARED),
                StoredRoute("https://x.example.com", ConnectRouteKind.UNKNOWN),
                lan,
                StoredRoute("ws://192.168.1.5:7681/ws?x=1", ConnectRouteKind.LAN),
            ),
        )

        assertEquals(listOf(lan.url to false), plan.urls())
    }

    @Test
    fun urlsNormalizeToTheirOrigin() {
        assertEquals("https://studio.example.com", RoutePlanner.normalizeUrl("wss://Studio.Example.com:443/ws?x#y"))
        assertEquals("http://192.168.1.5:7681", RoutePlanner.normalizeUrl(" ws://192.168.1.5:7681/ws "))
        assertEquals("http://host.lan", RoutePlanner.normalizeUrl("http://host.lan:80/"))
        assertNull(RoutePlanner.normalizeUrl("https://a:b@host.example"))
        assertNull(RoutePlanner.normalizeUrl("file:///etc/passwd"))
    }

    @Test
    fun routesMapToSocketRoutes() {
        val bearer = RelayBearer("tcs_token", "https://connect.usetroupe.dev")

        assertEquals(
            HostRoute.Relay("host-a", "https://connect.usetroupe.dev", bearer),
            relay.toHostRoute("host-a", bearer, allowCleartextDirect = true),
        )
        assertEquals(HostRoute.Direct(lan.url, allowInsecureLan = true), lan.toHostRoute("host-a", null, true))
        assertEquals(HostRoute.Direct(lan.url, allowInsecureLan = false), lan.toHostRoute("host-a", null, false))
        // Cleartext is a LAN/tailnet allowance only: a tunnel or custom route must be TLS.
        assertEquals(HostRoute.Direct(tunnel.url, allowInsecureLan = false), tunnel.toHostRoute("host-a", null, true))
    }
}

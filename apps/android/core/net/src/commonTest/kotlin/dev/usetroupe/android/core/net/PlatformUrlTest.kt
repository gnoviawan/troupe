package dev.usetroupe.android.core.net

import dev.usetroupe.android.core.net.connect.normalizeConnectBaseUrl
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.RouteTarget
import dev.usetroupe.android.core.net.ws.RouteTargets
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

/** Route and Connect URLs through each platform's URL parser: both must print the same sockets. */
class PlatformUrlTest {
    @Test
    fun a_direct_route_becomes_the_ws_endpoint_without_query_or_fragment() {
        assertEquals(
            RouteTarget.Socket("wss://host.example:8443/ws", emptyMap(), relay = false),
            RouteTargets.resolve(HostRoute.Direct("https://host.example:8443/some/page?token=x#frag")),
        )
        assertEquals(RouteTarget.Socket("wss://host.example/ws", emptyMap(), relay = false), RouteTargets.resolve(HostRoute.Direct("wss://host.example/ws")))
        assertEquals(
            RouteTarget.Socket("ws://192.168.1.20:7681/ws", emptyMap(), relay = false),
            RouteTargets.resolve(HostRoute.Direct("ws://192.168.1.20:7681/ws", allowInsecureLan = true)),
        )
    }

    @Test
    fun insecure_or_credentialed_routes_are_refused() {
        assertEquals(RouteTarget.Refused(RefusalReason.InsecureRoute), RouteTargets.resolve(HostRoute.Direct("ws://192.168.1.20:7681/ws")))
        assertEquals(RouteTarget.Refused(RefusalReason.InsecureRoute), RouteTargets.resolve(HostRoute.Relay("host-1", "http://connect.example")))
        assertEquals(
            RouteTarget.Refused(RefusalReason.InvalidRoute("wss://user:pw@host.example")),
            RouteTargets.resolve(HostRoute.Direct("wss://user:pw@host.example")),
        )
    }

    @Test
    fun a_relay_route_targets_the_host_channel() {
        val bearer = RelayBearer("tcs_abc", "https://connect.usetroupe.dev")
        assertEquals(
            RouteTarget.Socket(
                "wss://connect.usetroupe.dev/v1/relay/host-1/ws",
                mapOf(RelayBearer.AUTHORIZATION_HEADER to "Bearer tcs_abc"),
                relay = true,
            ),
            RouteTargets.resolve(HostRoute.Relay("host-1", "https://connect.usetroupe.dev", bearer)),
        )
        assertEquals(
            RouteTarget.Socket("ws://127.0.0.1:8787/v1/relay/host-1/ws", emptyMap(), relay = true),
            RouteTargets.resolve(HostRoute.Relay("host-1", "http://127.0.0.1:8787/")),
        )
    }

    @Test
    fun connect_urls_normalize_to_their_origin() {
        assertEquals("https://connect.usetroupe.dev", normalizeConnectBaseUrl("https://Connect.UseTroupe.dev/some/path?x=1"))
        assertEquals("https://connect.usetroupe.dev:8443", normalizeConnectBaseUrl("https://connect.usetroupe.dev:8443"))
        assertEquals("http://127.0.0.1:8080", normalizeConnectBaseUrl("http://127.0.0.1:8080/"))
        for (refused in listOf("http://connect.example.com", "https://user:pass@connect.example.com", "ftp://connect.example.com", "  ")) {
            assertFailsWith<IllegalArgumentException>(refused) { normalizeConnectBaseUrl(refused) }
        }
    }

    private val twoComputers = listOf(
        "https://evil.com%2F.good.com",
        "https://evil.com%5C.good.com",
        "https://evil.com%3F.good.com",
        "https://evil.com%23.good.com",
        "https://evil.com%40good.com",
        "https://ev\til.com",
        "https://ev\nil.com",
        "https://name@good.com",
        "https://name@evil.com@good.com",
        "https://good.com:80a",
        "https://good.com:2147483648",
        "https://[::1",
    )

    @Test
    fun an_address_that_reads_as_two_computers_is_refused() {
        for (raw in twoComputers) {
            assertEquals(RouteTarget.Refused(RefusalReason.InvalidRoute(raw)), RouteTargets.resolve(HostRoute.Direct(raw)), raw)
            assertEquals(RouteTarget.Refused(RefusalReason.InvalidRoute(raw)), RouteTargets.resolve(HostRoute.Relay("host-1", raw)), raw)
        }
        for (raw in twoComputers + listOf("https://evil.com\\.good.com", "https://evil.com\\@good.com", "https://@good.com", "https://bücher.example")) {
            assertFailsWith<IllegalArgumentException>(raw) { normalizeConnectBaseUrl(raw) }
        }
    }

    @Test
    fun a_socket_goes_to_the_computer_and_port_of_its_route() {
        val sockets = mapOf(
            "\thttps://Good.com:443\n" to "wss://good.com/ws",
            "http://good.com:80" to "ws://good.com/ws",
            "https://good.com:80" to "wss://good.com:80/ws",
            "https://good.com:" to "wss://good.com/ws",
            "https://good.com.:8443/x" to "wss://good.com.:8443/ws",
            "ws://[::1]:7681/ws" to "ws://[::1]:7681/ws",
            "https://good.com:65535" to "wss://good.com:65535/ws",
        )
        for ((raw, socket) in sockets) {
            assertEquals(RouteTarget.Socket(socket, emptyMap(), relay = false), RouteTargets.resolve(HostRoute.Direct(raw, allowInsecureLan = true)), raw)
        }
        // No socket can go to these: a port over 65535 or 0, and a zone, which OkHttp does not know.
        for (raw in listOf("https://good.com:65536", "https://good.com:0", "http://[fe80::1%en0]:7681")) {
            assertEquals(RouteTarget.Refused(RefusalReason.InvalidRoute(raw)), RouteTargets.resolve(HostRoute.Direct(raw, allowInsecureLan = true)), raw)
        }
    }

    @Test
    fun connect_paths_and_queries_are_encoded_per_segment() {
        val base = parseWebUrl("https://connect.usetroupe.dev")!!
        assertEquals("https://connect.usetroupe.dev/v1/auth/poll/a%2Fb", base.withPath(listOf("v1", "auth", "poll", "a/b")).toString())
        assertEquals(
            "https://connect.usetroupe.dev/v1/auth/github/start?poll_ticket=abc-123_x",
            base.withPath(listOf("v1", "auth", "github", "start"), listOf("poll_ticket" to "abc-123_x")).toString(),
        )
    }
}

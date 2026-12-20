package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.net.WebUrl
import dev.usetroupe.android.core.net.crypto.AuthCarrier
import dev.usetroupe.android.core.net.crypto.RelayBearer
import dev.usetroupe.android.core.net.parseWebUrl

/**
 * The host a connection is pinned to: its id and SPKI, from the fleet, a saved host or a
 * pairing link. The `authChallenge`, the E2EE hello and the `authenticate` reply must all
 * name this host and key (connect-relay §1.3, §4.2; Rune `ws.rs` pinned-key check).
 */
data class HostPin(val hostId: String, val hostPublicSpki: String) {
    init {
        require(hostId.isNotEmpty()) { "host id is empty" }
        require(hostPublicSpki.isNotEmpty()) { "host public key is empty" }
    }
}

/** How the socket reaches the host. */
sealed interface HostRoute {
    /**
     * A LAN, tailnet, tunnel or custom URL to the host itself. Plain `ws://` / `http://` has
     * no host authentication (connect-relay §4.6 "Open caveats"), so it is refused unless
     * [allowInsecureLan] is set.
     */
    data class Direct(val url: String, val allowInsecureLan: Boolean = false) : HostRoute

    /**
     * The Troupe Connect relay: `wss://<connect>/v1/relay/{hostId}/ws`, with the `/ws`
     * protocol carried inside the E2EE channel (connect-relay §4.1-4.2). [bearer] is the
     * signed-in account's session; without it the edge admits the channel anonymously (§4.5).
     */
    data class Relay(val hostId: String, val connectUrl: String, val bearer: RelayBearer? = null) : HostRoute {
        override fun toString(): String = "Relay(hostId=$hostId, connectUrl=$connectUrl, bearer=${bearer?.let { "<set>" }})"
    }
}

/**
 * The host's two WebSocket endpoints and the challenge carrier each signs. Both are served on a
 * direct route and through the relay (`/v1/relay/{hostId}/ws` and `/v1/relay/{hostId}/terminal/ws`:
 * Connect `worker.ts:347,464`; host `connect_relay.rs:526-529`).
 */
enum class SocketChannel(internal val segments: List<String>, val carrier: AuthCarrier) {
    Ws(listOf("ws"), AuthCarrier.Ws),
    TerminalWs(listOf("terminal", "ws"), AuthCarrier.TerminalWs),
}

/** The socket URL and upgrade headers for a route, or why the route cannot be used. */
sealed interface RouteTarget {
    data class Socket(val url: String, val headers: Map<String, String>, val relay: Boolean) : RouteTarget

    data class Refused(val reason: RefusalReason) : RouteTarget
}

object RouteTargets {
    /**
     * Resolves [route] for [channel]. A direct URL becomes `ws(s)://<authority>/ws` (or
     * `/terminal/ws`) with query and fragment dropped (React `ws-transport.ts:235-240`). A relay
     * URL is built from the Connect origin; `http` is accepted only for loopback, as
     * [RelayBearer] does for its issuer gate.
     */
    fun resolve(route: HostRoute, channel: SocketChannel = SocketChannel.Ws): RouteTarget = when (route) {
        is HostRoute.Direct -> direct(route, channel)
        is HostRoute.Relay -> relay(route, channel)
    }

    private fun direct(route: HostRoute.Direct, channel: SocketChannel): RouteTarget {
        val url = parse(route.url) ?: return RouteTarget.Refused(RefusalReason.InvalidRoute(route.url))
        if (!url.isHttps && !route.allowInsecureLan) return RouteTarget.Refused(RefusalReason.InsecureRoute)
        val socket = url.withPath(channel.segments)
        return RouteTarget.Socket(toWs(socket), emptyMap(), relay = false)
    }

    private fun relay(route: HostRoute.Relay, channel: SocketChannel): RouteTarget {
        val base = parse(route.connectUrl) ?: return RouteTarget.Refused(RefusalReason.InvalidRoute(route.connectUrl))
        if (route.hostId.isEmpty()) return RouteTarget.Refused(RefusalReason.InvalidRoute(route.connectUrl))
        if (!base.isHttps && base.host !in LOOPBACK) return RouteTarget.Refused(RefusalReason.InsecureRoute)
        val socket = base.withPath(listOf("v1", "relay", route.hostId) + channel.segments)
        val url = toWs(socket)
        val headers = RelayBearer.authorizationHeader(url, route.bearer)
            ?.let { mapOf(RelayBearer.AUTHORIZATION_HEADER to it) }
            .orEmpty()
        return RouteTarget.Socket(url, headers, relay = true)
    }

    private fun parse(raw: String): WebUrl? {
        val trimmed = raw.trim()
        val http = when {
            trimmed.startsWith("wss://", ignoreCase = true) -> "https://" + trimmed.substring(6)
            trimmed.startsWith("ws://", ignoreCase = true) -> "http://" + trimmed.substring(5)
            else -> trimmed
        }
        return parseWebUrl(http)?.takeUnless { it.hasCredentials }
    }

    private fun toWs(url: WebUrl): String {
        val text = url.toString()
        return if (url.isHttps) "wss://" + text.removePrefix("https://") else "ws://" + text.removePrefix("http://")
    }

    private val LOOPBACK = setOf("127.0.0.1", "localhost", "::1")
}
